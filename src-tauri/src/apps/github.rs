//! The pull requests waiting on the user's review, for Apps (Code review):
//! in every repo of DevSpace's clients whose `REPO_DIR` is a git repository
//! with a GitHub `origin`, the open PRs whose review is requested of the user
//! or that are assigned to them.
//!
//! DevSpace reads these itself with the user's own `gh` login: read-only
//! (`gh repo view`, `gh pr list`), the clients' repos only, with the
//! login-shell environment as runs have it, no shell, a timeout per call and
//! a few repos at a time. The result is kept in memory for five minutes
//! (`WaitingPullsCache`) unless the user refreshes, and only one read runs at a
//! time.
//!
//! Only `REPO_DIR` and `JIRA_PROJECT` are taken from a repo's values; nothing
//! else of them is kept, logged or returned.

use std::collections::{BTreeMap, HashMap};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use regex::Regex;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::clients::Store;

/// How long a read is kept before the next call reads again.
pub const CACHE_FOR: Duration = Duration::from_secs(5 * 60);
/// The longest one `gh` or `git` call may take.
const CALL_TIMEOUT: Duration = Duration::from_secs(20);
/// How many repos are read at once.
const THREADS: usize = 4;
/// The most PRs each search lists.
const LIMIT: &str = "50";
const FIELDS: &str = "number,title,author,headRefName,headRefOid,url,updatedAt,isDraft";
/// Each search, with why a PR it finds is waiting on the user.
const SEARCHES: [(PullReason, &str); 2] = [
    (PullReason::Review, "review-requested:@me"),
    (PullReason::Assigned, "assignee:@me"),
];

/// The PRs waiting on the user, repo by repo.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct WaitingPulls {
    pub repos: Vec<WaitingRepo>,
    /// When they were read (ISO, UTC).
    pub fetched_at: String,
}

/// One GitHub repository's waiting PRs. Repos of DevSpace's clients that
/// share a GitHub repository are read once, under the first of them.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct WaitingRepo {
    /// The repo's name in DevSpace's clients: what a run's `client` takes.
    pub repo: String,
    /// The client it's in.
    pub client: String,
    /// `owner/name` on GitHub.
    pub slug: String,
    /// Newest update first.
    pub pulls: Vec<WaitingPull>,
    /// Why it couldn't be read (its `pulls` are then empty).
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct WaitingPull {
    pub number: u32,
    pub title: String,
    /// The author's login.
    pub author: String,
    pub branch: String,
    pub url: String,
    /// ISO, as GitHub gives it.
    pub updated_at: String,
    pub is_draft: bool,
    pub head_sha: String,
    /// Why it's waiting on the user: one or both.
    pub reasons: Vec<PullReason>,
    /// The Jira key in its title or branch, the repo's own project first.
    pub ticket_key: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum PullReason {
    /// The user's review is requested (directly or through a team).
    Review,
    /// It's assigned to the user.
    Assigned,
}

/// The programs a read runs and the environment they get; tests swap in
/// stand-ins through `env`'s `PATH`.
pub struct Gh {
    pub gh: PathBuf,
    pub git: PathBuf,
    /// The login-shell environment, as runs have it.
    pub env: BTreeMap<String, String>,
    pub timeout: Duration,
}

impl Gh {
    pub fn new(env: BTreeMap<String, String>) -> Gh {
        Gh {
            gh: "gh".into(),
            git: "git".into(),
            env,
            timeout: CALL_TIMEOUT,
        }
    }

    fn prepare(&self, cmd: &mut Command) {
        cmd.env_clear()
            .envs(&self.env)
            .env("GH_PROMPT_DISABLED", "1")
            .env("GH_NO_UPDATE_NOTIFIER", "1")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_OPTIONAL_LOCKS", "0");
    }

    /// The command's output, or `None` when it took longer than the timeout
    /// (it's then killed).
    fn output(&self, cmd: &mut Command) -> io::Result<Option<Output>> {
        self.prepare(cmd);
        output_within(cmd, self.timeout)
    }
}

/// Runs a command with nothing on its stdin, reading its output, and kills
/// it after `timeout`.
pub(crate) fn output_within(cmd: &mut Command, timeout: Duration) -> io::Result<Option<Output>> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let drain = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut p) = pipe {
                let _ = p.read_to_end(&mut buf);
            }
            buf
        })
    };
    let stdout = drain(
        child
            .stdout
            .take()
            .map(|p| Box::new(p) as Box<dyn Read + Send>),
    );
    let stderr = drain(
        child
            .stderr
            .take()
            .map(|p| Box::new(p) as Box<dyn Read + Send>),
    );
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if start.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    Ok(Some(Output {
        status,
        stdout: stdout.join().unwrap_or_default(),
        stderr: stderr.join().unwrap_or_default(),
    }))
}

