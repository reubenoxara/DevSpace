//! Pull request reviews: runner agents whose workspace is `pullRequest`.
//!
//! The target names a ticket (`ABC-123`, whose open PR is found by the key in
//! its title or branch), a PR (`pr456`, or `NOTICKET-456`, which has no
//! ticket) or both (`ABC-123 pr456`). Before the agent starts, the runner
//! reads the PR and its review threads with the user's `gh`, fetches its head
//! into the client's repository and makes a detached worktree there, and
//! writes the PR's diff, so the agent never needs GitHub or the network.
//!
//! A key alone finds the one open PR with the key in its title or branch, and
//! a PR with no ticket gets `NOTICKET-<n>` as a stand-in key.
//!
//! What the runner writes to the agent's `out/pulls/`, each named
//! `<owner>__<repo>-<KEY>-pr<n>` (also the run's lock, so two reviews of one
//! PR never overlap), files `600`:
//!
//! - `.json`: the PR's view, its review threads with whether each is resolved
//!   or outdated, and the user's own login as `viewer`.
//! - `-images/`: the images in its description, conversation and threads
//!   ([`save_images`]), each listed beside its comment.
//! - `.diff` and `.sha` (the commit reviewed), and `.since.diff` for a
//!   follow-up review.
//!
//! The agent reads `out/pulls/` but can't write there. A read-only agent's
//! worktree is detached and reset after the run.
//!
//! An `edit` agent ([`AgentDef::fixes_pull_request`](super::AgentDef)) fixes
//! the PR instead: its worktree is on a branch of its own,
//! `agent/<id>/<name>`, made again at the PR's head every run, and keeps the
//! commits the agent makes there for a publish step to push after Continue
//! (jira-pickup's `publish-pr.sh --pr <n>`). It runs even with no new commits
//! on the PR, and an earlier run's commits that were never published are kept
//! on a `-kept-` branch rather than lost.
//!
//! A PR reviewed before gets a follow-up review of the commits since (unless
//! its `FULL` input is on), with the earlier report kept as `roundN`; with no
//! new commits nothing runs. `REVISE` folds the notes into the existing report
//! without fetching or reviewing again. Nothing here is pushed, posted or
//! commented.

use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use regex::Regex;
use serde_json::{Value, json};

use super::run::{Client, Repo, Setup, keep_earlier_round, next_round, round_path};

/// What a pull request agent's target names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// A ticket key, e.g. `ABC-123`.
    pub key: Option<String>,
    /// A PR number.
    pub pr: Option<u64>,
}

impl Target {
    /// `ABC-123`, `pr456`, `ABC-123 pr456` or `NOTICKET-456`, any case.
    pub fn parse(target: &str) -> Result<Target, String> {
        static KEY: OnceLock<Regex> = OnceLock::new();
        let key_re =
            KEY.get_or_init(|| Regex::new(r"^[A-Z][A-Z0-9]+-[0-9]+$").expect("valid regex"));
        let usage = "Name a ticket, a PR or both: ABC-123, pr456 or ABC-123 pr456.";
        let mut key = None;
        let mut pr = None;
        let set_pr = |n: u64, pr: &mut Option<u64>| -> Result<(), String> {
            match *pr {
                Some(m) if m != n => Err(format!("That names two PRs. {usage}")),
                _ => {
                    *pr = Some(n);
                    Ok(())
                }
            }
        };
        let words: Vec<&str> = target
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter(|w| !w.is_empty())
            .collect();
        if words.is_empty() {
            return Err(usage.into());
        }
        for word in words {
            let up = word.to_uppercase();
            let number = |rest: &str| {
                rest.parse::<u64>()
                    .ok()
                    .filter(|n| *n > 0 && rest.chars().all(|c| c.is_ascii_digit()))
            };
            if let Some(n) = up.strip_prefix("PR").and_then(number) {
                set_pr(n, &mut pr)?;
            } else if let Some(n) = up.strip_prefix("NOTICKET-").and_then(number) {
                set_pr(n, &mut pr)?;
            } else if key_re.is_match(&up) {
                if key.as_ref().is_some_and(|k| *k != up) {
                    return Err(format!("That names two tickets. {usage}"));
                }
                key = Some(up);
            } else {
                return Err(format!(
                    "`{word}` isn't a ticket key like ABC-123 or a PR like pr456."
                ));
            }
        }
        Ok(Target { key, pr })
    }
}

/// The PR a run reviews, and the key it's named by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pick {
    /// The ticket's key, or `NOTICKET-<n>` for a PR without one.
    pub key: String,
    pub number: u64,
    /// No ticket: a stand-in is written instead of a Jira fetch.
    pub no_ticket: bool,
}