/// The last read, kept for `CACHE_FOR`, and the GitHub slug of each
/// repository folder `gh repo view` has named (they don't change).
pub struct WaitingPullsCache {
    ttl: Duration,
    inner: Mutex<Cached>,
}

#[derive(Default)]
struct Cached {
    /// The last read and when it finished.
    last: Option<(Instant, WaitingPulls)>,
    slugs: HashMap<PathBuf, String>,
}

impl Default for WaitingPullsCache {
    fn default() -> Self {
        WaitingPullsCache::new(CACHE_FOR)
    }
}

impl WaitingPullsCache {
    pub fn new(ttl: Duration) -> Self {
        WaitingPullsCache {
            ttl,
            inner: Mutex::new(Cached::default()),
        }
    }

    /// The last read while it's fresh (unless `refresh`), else `read`'s.
    /// Only one read runs at a time: a caller that waited for one gets its
    /// result, even with `refresh`.
    pub fn get(
        &self,
        refresh: bool,
        read: impl FnOnce(&mut HashMap<PathBuf, String>) -> WaitingPulls,
    ) -> WaitingPulls {
        let asked = Instant::now();
        let mut cached = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        if let Some((at, pulls)) = &cached.last
            && (*at >= asked || (!refresh && at.elapsed() < self.ttl))
        {
            return pulls.clone();
        }
        let pulls = read(&mut cached.slugs);
        cached.last = Some((Instant::now(), pulls.clone()));
        pulls
    }
}

/// A repo of DevSpace's clients with a GitHub repository to read.
struct Target {
    repo: String,
    client: String,
    dir: PathBuf,
    project: Option<String>,
}

/// Reads the waiting PRs of every repo in the store whose `REPO_DIR` is a
/// git repository with a GitHub `origin`. `slugs` remembers the slug
/// `gh repo view` gave each folder.
pub fn read(store: &Store, gh: &Gh, slugs: &mut HashMap<PathBuf, String>) -> WaitingPulls {
    let targets = targets(store);

    // Each folder's GitHub slug: from gh (remembered), else from `origin`.
    let known: Vec<Option<String>> = targets.iter().map(|t| slugs.get(&t.dir).cloned()).collect();
    let found: Vec<Option<(String, bool)>> = parallel_map(&targets, |i, t| {
        let origin = github_origin(gh, &t.dir)?;
        if let Some(slug) = &known[i] {
            return Some((slug.clone(), false));
        }
        match crate::agents::run::gh_repo_view(&gh.gh, &t.dir, ".nameWithOwner", |c| {
            gh.output(c)?
                .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "gh took too long"))
        }) {
            Ok(slug) if valid_slug(&slug) => Some((slug, true)),
            _ => Some((origin, false)),
        }
    });

    // One read per GitHub repository, under the first repo that names it.
    let mut groups: Vec<(String, &Target)> = Vec::new();
    for (t, found) in targets.iter().zip(found) {
        let Some((slug, from_gh)) = found else {
            continue;
        };
        if from_gh {
            slugs.insert(t.dir.clone(), slug.clone());
        }
        if !groups.iter().any(|(s, _)| s.eq_ignore_ascii_case(&slug)) {
            groups.push((slug, t));
        }
    }

    let read = parallel_map(&groups, |_, (slug, t)| {
        waiting_in(gh, slug, t.project.as_deref())
    });
    let repos = groups
        .into_iter()
        .zip(read)
        .map(|((slug, t), result)| {
            let (pulls, error) = match result {
                Ok(pulls) => (pulls, None),
                Err(e) => (Vec::new(), Some(format!("Couldn't read {slug}: {e}"))),
            };
            WaitingRepo {
                repo: t.repo.clone(),
                client: t.client.clone(),
                slug,
                pulls,
                error,
            }
        })
        .collect();
    WaitingPulls {
        repos,
        fetched_at: crate::agents::connect::iso_utc(crate::home::now_secs()),
    }
}

/// Every repo in the store connected to GitHub with a `REPO_DIR` that's a
/// git repository, in the store's order. Only `REPO_DIR` and `JIRA_PROJECT` are kept.
fn targets(store: &Store) -> Vec<Target> {
    store
        .repos()
        .into_iter()
        .filter_map(|entry| {
            // Only repos the user connected GitHub to.
            let connected = store.connected(&entry.name).ok()??;
            if !connected.contains(&crate::agents::Service::Github) {
                return None;
            }
            let values = store.values(&entry.name).ok()??.1;
            let get = |k: &str| {
                values
                    .get(k)
                    .map(|v| v.trim().to_string())
                    .filter(|v| !v.is_empty())
            };
            let dir = get("REPO_DIR").map(|d| match d.strip_prefix("~/") {
                Some(rest) => crate::paths::home_dir().join(rest),
                None => PathBuf::from(d),
            })?;
            let project = get("JIRA_PROJECT");
            dir.join(".git").exists().then_some(Target {
                repo: entry.name,
                client: entry.client,
                dir,
                project,
            })
        })
        .collect()
}

/// `owner/name` when the folder's `origin` is on GitHub.
fn github_origin(gh: &Gh, dir: &Path) -> Option<String> {
    let mut cmd = Command::new(&gh.git);
    cmd.arg("-C").arg(dir).args(["remote", "get-url", "origin"]);
    let out = gh.output(&mut cmd).ok()??;
    if !out.status.success() {
        return None;
    }
    github_slug(String::from_utf8_lossy(&out.stdout).trim())
}

/// The `owner/name` of a GitHub remote URL (`git@github.com:o/n.git`,
/// `https://github.com/o/n`, `ssh://git@github.com/o/n.git`, or an SSH
/// alias such as `git@github-work:o/n.git`); `None` for any other host.
fn github_slug(url: &str) -> Option<String> {
    let (host, path) = match url.split_once("://") {
        Some((_, rest)) => rest.split_once('/')?,
        None => url.split_once(':')?,
    };
    let host = host.rsplit('@').next().unwrap_or(host);
    let host = host.split(':').next().unwrap_or(host);
    if !host.to_lowercase().contains("github") {
        return None;
    }
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let mut parts = path.rsplit('/');
    let name = parts.next()?;
    let owner = parts.next()?;
    let slug = format!("{owner}/{name}");
    valid_slug(&slug).then_some(slug)
}

fn valid_slug(slug: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$").expect("valid regex"))
        .is_match(slug)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GhPull {
    number: u32,
    title: String,
    author: Option<GhAuthor>,
    head_ref_name: String,
    head_ref_oid: String,
    url: String,
    updated_at: String,
    is_draft: bool,
}

#[derive(Deserialize)]
struct GhAuthor {
    login: String,
}

/// The repository's open PRs waiting on the user: both searches, a PR in
/// both listed once with both reasons, newest update first.
fn waiting_in(gh: &Gh, slug: &str, project: Option<&str>) -> Result<Vec<WaitingPull>, String> {
    let mut pulls: Vec<WaitingPull> = Vec::new();
    for (reason, search) in SEARCHES {
        for p in pr_list(gh, slug, search)? {
            if let Some(seen) = pulls.iter_mut().find(|w| w.number == p.number) {
                if !seen.reasons.contains(&reason) {
                    seen.reasons.push(reason);
                }
                continue;
            }
            pulls.push(WaitingPull {
                ticket_key: ticket_key(&p.title, &p.head_ref_name, project),
                number: p.number,
                title: p.title,
                author: p.author.map(|a| a.login).unwrap_or_default(),
                branch: p.head_ref_name,
                url: p.url,
                updated_at: p.updated_at,
                is_draft: p.is_draft,
                head_sha: p.head_ref_oid,
                reasons: vec![reason],
            });
        }
    }
    pulls.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    Ok(pulls)
}

fn pr_list(gh: &Gh, slug: &str, search: &str) -> Result<Vec<GhPull>, String> {
    let mut cmd = Command::new(&gh.gh);
    cmd.args([
        "pr", "list", "-R", slug, "--state", "open", "--search", search, "--limit", LIMIT,
        "--json", FIELDS,
    ]);
    let out = match gh.output(&mut cmd) {
        Ok(Some(out)) => out,
        Ok(None) => {
            return Err(format!(
                "gh took more than {}s.",
                gh.timeout.as_secs().max(1)
            ));
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Err("gh isn't installed, or isn't on your login shell's PATH.".into());
        }
        Err(e) => return Err(format!("couldn't run gh: {e}")),
    };
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(stderr
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .map(String::from)
            .unwrap_or_else(|| format!("gh failed ({})", out.status)));
    }
    serde_json::from_slice(&out.stdout).map_err(|e| format!("gh's answer wasn't understood: {e}"))
}