/// Works out the PR: named, else the one open PR whose title or branch has
/// the ticket's key (as a whole key: `ABC-1` doesn't match `ABC-12`). When
/// revising, a key alone finds the PR by its existing report instead.
pub fn pick(
    setup: &Setup,
    slug: &str,
    target: &Target,
    revise: bool,
    reports: &Path,
    prefix: &str,
) -> Result<Pick, String> {
    match (&target.key, target.pr) {
        (Some(key), Some(number)) => Ok(Pick {
            key: key.clone(),
            number,
            no_ticket: false,
        }),
        (None, Some(number)) => Ok(Pick {
            key: format!("NOTICKET-{number}"),
            number,
            no_ticket: true,
        }),
        (Some(key), None) if revise => {
            let re = Regex::new(&format!(
                r"^{}-{}-pr([0-9]+)\.md$",
                regex::escape(prefix),
                regex::escape(key)
            ))
            .map_err(|e| e.to_string())?;
            let mut found: Vec<u64> = fs::read_dir(reports)
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().into_owned();
                    re.captures(&name)?.get(1)?.as_str().parse().ok()
                })
                .collect();
            found.sort_unstable();
            match found.as_slice() {
                [] => Err(NO_REPORT.into()),
                [n] => Ok(Pick {
                    key: key.clone(),
                    number: *n,
                    no_ticket: false,
                }),
                many => Err(format!(
                    "{key} has reports for more than one PR ({}): name one as `{key} pr<n>`.",
                    many.iter()
                        .map(|n| format!("#{n}"))
                        .collect::<Vec<_>>()
                        .join(", ")
                )),
            }
        }
        (Some(key), None) => {
            let list = gh(
                setup,
                &[
                    "pr",
                    "list",
                    "--repo",
                    slug,
                    "--state",
                    "open",
                    "--limit",
                    "200",
                    "--json",
                    "number,title,headRefName",
                ],
            )
            .map_err(|e| format!("Couldn't list {slug}'s open PRs: {e}"))?;
            let list: Value = serde_json::from_slice(&list)
                .map_err(|_| format!("gh's list of {slug}'s PRs wasn't JSON."))?;
            let re = Regex::new(&format!(
                r"(?i)(^|[^A-Za-z0-9]){}($|[^0-9])",
                regex::escape(key)
            ))
            .map_err(|e| e.to_string())?;
            let found: Vec<&Value> = list
                .as_array()
                .into_iter()
                .flatten()
                .filter(|p| {
                    let text = format!(
                        "{} {}",
                        p["title"].as_str().unwrap_or_default(),
                        p["headRefName"].as_str().unwrap_or_default()
                    );
                    re.is_match(&text)
                })
                .collect();
            match found.as_slice() {
                [] => Err(format!(
                    "No open PR has {key} in its title or branch: name one as `{key} pr<n>`."
                )),
                [p] => Ok(Pick {
                    key: key.clone(),
                    number: p["number"]
                        .as_u64()
                        .ok_or("gh listed a PR without a number.")?,
                    no_ticket: false,
                }),
                many => Err(format!(
                    "More than one open PR has {key} in its title or branch ({}): name one as `{key} pr<n>`.",
                    many.iter()
                        .map(|p| format!(
                            "#{} {}",
                            p["number"],
                            p["title"].as_str().unwrap_or_default()
                        ))
                        .collect::<Vec<_>>()
                        .join("; ")
                )),
            }
        }
        (None, None) => Err("Name a ticket, a PR or both: ABC-123, pr456 or ABC-123 pr456.".into()),
    }
}

const NO_REPORT: &str = "There's no report to revise yet: run a review first.";

/// What the agent is given about the PR, as the prompt's arguments.
#[derive(Debug, Clone, PartialEq)]
pub struct PullFiles {
    /// The PR as JSON, with its review threads.
    pub pull: PathBuf,
    /// The PR's diff against its base.
    pub diff: PathBuf,
    /// The branch it merges into, e.g. `main`.
    pub base: String,
    /// The commit reviewed.
    pub sha: String,
    pub title: String,
    /// Set for a follow-up review.
    pub follow_up: Option<FollowUp>,
    /// Fold the notes into the existing report.
    pub revise: bool,
}

/// The paths a pull request changes, from its JSON (`gh pr view`'s
/// `files`): empty when it can't be read.
pub fn changed_files(pull_json: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(pull_json) else {
        return Vec::new();
    };
    let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    v["files"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| f["path"].as_str().map(str::to_string))
        .collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct FollowUp {
    /// What changed since the last review.
    pub since: PathBuf,
    /// The last review's report, kept as `roundN`.
    pub previous: PathBuf,
    /// The commit it reviewed.
    pub reviewed: String,
}

impl PullFiles {
    /// ` pull="…" diff="…" base="origin/<base>" sha="<sha>"`, then for a
    /// follow-up ` since="…" previous="…" reviewed="<sha>"`, and for revise
    /// ` revise="1"`.
    pub fn prompt_args(&self) -> String {
        let mut p = format!(
            " pull=\"{}\" diff=\"{}\" base=\"origin/{}\" sha=\"{}\"",
            self.pull.display(),
            self.diff.display(),
            self.base,
            self.sha
        );
        if let Some(f) = &self.follow_up {
            p.push_str(&format!(
                " since=\"{}\" previous=\"{}\" reviewed=\"{}\"",
                f.since.display(),
                f.previous.display(),
                f.reviewed
            ));
        }
        if self.revise {
            p.push_str(" revise=\"1\"");
        }
        p
    }
}

/// One review's preparation: the PR, its worktree and its files.
pub(super) struct Review<'a> {
    pub setup: &'a Setup,
    pub client: &'a Client,
    pub repo: &'a Repo,
    pub number: u64,
    /// `<owner>__<repo>-<KEY>-pr<n>`, the files' and lock's name.
    pub name: &'a str,
    /// The agent's `out/`.
    pub work: &'a Path,
    pub wt: &'a Path,
    /// The branch an `edit` agent fixes the PR on; `None` for a review.
    pub branch: Option<&'a str>,
    /// A fix resuming its session (the user asked for changes): its worktree
    /// and the commits on it stay as they are.
    pub resuming: bool,
}

fn say(out: &mut dyn Write, line: String) {
    let _ = writeln!(out, "{line}");
    let _ = out.flush();
}

fn short(sha: &str) -> &str {
    &sha[..sha.len().min(7)]
}

impl Review<'_> {
    fn file(&self, dir: &str, ext: &str) -> PathBuf {
        self.work.join(dir).join(format!("{}{ext}", self.name))
    }

    fn report(&self) -> PathBuf {
        self.file("reports", ".md")
    }

    /// Reads the PR, fetches its head, makes the worktree and writes the
    /// diffs. `None` when there's nothing new to review.
    pub fn prepare(&self, out: &mut dyn Write) -> Result<Option<PullFiles>, String> {
        let (setup, client, repo, n) = (self.setup, self.client, self.repo, self.number);
        say(
            out,
            format!("Reading PR #{n} of {} from GitHub…", repo.slug),
        );
        let mut pr = fetch_pull(setup, &repo.slug, n)?;
        let base = pr["baseRefName"]
            .as_str()
            .filter(|b| !b.is_empty())
            .ok_or_else(|| format!("GitHub didn't say which branch PR #{n} merges into."))?
            .to_string();
        let title = pr["title"].as_str().unwrap_or_default().to_string();
        say(
            out,
            format!(
                "PR #{n} ({} by {} → {base}): {title}",
                pr["headRefName"].as_str().unwrap_or("?"),
                pr["author"]["login"].as_str().unwrap_or("?"),
            ),
        );

        // pull/<n>/head works for branches from forks too.
        repo.git(setup, client, &["fetch", "--quiet", "origin", &base])?;
        // The head is asked for by name and fetched by commit, never read back
        // from FETCH_HEAD: reviews of one repository run side by side, and
        // each fetch rewrites that file.
        let head_ref = format!("refs/pull/{n}/head");
        let listed = repo.git_out(setup, client, &["ls-remote", "origin", &head_ref])?;
        let sha = listed
            .split_whitespace()
            .next()
            .filter(|s| s.len() >= 40 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or_else(|| format!("GitHub has no head for PR #{n} ({head_ref})."))?
            .to_string();
        repo.git(setup, client, &["fetch", "--quiet", "origin", &sha])?;
        if let Some(head) = pr["headRefOid"]
            .as_str()
            .filter(|h| !h.is_empty() && *h != sha)
        {
            say(
                out,
                format!(
                    "GitHub says the PR's head is {}, but the fetch got {}: reviewing {}.",
                    short(head),
                    short(&sha),
                    short(&sha)
                ),
            );
        }

        // Reviewed before? Then this is a follow-up, unless Full review.
        let report = self.report();
        let sha_file = self.file("pulls", ".sha");
        let old = report
            .is_file()
            .then(|| fs::read_to_string(&sha_file).ok())
            .flatten()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let mut since_old = None;
        if let Some(old) = &old {
            if *old == sha && !setup.full && self.branch.is_none() {
                say(
                    out,
                    format!(
                        "No new commits since the last review ({}); tick Full review to review it again.",
                        short(old)
                    ),
                );
                return Ok(None);
            }
            if !self.commit_exists(old) {
                say(
                    out,
                    format!(
                        "The commit the last review read ({}) is gone (force-pushed?), so this is a full review.",
                        short(old)
                    ),
                );
            } else if !setup.full && *old != sha {
                since_old = Some(old.clone());
            }
        }

        // The images in the PR's comments, for the agent to open.
        let (saved, failed) = save_images(setup, &mut pr, &self.file("pulls", "-images"));
        if saved + failed > 0 {
            say(
                out,
                format!(
                    "  {saved} image{} from the PR's description and comments{}",
                    if saved == 1 { "" } else { "s" },
                    if failed > 0 {
                        format!(" ({failed} couldn't be downloaded)")
                    } else {
                        String::new()
                    }
                ),
            );
        }
        let pull_file = self.file("pulls", ".json");
        crate::envfile::write_atomic(
            &pull_file,
            &serde_json::to_string_pretty(&pr).unwrap_or_default(),
            0o600,
        )
        .map_err(|e| e.to_string())?;

        // A review's is detached at the commit fetched: nothing to push. A
        // fix's is on its own branch there, keeping what wasn't published.
        if self.resuming {
            say(
                out,
                "Worktree kept from the run this one resumes, with its commits.".into(),
            );
        } else {
            if let Some(b) = self.branch {
                self.keep_unpublished(b, &sha, out)?;
            }
            repo.add_worktree(setup, client, self.wt, &sha, self.branch)?;
        }
        say(
            out,
            format!(
                "Worktree at PR #{n}'s head ({}){}: {}",
                short(&sha),
                self.branch.map(|b| format!(" on {b}")).unwrap_or_default(),
                crate::paths::tilde(self.wt)
            ),
        );
        let diff = self.file("pulls", ".diff");
        self.diff_to(&["diff", &format!("origin/{base}...HEAD")], &diff)?;
        let since = self.file("pulls", ".since.diff");
        match &since_old {
            // What the developer changed since (after a rebase, also what
            // came in from the base branch).
            Some(old) => self.diff_to(&["diff", old, "HEAD"], &since)?,
            None if !setup.dry_run => {
                let _ = fs::remove_file(&since);
            }
            None => {}
        }

        // Keep the earlier round: its report and the commit it read.
        let previous = if !report.is_file() {
            None
        } else if setup.dry_run {
            Some(round_path(&report, next_round(&report)))
        } else {
            let round = keep_earlier_round(&report)
                .ok_or("Couldn't keep the earlier report as a round.")?;
            if let Some(old) = &old {
                crate::envfile::write_atomic(
                    &self.file("pulls", &format!(".round{round}.sha")),
                    &format!("{old}\n"),
                    0o600,
                )
                .map_err(|e| e.to_string())?;
            }
            Some(round_path(&report, round))
        };
        if !setup.dry_run {
            crate::envfile::write_atomic(&sha_file, &format!("{sha}\n"), 0o600)
                .map_err(|e| e.to_string())?;
        }
        let kept = previous
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|f| {
                format!(
                    "; the previous review {} kept as {}",
                    if setup.dry_run { "would be" } else { "is" },
                    f.to_string_lossy()
                )
            })
            .unwrap_or_default();
        say(
            out,
            match &since_old {
                Some(old) => format!(
                    "Follow-up review of the commits since {}{kept}.",
                    short(old)
                ),
                None => format!("Full review{kept}."),
            },
        );
        Ok(Some(PullFiles {
            pull: pull_file,
            diff,
            base,
            sha,
            title,
            follow_up: since_old
                .zip(previous)
                .map(|(reviewed, previous)| FollowUp {
                    since,
                    previous,
                    reviewed,
                }),
            revise: false,
        }))
    }

    /// Revise: the existing report, the commit it read and its worktree
    /// (made again at that commit if it's gone). No fetch from GitHub, no new
    /// round; the report is copied to `<name>.before-revise.md` first.
    pub fn prepare_revise(&self, out: &mut dyn Write) -> Result<Option<PullFiles>, String> {
        let (setup, client, repo, n) = (self.setup, self.client, self.repo, self.number);
        let report = self.report();
        if !report.is_file() {
            return Err(NO_REPORT.into());
        }
        let sha = fs::read_to_string(self.file("pulls", ".sha"))
            .map(|s| s.trim().to_string())
            .ok()
            .filter(|s| !s.is_empty())
            .ok_or("There's no record of the commit the review read: run a review first.")?;
        let pull_file = self.file("pulls", ".json");
        let pr: Value = fs::read_to_string(&pull_file)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        let base = pr["baseRefName"]
            .as_str()
            .filter(|b| !b.is_empty())
            .unwrap_or(&repo.base)
            .to_string();
        if !self.wt.join(".git").exists() {
            say(
                out,
                format!(
                    "The review's worktree is gone: making it again at {}.",
                    short(&sha)
                ),
            );
            // The commit may only be on GitHub now.
            let _ = repo.git(
                setup,
                client,
                &["fetch", "--quiet", "origin", &format!("pull/{n}/head")],
            );
            if !self.commit_exists(&sha) {
                return Err(format!(
                    "The commit the review read ({}) is gone from the repository (force-pushed?): run a review instead.",
                    short(&sha)
                ));
            }
            repo.add_worktree(setup, client, self.wt, &sha, None)?;
        }
        let diff = self.file("pulls", ".diff");
        if !diff.is_file() {
            let _ = repo.git(setup, client, &["fetch", "--quiet", "origin", &base]);
            self.diff_to(&["diff", &format!("origin/{base}...HEAD")], &diff)?;
        }
        let name = report
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_default();
        if setup.dry_run {
            say(
                out,
                format!("Would revise {name} with the notes, without reviewing again."),
            );
        } else {
            let before = self.file("reports", ".before-revise.md");
            fs::copy(&report, &before).map_err(|e| e.to_string())?;
            fs::set_permissions(&before, fs::Permissions::from_mode(0o600))
                .map_err(|e| e.to_string())?;
            say(
                out,
                format!(
                    "Revising {name} with the notes, without reviewing again (PR #{n} at {}); it was {} before.",
                    short(&sha),
                    before
                        .file_name()
                        .map(|f| f.to_string_lossy().into_owned())
                        .unwrap_or_default()
                ),
            );
        }
        Ok(Some(PullFiles {
            pull: pull_file,
            diff,
            base,
            sha,
            title: pr["title"].as_str().unwrap_or_default().to_string(),
            follow_up: None,
            revise: true,
        }))
    }

    /// An earlier fix's commits that aren't on the PR's head (never
    /// published), kept on `<branch>-kept-<stamp>` before the branch is made
    /// again at `sha`.
    fn keep_unpublished(&self, branch: &str, sha: &str, out: &mut dyn Write) -> Result<(), String> {
        let (setup, client, repo) = (self.setup, self.client, self.repo);
        let refname = format!("refs/heads/{branch}");
        if repo
            .git_out(
                setup,
                client,
                &["rev-parse", "--verify", "--quiet", &refname],
            )
            .is_err()
        {
            return Ok(());
        }
        let ahead = repo.git_out(setup, client, &["rev-list", &format!("{sha}..{refname}")])?;
        if ahead.trim().is_empty() {
            return Ok(());
        }
        let kept = format!("{branch}-kept-{}", super::run::chrono_stamp());
        repo.git(setup, client, &["branch", &kept, &refname]).map_err(|e| {
            format!(
                "The worktree has an earlier run's unpublished commits that couldn't be kept ({e}), so it wasn't started again."
            )
        })?;
        say(
            out,
            format!("The earlier run's unpublished commits are kept on {kept}."),
        );
        Ok(())
    }

    fn commit_exists(&self, sha: &str) -> bool {
        Command::new(&self.setup.git)
            .arg("-C")
            .arg(&self.repo.dir)
            .args(["cat-file", "-e", &format!("{sha}^{{commit}}")])
            .output()
            .is_ok_and(|o| o.status.success())
    }

    /// git in the worktree, its output written to `file` (mode 600).
    fn diff_to(&self, args: &[&str], file: &Path) -> Result<(), String> {
        let o = Command::new(&self.setup.git)
            .arg("-C")
            .arg(self.wt)
            .args(args)
            .output()
            .map_err(|e| format!("Couldn't run git: {e}"))?;
        if !o.status.success() {
            return Err(format!(
                "git {} failed: {}",
                args.join(" "),
                String::from_utf8_lossy(&o.stderr).trim()
            ));
        }
        crate::envfile::write_bytes_atomic(file, &o.stdout, 0o600).map_err(|e| e.to_string())
    }
}