/// The Jira key in a PR's title or branch: the repo's own project first
/// (`DE-2961` in `feat(DE-2961-gtg-manual-setup)`), as a whole key, else any
/// key-like `PROJ-123`. A number that runs on into another is a date or a
/// version, not a key: `Wireframes-01-12-2026` names no ticket. Ported from
/// code-review's `ticketKey` (`ui/github.ts`).
pub fn ticket_key(title: &str, branch: &str, project: Option<&str>) -> Option<String> {
    let first = |re: &Regex| {
        [title, branch].into_iter().find_map(|text| {
            re.captures_iter(text)
                .filter_map(|c| c.get(1))
                .find(|m| !runs_on(&text[m.end()..]))
                .map(|m| m.as_str().to_uppercase())
        })
    };
    if let Some(project) = project.map(str::trim).filter(|p| !p.is_empty())
        && let Ok(own) = Regex::new(&format!(
            r"(?i)(?:^|[^A-Za-z0-9])({}-\d+)",
            regex::escape(project)
        ))
        && let Some(key) = first(&own)
    {
        return Some(key);
    }
    static ANY: OnceLock<Regex> = OnceLock::new();
    first(ANY.get_or_init(|| {
        Regex::new(r"(?:^|[^A-Za-z0-9])([A-Za-z][A-Za-z0-9]*-\d+)").expect("valid regex")
    }))
}

/// Whether the text after a key-like match carries its number on into
/// another (`-12-2026`, `.2`, `/12`), as a date or a version does.
fn runs_on(rest: &str) -> bool {
    let mut chars = rest.chars();
    matches!(chars.next(), Some('-' | '.' | '/'))
        && chars.next().is_some_and(|c| c.is_ascii_digit())
}