/// The fields `gh pr view` gives the agent.
const PR_FIELDS: &str = "number,url,title,body,author,state,isDraft,baseRefName,headRefName,headRefOid,commits,files,comments,reviews,reviewDecision,statusCheckRollup";

/// The PR with its inline review threads (`review_threads`, each comment
/// marked with whether its thread is resolved or outdated when GitHub says)
/// and the user's own login (`viewer`), read with the user's `gh`.
pub fn fetch_pull(setup: &Setup, slug: &str, number: u64) -> Result<Value, String> {
    let n = number.to_string();
    let view = gh(
        setup,
        &["pr", "view", &n, "--repo", slug, "--json", PR_FIELDS],
    )
    .map_err(|e| format!("Couldn't read PR #{n} of {slug}: {e}"))?;
    let mut pr: Value = serde_json::from_slice(&view)
        .map_err(|_| format!("gh's answer for PR #{n} wasn't JSON."))?;
    if !pr.is_object() {
        return Err(format!("gh's answer for PR #{n} wasn't a PR."));
    }
    let pages = gh(
        setup,
        &[
            "api",
            "--paginate",
            "-H",
            FULL_JSON,
            "-X",
            "GET",
            &format!("repos/{slug}/pulls/{n}/comments"),
        ],
    )
    .map_err(|e| format!("Couldn't read PR #{n}'s review threads: {e}"))?;
    let mut threads = review_threads(&pages);
    // Which threads are resolved or outdated, by comment: a reply is only
    // worth suggesting in a thread that's still open. Optional: without it
    // the review still runs, and the fields are left out.
    let [owner, name] = slug.splitn(2, '/').collect::<Vec<_>>()[..] else {
        return Err(format!("`{slug}` isn't owner/name."));
    };
    if let Ok(pages) = gh(
        setup,
        &[
            "api",
            "graphql",
            "--paginate",
            "-F",
            &format!("owner={owner}"),
            "-F",
            &format!("name={name}"),
            "-F",
            &format!("number={n}"),
            "-f",
            &format!("query={THREADS}"),
        ],
    ) {
        let status = thread_status(&pages);
        for c in &mut threads {
            if let Some((resolved, outdated)) = c["id"].as_u64().and_then(|id| status.get(&id)) {
                c["thread_resolved"] = Value::from(*resolved);
                c["thread_outdated"] = Value::from(*outdated);
            }
        }
    }
    pr["review_threads"] = Value::from(threads);
    // Whose comments are the user's: the login `gh` reads as.
    pr["viewer"] = gh(setup, &["api", "user", "-q", ".login"])
        .ok()
        .map(|o| String::from_utf8_lossy(&o).trim().to_string())
        .filter(|l| !l.is_empty())
        .map_or(Value::Null, Value::from);
    // The description and conversation as GitHub renders them, for their
    // images' signed links (`save_images`). Optional, like the above.
    if let Ok(html) = gh(
        setup,
        &[
            "api",
            "-H",
            FULL_JSON,
            "-X",
            "GET",
            &format!("repos/{slug}/pulls/{n}"),
            "-q",
            ".body_html // \"\"",
        ],
    ) {
        pr["body_html"] = Value::from(String::from_utf8_lossy(&html).trim().to_string());
    }
    if let Ok(pages) = gh(
        setup,
        &[
            "api",
            "--paginate",
            "-H",
            FULL_JSON,
            "-X",
            "GET",
            &format!("repos/{slug}/issues/{n}/comments"),
        ],
    ) {
        let html: std::collections::HashMap<String, String> =
            serde_json::Deserializer::from_slice(&pages)
                .into_iter::<Value>()
                .map_while(Result::ok)
                .flat_map(|page| page.as_array().cloned().unwrap_or_default())
                .filter_map(|c| {
                    Some((
                        c["html_url"].as_str()?.to_string(),
                        c["body_html"].as_str()?.to_string(),
                    ))
                })
                .collect();
        for c in pr["comments"].as_array_mut().into_iter().flatten() {
            if let Some(h) = c["url"].as_str().and_then(|u| html.get(u)) {
                c["body_html"] = Value::from(h.clone());
            }
        }
    }
    Ok(pr)
}

/// GitHub's JSON with each body also rendered as HTML (`body_html`), where a
/// private repo's images are short-lived signed links.
const FULL_JSON: &str = "Accept: application/vnd.github.full+json";
/// Most images taken from one PR, and largest one.
const MAX_IMAGES: usize = 30;
const MAX_IMAGE_BYTES: &str = "10485760";

/// Downloads the images in the PR's description, conversation and review
/// threads into `dir` (made afresh), and lists each one's file beside its
/// comment (`images`; the description's are `body_images`). The rendered
/// HTML is taken out again. Only GitHub's own image hosts are fetched, and
/// only files that are images by their first bytes (PNG, JPEG, GIF or WebP)
/// are kept, at most [`MAX_IMAGES`] of 10 MB each, as files `600`. Returns how
/// many were saved and how many couldn't be.
pub fn save_images(setup: &Setup, pr: &mut Value, dir: &Path) -> (usize, usize) {
    let _ = fs::remove_dir_all(dir);
    let (mut saved, mut failed) = (0, 0);
    let mut take = |html: Option<&str>, stem: String| -> Vec<Value> {
        let mut files = Vec::new();
        for (i, url) in html
            .map(image_urls)
            .unwrap_or_default()
            .into_iter()
            .enumerate()
        {
            if saved >= MAX_IMAGES {
                failed += 1;
                continue;
            }
            let bytes = super::run::curl(
                setup,
                "",
                &[
                    "-L",
                    "--max-filesize",
                    MAX_IMAGE_BYTES,
                    "--max-time",
                    "30",
                    &url,
                ],
            );
            let Some(ext) = bytes.as_deref().ok().and_then(image_kind) else {
                failed += 1;
                continue;
            };
            let file = dir.join(format!("{stem}-{}.{ext}", i + 1));
            let written = fs::create_dir_all(dir)
                .and_then(|_| fs::set_permissions(dir, fs::Permissions::from_mode(0o700)))
                .map_err(|e| e.to_string())
                .and_then(|_| {
                    crate::envfile::write_bytes_atomic(
                        &file,
                        bytes.as_deref().unwrap_or_default(),
                        0o600,
                    )
                    .map_err(|e| e.to_string())
                });
            if written.is_ok() {
                saved += 1;
                files.push(Value::from(file.to_string_lossy().into_owned()));
            } else {
                failed += 1;
            }
        }
        files
    };
    let body = pr["body_html"].as_str().map(String::from);
    let found = take(body.as_deref(), "description".into());
    if !found.is_empty() {
        pr["body_images"] = Value::from(found);
    }
    for (key, stem) in [("comments", "comment"), ("review_threads", "thread")] {
        for (i, c) in pr[key].as_array_mut().into_iter().flatten().enumerate() {
            let id = c["id"]
                .as_u64()
                .map_or_else(|| (i + 1).to_string(), |id| id.to_string());
            let html = c["body_html"].as_str().map(String::from);
            let found = take(html.as_deref(), format!("{stem}-{id}"));
            if let Some(o) = c.as_object_mut() {
                o.remove("body_html");
                if !found.is_empty() {
                    o.insert("images".into(), Value::from(found));
                }
            }
        }
    }
    if let Some(o) = pr.as_object_mut() {
        o.remove("body_html");
    }
    (saved, failed)
}