/// `f` over every item, `THREADS` at a time, results in the items' order.
fn parallel_map<T: Sync, R: Send>(items: &[T], f: impl Fn(usize, &T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<Option<R>>> = Mutex::new(items.iter().map(|_| None).collect());
    std::thread::scope(|s| {
        for _ in 0..THREADS.min(items.len()) {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(item) = items.get(i) else { break };
                    let r = f(i, item);
                    results.lock().unwrap_or_else(|p| p.into_inner())[i] = Some(r);
                }
            });
        }
    });
    results
        .into_inner()
        .unwrap_or_else(|p| p.into_inner())
        .into_iter()
        .flatten()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    const TOKEN: &str = "jira-secret-token-9f2c";
    const DB: &str = "postgres://me:hunter2pw@db.example/app";

    struct World {
        _tmp: tempfile::TempDir,
        root: PathBuf,
        store: Store,
        gh: Gh,
    }

    impl World {
        fn calls(&self) -> Vec<String> {
            fs::read_to_string(self.root.join("gh-calls"))
                .unwrap_or_default()
                .lines()
                .map(String::from)
                .collect()
        }
    }

    fn git(dir: &Path, args: &[&str]) {
        let ok = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "git {args:?}");
    }

    fn repo(root: &Path, name: &str, origin: Option<&str>) -> PathBuf {
        let dir = root.join("src").join(name);
        fs::create_dir_all(&dir).unwrap();
        git(&dir, &["init", "-q"]);
        if let Some(url) = origin {
            git(&dir, &["remote", "add", "origin", url]);
        }
        dir
    }

    fn pull(number: u32, title: &str, branch: &str, updated: &str) -> String {
        format!(
            r#"{{"number":{number},"title":"{title}","author":{{"login":"ana"}},"headRefName":"{branch}","headRefOid":"sha{number}","url":"https://github.com/x/y/pull/{number}","updatedAt":"{updated}","isDraft":false}}"#
        )
    }

    /// A clients store, git repos and a stand-in `gh` that records its calls.
    fn world() -> World {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let bin = root.join("bin");
        fs::create_dir_all(&bin).unwrap();

        let alpha = repo(&root, "alpha", Some("git@github.com:acme/alpha.git"));
        let alpha_copy = repo(&root, "alpha-copy", Some("https://github.com/acme/alpha"));
        let beta = repo(&root, "beta", Some("git@github-work:acme/broken.git"));
        let gitlab = repo(&root, "gitlab", Some("git@gitlab.com:acme/other.git"));
        let bare = repo(&root, "bare", None);

        let clients = root.join("clients");
        fs::create_dir_all(clients.join("Acme")).unwrap();
        fs::write(
            clients.join("logins.env"),
            format!("JIRA_EMAIL=me@example.com\nJIRA_API_TOKEN={TOKEN}\n"),
        )
        .unwrap();
        fs::write(
            clients.join("Acme/client.env"),
            "JIRA_URL=https://acme.example\n",
        )
        .unwrap();
        let repo_env = |dir: &Path, project: &str| {
            format!(
                "JIRA_PROJECT={project}\nREPO_DIR={}\nDATABASE_URL={DB}\nGIT_SSH_KEY=~/.ssh/acme\n",
                dir.display()
            )
        };
        fs::write(clients.join("Acme/Alpha.env"), repo_env(&alpha, "AL")).unwrap();
        fs::write(
            clients.join("Acme/Alpha_Copy.env"),
            repo_env(&alpha_copy, "AC"),
        )
        .unwrap();
        fs::write(clients.join("Acme/Beta.env"), repo_env(&beta, "BE")).unwrap();
        fs::write(clients.join("Acme/Gitlab.env"), repo_env(&gitlab, "GL")).unwrap();
        fs::write(clients.join("Acme/Bare.env"), repo_env(&bare, "BA")).unwrap();
        fs::write(clients.join("Acme/NoDir.env"), "JIRA_PROJECT=ND\n").unwrap();
        fs::write(
            clients.join("Acme/Missing.env"),
            format!("REPO_DIR={}\n", root.join("nowhere").display()),
        )
        .unwrap();

        let alpha_review = format!(
            "[{},{}]",
            pull(
                7,
                "Fix totals",
                "feature/al-12-totals",
                "2026-11-05T10:00:00Z"
            ),
            pull(
                9,
                "DE-4 and AL-30 rounding",
                "fix/x",
                "2026-11-06T10:00:00Z"
            ),
        );
        let alpha_assigned = format!(
            "[{},{}]",
            pull(
                7,
                "Fix totals",
                "feature/al-12-totals",
                "2026-11-05T10:00:00Z"
            ),
            pull(3, "Chore", "ABC-5-chore", "2026-11-07T08:00:00Z"),
        );
        let script = format!(
            r#"#!/bin/sh
echo "$*" >> "{rec}"
case "$*" in
  "repo view"*)
    url=$(git remote get-url origin)
    case "$url" in
      *alpha*) echo "acme/alpha" ;;
      *broken*) echo "acme/broken" ;;
      *) echo "no GitHub remote" >&2; exit 1 ;;
    esac ;;
  *"-R acme/alpha"*"review-requested:@me"*) printf '%s' '{alpha_review}' ;;
  *"-R acme/alpha"*"assignee:@me"*) printf '%s' '{alpha_assigned}' ;;
  *"-R acme/broken"*) printf '\nHTTP 404: Not Found (https://api.github.com/graphql)\nmore\n' >&2; exit 1 ;;
  *) echo "unexpected" >&2; exit 2 ;;
esac
"#,
            rec = root.join("gh-calls").display()
        );
        let gh_path = bin.join("gh");
        fs::write(&gh_path, script).unwrap();
        fs::set_permissions(&gh_path, fs::Permissions::from_mode(0o755)).unwrap();

        let env = BTreeMap::from([
            (
                "PATH".to_string(),
                format!("{}:/usr/bin:/bin", bin.display()),
            ),
            ("HOME".to_string(), root.display().to_string()),
        ]);
        World {
            store: Store::at(&clients),
            gh: Gh::new(env),
            root,
            _tmp: tmp,
        }
    }

    #[test]
    fn reads_each_github_repository_once_with_merged_reasons() {
        let w = world();
        let mut slugs = HashMap::new();
        let got = read(&w.store, &w.gh, &mut slugs);

        // Alpha and Alpha_Copy share acme/alpha: read once, under Alpha.
        // Gitlab, Bare, NoDir and Missing are skipped silently.
        let names: Vec<(&str, &str)> = got
            .repos
            .iter()
            .map(|r| (r.repo.as_str(), r.slug.as_str()))
            .collect();
        assert_eq!(names, [("Alpha", "acme/alpha"), ("Beta", "acme/broken")]);
        let lists = |slug: &str| {
            w.calls()
                .iter()
                .filter(|c| c.starts_with("pr list") && c.contains(&format!("-R {slug} ")))
                .count()
        };
        assert_eq!(lists("acme/alpha"), 2, "{:?}", w.calls());
        // A repo that fails stops at its first search.
        assert_eq!(lists("acme/broken"), 1, "{:?}", w.calls());

        let alpha = &got.repos[0];
        assert_eq!(alpha.client, "Acme");
        assert_eq!(alpha.error, None);
        let numbers: Vec<u32> = alpha.pulls.iter().map(|p| p.number).collect();
        assert_eq!(numbers, [3, 9, 7], "newest update first");
        let seven = &alpha.pulls[2];
        assert_eq!(
            seven.reasons,
            [PullReason::Review, PullReason::Assigned],
            "listed once with both reasons"
        );
        assert_eq!(seven.author, "ana");
        assert_eq!(seven.branch, "feature/al-12-totals");
        assert_eq!(seven.head_sha, "sha7");
        assert_eq!(seven.ticket_key.as_deref(), Some("AL-12"));
        assert_eq!(alpha.pulls[1].reasons, [PullReason::Review]);
        assert_eq!(alpha.pulls[1].ticket_key.as_deref(), Some("AL-30"));
        assert_eq!(alpha.pulls[0].reasons, [PullReason::Assigned]);
        assert_eq!(alpha.pulls[0].ticket_key.as_deref(), Some("ABC-5"));

        // A failing repo says why; the other still returns.
        let beta = &got.repos[1];
        assert!(beta.pulls.is_empty());
        assert_eq!(
            beta.error.as_deref(),
            Some("Couldn't read acme/broken: HTTP 404: Not Found (https://api.github.com/graphql)")
        );
        assert!(got.fetched_at.ends_with('Z'));

        // The slugs gh named are remembered: a second read doesn't ask again.
        let views = |w: &World| {
            w.calls()
                .iter()
                .filter(|c| c.starts_with("repo view"))
                .count()
        };
        assert_eq!(views(&w), 3);
        read(&w.store, &w.gh, &mut slugs);
        assert_eq!(views(&w), 3);
    }

    #[test]
    fn never_returns_a_secret() {
        let w = world();
        let got = read(&w.store, &w.gh, &mut HashMap::new());
        let json = serde_json::to_string(&got).unwrap();
        for secret in [TOKEN, DB, "hunter2pw", "me@example.com", ".ssh/acme"] {
            assert!(!json.contains(secret), "{secret} in {json}");
        }
        assert!(
            json.contains(r#""reasons":["review","assigned"]"#),
            "{json}"
        );
    }

    #[test]
    fn without_gh_every_repo_says_so() {
        let w = world();
        fs::remove_file(w.root.join("bin/gh")).unwrap();
        let got = read(&w.store, &w.gh, &mut HashMap::new());
        // The slugs come from `origin` when gh can't name them.
        assert_eq!(got.repos.len(), 2);
        for r in &got.repos {
            assert_eq!(
                r.error.as_deref(),
                Some(
                    format!(
                        "Couldn't read {}: gh isn't installed, or isn't on your login shell's PATH.",
                        r.slug
                    )
                    .as_str()
                )
            );
        }
        assert_eq!(got.repos[1].slug, "acme/broken");
    }

    #[test]
    fn a_slow_gh_times_out() {
        let mut w = world();
        let gh_path = w.root.join("bin/gh");
        fs::write(&gh_path, "#!/bin/sh\nsleep 5\n").unwrap();
        w.gh.timeout = Duration::from_millis(200);
        let started = Instant::now();
        let err = waiting_in(&w.gh, "acme/alpha", None).unwrap_err();
        assert!(err.starts_with("gh took more than"), "{err}");
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn ticket_keys_prefer_the_project_as_a_whole_key() {
        let key = |t: &str, b: &str, p: Option<&str>| ticket_key(t, b, p);
        // The project's key in the branch beats another key in the title.
        assert_eq!(
            key("ABC-5 tidy", "feat/de-3215-fix", Some("DE")).as_deref(),
            Some("DE-3215")
        );
        // The title before the branch.
        assert_eq!(
            key("feat(DE-2961-gtg)", "de-1", Some("DE")).as_deref(),
            Some("DE-2961")
        );
        // Whole keys only: CODE-12 isn't DE-12.
        assert_eq!(
            key("CODE-12", "main", Some("DE")).as_deref(),
            Some("CODE-12")
        );
        assert_eq!(key("xDE-12", "main", Some("DE")).as_deref(), Some("XDE-12"));
        assert_eq!(
            key("DE-123x", "main", Some("DE")).as_deref(),
            Some("DE-123")
        );
        // Any key-like name without the project, title first.
        assert_eq!(key("Fix XY-9", "ab-1", None).as_deref(), Some("XY-9"));
        assert_eq!(key("Fix it", "ab-1-x", Some("")).as_deref(), Some("AB-1"));
        assert_eq!(key("Fix it", "main", Some("DE")), None);
        // A date or a version isn't a key, in the title or the branch.
        assert_eq!(
            key(
                "Feature/Wireframes-01-12-2026",
                "feature/trading-changes-01-12-2026",
                Some("DE")
            ),
            None
        );
        assert_eq!(key("Bump v-1.2", "release-2026/11", None), None);
        // But a real key after one still counts.
        assert_eq!(
            key(
                "Wireframes-01-12-2026",
                "feature/DE-77-wireframes",
                Some("DE")
            )
            .as_deref(),
            Some("DE-77")
        );
        assert_eq!(
            key("Release-01-12 for XY-9", "main", None).as_deref(),
            Some("XY-9")
        );
        // A project with regex characters is taken literally.
        assert_eq!(key("A.B-1", "main", Some("A.B")).as_deref(), Some("A.B-1"));
        assert_eq!(key("AxB-1", "main", Some("A.B")).as_deref(), Some("AXB-1"));
    }

    #[test]
    fn github_slugs_from_remotes() {
        for (url, slug) in [
            ("git@github.com:acme/alpha.git", Some("acme/alpha")),
            ("https://github.com/acme/alpha", Some("acme/alpha")),
            ("https://github.com/acme/alpha.git/", Some("acme/alpha")),
            ("ssh://git@github.com/acme/alpha.git", Some("acme/alpha")),
            ("ssh://git@github.com:22/acme/alpha.git", Some("acme/alpha")),
            ("git@github-work:acme/alpha.git", Some("acme/alpha")),
            ("git@gitlab.com:acme/alpha.git", None),
            ("/srv/git/alpha", None),
        ] {
            assert_eq!(github_slug(url).as_deref(), slug, "{url}");
        }
    }

    fn pulls(at: &str) -> WaitingPulls {
        WaitingPulls {
            repos: Vec::new(),
            fetched_at: at.into(),
        }
    }

    #[test]
    fn caches_until_refresh_or_expiry() {
        let cache = WaitingPullsCache::default();
        assert_eq!(cache.get(false, |_| pulls("1")).fetched_at, "1");
        assert_eq!(cache.get(false, |_| pulls("2")).fetched_at, "1");
        assert_eq!(cache.get(true, |_| pulls("3")).fetched_at, "3");
        assert_eq!(cache.get(false, |_| pulls("4")).fetched_at, "3");

        let short = WaitingPullsCache::new(Duration::from_millis(50));
        assert_eq!(short.get(false, |_| pulls("1")).fetched_at, "1");
        std::thread::sleep(Duration::from_millis(80));
        assert_eq!(short.get(false, |_| pulls("2")).fetched_at, "2");
    }

    #[test]
    fn a_caller_waiting_for_a_read_gets_its_result() {
        let cache = WaitingPullsCache::default();
        let reads = AtomicUsize::new(0);
        let results: Vec<String> = std::thread::scope(|s| {
            let first = s.spawn(|| {
                cache.get(true, |_| {
                    reads.fetch_add(1, Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(300));
                    pulls("first")
                })
            });
            std::thread::sleep(Duration::from_millis(100));
            let second = s.spawn(|| {
                cache.get(true, |_| {
                    reads.fetch_add(1, Ordering::SeqCst);
                    pulls("second")
                })
            });
            vec![
                first.join().unwrap().fetched_at,
                second.join().unwrap().fetched_at,
            ]
        });
        assert_eq!(results, ["first", "first"]);
        assert_eq!(reads.load(Ordering::SeqCst), 1);
    }
}