/// The `<img src>` links in GitHub's rendered HTML that point at GitHub's
/// own image hosts, in order, each once.
fn image_urls(html: &str) -> Vec<String> {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE
        .get_or_init(|| regex::Regex::new(r#"<img\b[^>]*?\ssrc="([^"]+)""#).expect("valid regex"));
    const HOSTS: &[&str] = &[
        "https://private-user-images.githubusercontent.com/",
        "https://user-images.githubusercontent.com/",
        "https://github.com/user-attachments/assets/",
        "https://objects.githubusercontent.com/",
    ];
    let mut urls: Vec<String> = Vec::new();
    for m in re.captures_iter(html) {
        let url = m[1].replace("&amp;", "&");
        if HOSTS.iter().any(|h| url.starts_with(h)) && !urls.contains(&url) {
            urls.push(url);
        }
    }
    urls
}

/// The file extension for an image's first bytes; `None` for anything else.
fn image_kind(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("jpg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("gif")
    } else if bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("webp")
    } else {
        None
    }
}

/// The PR's review threads, each with its comments' ids, for `thread_status`.
const THREADS: &str = "query($owner: String!, $name: String!, $number: Int!, $endCursor: String) { repository(owner: $owner, name: $name) { pullRequest(number: $number) { reviewThreads(first: 100, after: $endCursor) { pageInfo { hasNextPage endCursor } nodes { isResolved isOutdated comments(first: 100) { nodes { databaseId } } } } } } }";

/// Comment id → whether its thread is (resolved, outdated), from every page
/// `gh api graphql --paginate` printed.
fn thread_status(pages: &[u8]) -> std::collections::HashMap<u64, (bool, bool)> {
    let mut status = std::collections::HashMap::new();
    for page in serde_json::Deserializer::from_slice(pages)
        .into_iter::<Value>()
        .map_while(Result::ok)
    {
        let nodes = &page["data"]["repository"]["pullRequest"]["reviewThreads"]["nodes"];
        for t in nodes.as_array().into_iter().flatten() {
            let flags = (
                t["isResolved"].as_bool().unwrap_or(false),
                t["isOutdated"].as_bool().unwrap_or(false),
            );
            for c in t["comments"]["nodes"].as_array().into_iter().flatten() {
                if let Some(id) = c["databaseId"].as_u64() {
                    status.insert(id, flags);
                }
            }
        }
    }
    status
}

/// `gh api --paginate` prints each page's array one after another; their
/// comments, each as `{id, in_reply_to_id, user, path, line, original_line,
/// side, diff_hunk, body, created_at}`.
fn review_threads(pages: &[u8]) -> Vec<Value> {
    serde_json::Deserializer::from_slice(pages)
        .into_iter::<Value>()
        .map_while(Result::ok)
        .flat_map(|page| page.as_array().cloned().unwrap_or_default())
        .map(|c| {
            json!({
                "id": c["id"],
                "in_reply_to_id": c["in_reply_to_id"],
                "user": c["user"]["login"],
                "path": c["path"],
                "line": c["line"],
                "original_line": c["original_line"],
                "side": c["side"],
                "diff_hunk": c["diff_hunk"],
                "body": c["body"],
                "created_at": c["created_at"],
                // For its images; `save_images` takes it out again.
                "body_html": c["body_html"],
            })
        })
        .collect()
}

/// A read with the user's `gh`; its output, or what it said went wrong.
fn gh(setup: &Setup, args: &[&str]) -> Result<Vec<u8>, String> {
    let o = Command::new(&setup.gh)
        .args(args)
        .output()
        .map_err(|e| format!("Couldn't run gh: {e}"))?;
    if o.status.success() {
        Ok(o.stdout)
    } else {
        Err(String::from_utf8_lossy(&o.stderr).trim().to_string())
    }
}

/// A ticket for a PR that has none, so the skill reads the same file either way.
pub fn write_stand_in(file: &Path, key: &str, title: &str) -> Result<(), String> {
    let ticket = json!({
        "key": key,
        "no_ticket": true,
        "fields": { "summary": title, "description": null, "comment": { "comments": [] } },
    });
    crate::envfile::write_atomic(
        file,
        &serde_json::to_string_pretty(&ticket).unwrap_or_default(),
        0o600,
    )
    .map_err(|e| e.to_string())
}

/// The PR's files are the runner's: the agent reads them but may never edit
/// or write them.
pub fn protect(settings: &mut Value, pulls: &Path) {
    let dir = pulls.to_string_lossy();
    if let Some(deny) = settings["permissions"]["deny"].as_array_mut() {
        deny.push(json!(format!("Edit(/{dir}/**)")));
        deny.push(json!(format!("Write(/{dir}/**)")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_githubs_own_images_in_rendered_html() {
        let html = r#"<p>looks odd</p><img alt="x" src="https://private-user-images.githubusercontent.com/1/a.png?jwt=e&amp;v=1">
<img src="https://camo.githubusercontent.com/abc/def"><img src="https://evil.example/x.png">
<a href="https://github.com/user-attachments/assets/b"><img src="https://github.com/user-attachments/assets/b"></a>
<img src="https://private-user-images.githubusercontent.com/1/a.png?jwt=e&amp;v=1">"#;
        assert_eq!(
            image_urls(html),
            [
                "https://private-user-images.githubusercontent.com/1/a.png?jwt=e&v=1",
                "https://github.com/user-attachments/assets/b",
            ]
        );
        assert!(image_urls("<p>no images</p>").is_empty());
    }

    #[test]
    fn keeps_only_real_images() {
        assert_eq!(image_kind(b"\x89PNG\r\n\x1a\nrest"), Some("png"));
        assert_eq!(image_kind(&[0xff, 0xd8, 0xff, 0xe0]), Some("jpg"));
        assert_eq!(image_kind(b"GIF89a.."), Some("gif"));
        assert_eq!(image_kind(b"RIFF\0\0\0\0WEBPVP8 "), Some("webp"));
        assert_eq!(image_kind(b"<html>sign in</html>"), None);
        assert_eq!(image_kind(b""), None);
    }

    #[test]
    fn reads_a_ticket_a_pr_or_both() {
        let t = |s: &str| Target::parse(s);
        assert_eq!(
            t("abc-123").unwrap(),
            Target {
                key: Some("ABC-123".into()),
                pr: None
            }
        );
        assert_eq!(
            t("PR456").unwrap(),
            Target {
                key: None,
                pr: Some(456)
            }
        );
        assert_eq!(
            t(" ABC-123  pr456 ").unwrap(),
            Target {
                key: Some("ABC-123".into()),
                pr: Some(456)
            }
        );
        assert_eq!(
            t("noticket-456").unwrap(),
            Target {
                key: None,
                pr: Some(456)
            }
        );
        for bad in [
            "",
            "pr",
            "pr0",
            "pr12x",
            "ABC",
            "ABC-1 DEF-2",
            "pr1 pr2",
            "nope",
        ] {
            assert!(t(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn reads_every_page_of_review_threads() {
        let pages = br#"[{"id":1,"user":{"login":"ana"},"path":"a.ts","line":3,"side":"RIGHT","body":"Why?","extra":"x"}]
[{"id":2,"in_reply_to_id":1,"user":{"login":"bo"},"path":"a.ts","line":3,"body":"Because."}]"#;
        let threads = review_threads(pages);
        assert_eq!(threads.len(), 2);
        assert_eq!(threads[0]["user"], "ana");
        assert_eq!(threads[1]["in_reply_to_id"], 1);
        assert!(threads[0].get("extra").is_none());
        assert!(review_threads(b"").is_empty());
    }

    #[test]
    fn the_agent_may_read_the_prs_files_but_not_write_them() {
        let def: crate::agents::AgentDef =
            serde_json::from_str(r#"{"name":"R","workspace":"pullRequest"}"#).unwrap();
        let mut s = super::super::run::settings(&def, &[], Path::new("/wt"), &[], &[]);
        protect(&mut s, Path::new("/o/pulls"));
        let deny = s["permissions"]["deny"].as_array().unwrap();
        assert!(deny.contains(&json!("Edit(//o/pulls/**)")));
        assert!(deny.contains(&json!("Write(//o/pulls/**)")));
        assert!(
            !deny
                .iter()
                .any(|d| d.as_str().is_some_and(|d| d.starts_with("Read(//o/pulls")))
        );
    }

    #[test]
    fn the_prompt_names_the_prs_files() {
        let mut files = PullFiles {
            pull: "/o/pulls/x.json".into(),
            diff: "/o/pulls/x.diff".into(),
            base: "main".into(),
            sha: "abc".into(),
            title: "T".into(),
            follow_up: None,
            revise: false,
        };
        assert_eq!(
            files.prompt_args(),
            r#" pull="/o/pulls/x.json" diff="/o/pulls/x.diff" base="origin/main" sha="abc""#
        );
        files.follow_up = Some(FollowUp {
            since: "/o/pulls/x.since.diff".into(),
            previous: "/o/reports/x.round1.md".into(),
            reviewed: "old".into(),
        });
        assert!(files.prompt_args().ends_with(
            r#" since="/o/pulls/x.since.diff" previous="/o/reports/x.round1.md" reviewed="old""#
        ));
        files.follow_up = None;
        files.revise = true;
        assert!(files.prompt_args().ends_with(r#" revise="1""#));
    }
}
