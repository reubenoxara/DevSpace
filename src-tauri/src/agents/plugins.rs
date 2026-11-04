//! Plugins: Claude Code plugins (skills, sub-agents and commands) from GitHub,
//! for runner agents to use.
//!
//! - The library is `plugins.json` beside the agents (committed, so a teammate
//!   gets the same versions): each plugin's name, GitHub repository, folder in
//!   it and the commit it's pinned to.
//! - DevSpace downloads a pinned commit into its data folder
//!   (`plugins/<name>/<commit>/`) with git, from a bare clone it keeps in
//!   `plugins/.repos/`. That, adding a plugin and checking for updates are the
//!   only times it goes online for plugins. Nothing in a plugin is ever run by
//!   DevSpace.
//! - For each run, the runner builds a copy holding only the skills, sub-agents
//!   and commands the agent ticked, with a plugin.json of its own. A plugin's
//!   hooks, MCP and LSP servers are never copied, so they never load. Symbolic
//!   links are never followed or copied.

use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

use regex::Regex;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use specta::Type;

use crate::error::AppError;

/// The library file, beside the agents' folders.
pub const PINS_FILE: &str = "plugins.json";

/// Largest diff shown when checking for an update.
const MAX_DIFF: usize = 200_000;

#[derive(Debug, thiserror::Error)]
pub enum PluginError {
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Git(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

impl From<PluginError> for AppError {
    fn from(err: PluginError) -> Self {
        match err {
            PluginError::Invalid(m) | PluginError::Git(m) => AppError::Invalid(m),
            PluginError::NotFound(m) => AppError::NotFound(m),
            PluginError::Io(e) => AppError::Io(e.to_string()),
        }
    }
}

type PluginResult<T> = Result<T, PluginError>;

/// One plugin in the library, pinned to a commit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Pin {
    /// The plugin's name, as its skills are called: `pstack:tdd`.
    pub name: String,
    /// `owner/name` on GitHub.
    pub repo: String,
    /// The plugin's folder in the repository; `.` for the repository itself.
    pub path: String,
    /// The full commit it's pinned to.
    pub commit: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PinsFile {
    plugins: Vec<Pin>,
}

/// How an agent uses a plugin (`agent.json`'s `plugins`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginUse {
    pub name: String,
    /// Only these skills, sub-agents and commands, e.g. `skills/tdd` or
    /// `agents/code-reviewer`; the whole plugin when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub only: Option<Vec<String>>,
}

/// A plugin as the library shows it.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PluginInfo {
    #[serde(flatten)]
    pub pin: Pin,
    /// Whether the pinned commit is in DevSpace's data folder.
    pub downloaded: bool,
    pub version: Option<String>,
    pub description: Option<String>,
    pub contents: Option<PluginContents>,
}

#[derive(Debug, Clone, Default, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PluginContents {
    pub skills: Vec<PluginItem>,
    pub agents: Vec<PluginItem>,
    pub commands: Vec<PluginItem>,
    /// What the plugin has that never loads: hooks, MCP servers…
    pub not_loaded: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PluginItem {
    /// `skills/tdd`, `agents/code-reviewer`, `commands/build`.
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    /// What it seems to need that the guardrails refuse (a guess from its text).
    pub warnings: Vec<String>,
}

/// A plugin found in a repository, before it's added.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PluginCandidate {
    pub name: String,
    pub path: String,
    pub description: Option<String>,
    pub version: Option<String>,
    /// The commit it would be pinned to: the default branch's latest.
    pub commit: String,
    /// Why it can't be added, if it can't.
    pub problem: Option<String>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PluginUpdate {
    pub current: String,
    pub latest: String,
    /// Commits touching the plugin between the two.
    pub commits: u32,
    /// What changed in the plugin's folder, as a unified diff.
    pub diff: String,
    pub truncated: bool,
}

fn re(cell: &'static OnceLock<Regex>, pattern: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).expect("valid regex"))
}

fn is_name(s: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    re(&RE, r"^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$").is_match(s)
}

fn is_repo(s: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    re(&RE, r"^[A-Za-z0-9-]{1,39}/[A-Za-z0-9._-]{1,100}$").is_match(s) && !s.contains("..")
}

fn is_commit(s: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    re(&RE, r"^[0-9a-f]{40}$").is_match(s)
}

/// A relative folder inside the repository, without `..`.
fn is_inner_path(s: &str) -> bool {
    s == "."
        || (!s.is_empty()
            && Path::new(s)
                .components()
                .all(|c| matches!(c, Component::Normal(_))))
}

/// `owner/name` from what the user typed: `owner/name`, or a GitHub link.
pub fn repo_from_input(input: &str) -> PluginResult<String> {
    let s = input.trim().trim_end_matches('/');
    let s = s
        .strip_prefix("https://")
        .or_else(|| s.strip_prefix("http://"))
        .unwrap_or(s);
    let s = s.strip_prefix("www.").unwrap_or(s);
    let s = s.strip_prefix("github.com/").unwrap_or(s);
    let mut parts = s.split('/');
    let repo = match (parts.next(), parts.next()) {
        (Some(owner), Some(name)) => format!("{owner}/{}", name.trim_end_matches(".git")),
        _ => String::new(),
    };
    if is_repo(&repo) {
        Ok(repo)
    } else {
        Err(PluginError::Invalid(format!(
            "`{}` isn't a GitHub repository like owner/name.",
            input.trim()
        )))
    }
}

/// The library: `plugins.json` in `root`. No file is an empty library.
pub fn read_pins(root: &Path) -> PluginResult<Vec<Pin>> {
    let file = root.join(PINS_FILE);
    let text = match fs::read_to_string(&file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    let pins: PinsFile = serde_json::from_str(&text)
        .map_err(|e| PluginError::Invalid(format!("{PINS_FILE} can't be read: {e}")))?;
    let mut names = BTreeSet::new();
    for p in &pins.plugins {
        if !is_name(&p.name)
            || !is_repo(&p.repo)
            || !is_inner_path(&p.path)
            || !is_commit(&p.commit)
        {
            return Err(PluginError::Invalid(format!(
                "{PINS_FILE}: the entry for `{}` isn't valid.",
                p.name
            )));
        }
        if !names.insert(p.name.clone()) {
            return Err(PluginError::Invalid(format!(
                "{PINS_FILE} lists `{}` twice.",
                p.name
            )));
        }
    }
    Ok(pins.plugins)
}

fn write_pins(root: &Path, pins: &[Pin]) -> PluginResult<()> {
    let text = serde_json::to_string_pretty(&PinsFile {
        plugins: pins.to_vec(),
    })
    .map_err(|e| PluginError::Invalid(e.to_string()))?;
    crate::envfile::write_atomic(&root.join(PINS_FILE), &format!("{text}\n"), 0o644)?;
    Ok(())
}

/// Where a pinned commit is kept.
pub fn store_dir(store: &Path, pin: &Pin) -> PathBuf {
    store.join(&pin.name).join(&pin.commit)
}

/// git, for the plugin store. Only `clone --bare`, `fetch`, and reads.
pub struct Git {
    pub git: PathBuf,
    /// `plugins/` in DevSpace's data folder.
    pub store: PathBuf,
    pub env: Vec<(String, String)>,
}

impl Git {
    fn cache(&self, repo: &str) -> PathBuf {
        self.store
            .join(".repos")
            .join(format!("{}.git", repo.replace('/', "__")))
    }

    fn command(&self) -> Command {
        let mut cmd = Command::new(&self.git);
        cmd.envs(self.env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
            // Never wait on a prompt for a login.
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(Stdio::null());
        cmd
    }

    fn run(&self, args: &[&str]) -> PluginResult<Vec<u8>> {
        let o = self
            .command()
            .args(args)
            .output()
            .map_err(|e| PluginError::Git(format!("Couldn't run git: {e}")))?;
        if o.status.success() {
            Ok(o.stdout)
        } else {
            Err(PluginError::Git(
                String::from_utf8_lossy(&o.stderr).trim().to_string(),
            ))
        }
    }

    fn in_cache(&self, cache: &Path, args: &[&str]) -> PluginResult<Vec<u8>> {
        let dir = cache.to_string_lossy();
        let mut all = vec!["--git-dir", &dir];
        all.extend_from_slice(args);
        self.run(&all)
    }

    /// Brings the bare clone of `repo` up to date, cloning it the first time.
    pub fn fetch(&self, repo: &str) -> PluginResult<PathBuf> {
        let cache = self.cache(repo);
        if cache.join("HEAD").is_file() {
            self.in_cache(
                &cache,
                &[
                    "fetch",
                    "--quiet",
                    "--prune",
                    "origin",
                    "+refs/heads/*:refs/heads/*",
                ],
            )
            .map_err(|e| PluginError::Git(format!("Couldn't fetch {repo}: {e}")))?;
        } else {
            fs::create_dir_all(cache.parent().unwrap_or(&self.store))?;
            let url = format!("https://github.com/{repo}.git");
            self.run(&["clone", "--bare", "--quiet", &url, &cache.to_string_lossy()])
                .map_err(|e| PluginError::Git(format!("Couldn't download {repo}: {e}")))?;
        }
        Ok(cache)
    }

    fn head(&self, cache: &Path) -> PluginResult<String> {
        let out = self.in_cache(cache, &["rev-parse", "HEAD"])?;
        Ok(String::from_utf8_lossy(&out).trim().to_string())
    }

    fn show(&self, cache: &Path, commit: &str, path: &str) -> Option<String> {
        self.in_cache(cache, &["show", &format!("{commit}:{path}")])
            .ok()
            .map(|b| String::from_utf8_lossy(&b).into_owned())
    }

    fn has_commit(&self, cache: &Path, commit: &str) -> bool {
        self.in_cache(cache, &["cat-file", "-e", &format!("{commit}^{{commit}}")])
            .is_ok()
    }

    /// Puts the plugin's folder at `commit` into the store, unless it's there.
    fn extract(&self, cache: &Path, pin: &Pin) -> PluginResult<()> {
        let dest = store_dir(&self.store, pin);
        if dest.is_dir() {
            return Ok(());
        }
        let parent = dest.parent().unwrap_or(&self.store);
        fs::create_dir_all(parent)?;
        let tmp = parent.join(format!(".{}.part", pin.commit));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp)?;
        let mut archive = vec!["archive", "--format=tar", pin.commit.as_str()];
        if pin.path != "." {
            archive.extend(["--", pin.path.as_str()]);
        }
        let tar = self.in_cache(cache, &archive)?;
        let mut child = Command::new("tar")
            .args(["-x", "-f", "-", "-C"])
            .arg(&tmp)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(&tar)?;
        }
        let o = child.wait_with_output()?;
        if !o.status.success() {
            let _ = fs::remove_dir_all(&tmp);
            return Err(PluginError::Git(format!(
                "Couldn't unpack {}: {}",
                pin.name,
                String::from_utf8_lossy(&o.stderr).trim()
            )));
        }
        let root = if pin.path == "." {
            tmp.clone()
        } else {
            tmp.join(&pin.path)
        };
        let moved = fs::rename(&root, &dest);
        let _ = fs::remove_dir_all(&tmp);
        moved?;
        Ok(())
    }

    /// The plugins `repo` offers at its default branch's latest commit.
    pub fn candidates(&self, repo: &str) -> PluginResult<Vec<PluginCandidate>> {
        let cache = self.fetch(repo)?;
        let commit = self.head(&cache)?;
        let manifest = |path: &str| -> Value {
            let file = if path == "." {
                ".claude-plugin/plugin.json".to_string()
            } else {
                format!("{path}/.claude-plugin/plugin.json")
            };
            self.show(&cache, &commit, &file)
                .and_then(|t| serde_json::from_str(&t).ok())
                .unwrap_or(Value::Null)
        };
        let text = |v: &Value| v.as_str().map(String::from);
        let mut found = Vec::new();
        if let Some(market) = self
            .show(&cache, &commit, ".claude-plugin/marketplace.json")
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        {
            for p in market["plugins"].as_array().into_iter().flatten() {
                let Some(name) = text(&p["name"]) else {
                    continue;
                };
                let (path, problem) = match &p["source"] {
                    Value::String(s) => {
                        let s = s.trim_start_matches("./").trim_end_matches('/');
                        let s = if s.is_empty() { "." } else { s };
                        if is_inner_path(s) {
                            (s.to_string(), None)
                        } else {
                            (
                                s.to_string(),
                                Some("Its folder isn't inside the repository.".to_string()),
                            )
                        }
                    }
                    Value::Object(o)
                        if o.get("source").and_then(Value::as_str) == Some("github") =>
                    {
                        match o.get("repo").and_then(Value::as_str) {
                            Some(r) if r.eq_ignore_ascii_case(repo) => (".".to_string(), None),
                            Some(r) => (
                                ".".to_string(),
                                Some(format!("It lives in {r}: add that repository instead.")),
                            ),
                            None => (".".to_string(), Some("Its source isn't named.".to_string())),
                        }
                    }
                    _ => (
                        ".".to_string(),
                        Some("Only plugins on GitHub can be added.".to_string()),
                    ),
                };
                let m = if problem.is_none() {
                    manifest(&path)
                } else {
                    Value::Null
                };
                let problem = problem.or_else(|| {
                    (!is_name(&name)).then(|| format!("`{name}` isn't a name DevSpace can use."))
                });
                found.push(PluginCandidate {
                    description: text(&p["description"]).or_else(|| text(&m["description"])),
                    version: text(&p["version"]).or_else(|| text(&m["version"])),
                    name,
                    path,
                    commit: commit.clone(),
                    problem,
                });
            }
        } else {
            let m = manifest(".");
            let Some(name) = text(&m["name"]) else {
                return Err(PluginError::NotFound(format!(
                    "{repo} has no Claude Code plugin (no .claude-plugin/plugin.json or marketplace.json)."
                )));
            };
            found.push(PluginCandidate {
                problem: (!is_name(&name))
                    .then(|| format!("`{name}` isn't a name DevSpace can use.")),
                name,
                path: ".".into(),
                description: text(&m["description"]),
                version: text(&m["version"]),
                commit,
            });
        }
        if found.is_empty() {
            return Err(PluginError::NotFound(format!("{repo} lists no plugins.")));
        }
        Ok(found)
    }
}

/// The library with what each downloaded plugin holds.
pub fn library(root: &Path, store: &Path) -> PluginResult<Vec<PluginInfo>> {
    Ok(read_pins(root)?
        .into_iter()
        .map(|pin| {
            let dir = store_dir(store, &pin);
            let downloaded = dir.is_dir();
            let manifest = downloaded.then(|| plugin_manifest(&dir));
            let field = |k: &str| {
                manifest
                    .as_ref()
                    .and_then(|m| m[k].as_str().map(String::from))
            };
            PluginInfo {
                version: field("version"),
                description: field("description"),
                contents: downloaded.then(|| contents(&dir)),
                downloaded,
                pin,
            }
        })
        .collect())
}

/// Adds `name` from `repo` at its latest commit, and downloads it.
pub fn add(root: &Path, git: &Git, repo: &str, name: &str) -> PluginResult<Pin> {
    let mut pins = read_pins(root)?;
    if pins.iter().any(|p| p.name == name) {
        return Err(PluginError::Invalid(format!(
            "`{name}` is already in the library."
        )));
    }
    let candidate = git
        .candidates(repo)?
        .into_iter()
        .find(|c| c.name == name)
        .ok_or_else(|| PluginError::NotFound(format!("{repo} has no plugin called `{name}`.")))?;
    if let Some(problem) = candidate.problem {
        return Err(PluginError::Invalid(problem));
    }
    let pin = Pin {
        name: candidate.name,
        repo: repo.into(),
        path: candidate.path,
        commit: candidate.commit,
    };
    git.extract(&git.cache(repo), &pin)?;
    pins.push(pin.clone());
    write_pins(root, &pins)?;
    Ok(pin)
}

fn find_pin(root: &Path, name: &str) -> PluginResult<(Vec<Pin>, usize)> {
    let pins = read_pins(root)?;
    let i = pins
        .iter()
        .position(|p| p.name == name)
        .ok_or_else(|| PluginError::NotFound(format!("No plugin called `{name}`.")))?;
    Ok((pins, i))
}

/// Downloads a pinned commit that isn't in the store (a teammate's pin).
pub fn download(root: &Path, git: &Git, name: &str) -> PluginResult<()> {
    let (pins, i) = find_pin(root, name)?;
    let pin = &pins[i];
    let cache = git.fetch(&pin.repo)?;
    if !git.has_commit(&cache, &pin.commit) {
        return Err(PluginError::NotFound(format!(
            "{} has no commit {} any more.",
            pin.repo,
            &pin.commit[..7]
        )));
    }
    git.extract(&cache, pin)
}

/// What changed in the plugin's folder since its pin.
pub fn check_update(root: &Path, git: &Git, name: &str) -> PluginResult<PluginUpdate> {
    let (pins, i) = find_pin(root, name)?;
    let pin = &pins[i];
    let cache = git.fetch(&pin.repo)?;
    let latest = git.head(&cache)?;
    let range = format!("{}..{latest}", pin.commit);
    let path = pin.path.as_str();
    let count = git.in_cache(&cache, &["rev-list", "--count", &range, "--", path])?;
    let diff = git.in_cache(&cache, &["diff", &pin.commit, &latest, "--", path])?;
    let mut diff = String::from_utf8_lossy(&diff).into_owned();
    let truncated = diff.len() > MAX_DIFF;
    if truncated {
        let mut end = MAX_DIFF;
        while !diff.is_char_boundary(end) {
            end -= 1;
        }
        diff.truncate(end);
    }
    Ok(PluginUpdate {
        current: pin.commit.clone(),
        commits: String::from_utf8_lossy(&count).trim().parse().unwrap_or(0),
        latest,
        diff,
        truncated,
    })
}

/// Moves the pin to `commit` (one `check_update` offered) and downloads it.
pub fn update(root: &Path, git: &Git, name: &str, commit: &str) -> PluginResult<Pin> {
    if !is_commit(commit) {
        return Err(PluginError::Invalid(format!("`{commit}` isn't a commit.")));
    }
    let (mut pins, i) = find_pin(root, name)?;
    let cache = git.fetch(&pins[i].repo)?;
    if !git.has_commit(&cache, commit) {
        return Err(PluginError::NotFound(format!(
            "{} has no commit {commit}.",
            pins[i].repo
        )));
    }
    pins[i].commit = commit.into();
    git.extract(&cache, &pins[i])?;
    write_pins(root, &pins)?;
    Ok(pins[i].clone())
}

/// Takes a plugin out of the library (its downloaded copies stay, unused).
pub fn remove(root: &Path, name: &str) -> PluginResult<()> {
    let (mut pins, i) = find_pin(root, name)?;
    pins.remove(i);
    write_pins(root, &pins)
}

fn plugin_manifest(dir: &Path) -> Value {
    fs::read_to_string(dir.join(".claude-plugin/plugin.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null)
}

fn is_real_dir(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.is_dir())
}

fn is_real_file(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.is_file())
}

/// The folders a manifest field names (a path or a list), inside `dir` only.
fn manifest_paths(dir: &Path, field: &Value) -> Vec<PathBuf> {
    let list: Vec<&str> = match field {
        Value::String(s) => vec![s.as_str()],
        Value::Array(a) => a.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    list.into_iter()
        .map(|s| s.trim_start_matches("./").trim_end_matches('/'))
        .filter(|s| is_inner_path(s))
        .map(|s| dir.join(s))
        .collect()
}

/// Skills: folders holding a SKILL.md, in `skills/` and the manifest's `skills`
/// (folders of skills, or skill folders themselves).
fn skill_dirs(dir: &Path, manifest: &Value) -> Vec<(String, PathBuf)> {
    let mut places = vec![dir.join("skills")];
    places.extend(manifest_paths(dir, &manifest["skills"]));
    let mut found: Vec<(String, PathBuf)> = Vec::new();
    let mut push = |p: PathBuf| {
        let Some(name) = p.file_name().and_then(|n| n.to_str()).map(String::from) else {
            return;
        };
        if is_name(&name) && !found.iter().any(|(n, _)| *n == name) {
            found.push((name, p));
        }
    };
    for place in places {
        if !is_real_dir(&place) {
            continue;
        }
        if is_real_file(&place.join("SKILL.md")) {
            push(place);
            continue;
        }
        let mut subs: Vec<PathBuf> = fs::read_dir(&place)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| is_real_dir(p) && is_real_file(&p.join("SKILL.md")))
            .collect();
        subs.sort();
        subs.into_iter().for_each(&mut push);
    }
    found
}

/// `.md` files in `default` and the manifest's `field` (files or folders).
fn md_files(dir: &Path, default: &str, manifest: &Value, field: &str) -> Vec<(String, PathBuf)> {
    let mut places = vec![dir.join(default)];
    places.extend(manifest_paths(dir, &manifest[field]));
    let mut found: Vec<(String, PathBuf)> = Vec::new();
    for place in places {
        let files: Vec<PathBuf> = if is_real_file(&place) {
            vec![place]
        } else if is_real_dir(&place) {
            let mut f: Vec<PathBuf> = fs::read_dir(&place)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| is_real_file(p) && p.extension().is_some_and(|x| x == "md"))
                .collect();
            f.sort();
            f
        } else {
            Vec::new()
        };
        for f in files {
            let Some(name) = f.file_stem().and_then(|n| n.to_str()).map(String::from) else {
                continue;
            };
            if is_name(&name) && !found.iter().any(|(n, _)| *n == name) {
                found.push((name, f));
            }
        }
    }
    found
}

/// `description:` from a Markdown file's front matter.
fn front_matter_description(text: &str) -> Option<String> {
    let rest = text.strip_prefix("---")?;
    let end = rest.find("\n---")?;
    rest[..end].lines().find_map(|l| {
        l.strip_prefix("description:")
            .map(|d| d.trim().trim_matches('"').trim_matches('\'').to_string())
            .filter(|d| !d.is_empty())
    })
}

/// What an item's text suggests it needs that a run refuses.
pub fn warnings(text: &str) -> Vec<String> {
    let has = |words: &[&str]| words.iter().any(|w| text.contains(w));
    let mut w = Vec::new();
    if has(&["gh pr ", "gh api", "gh issue", "gh run ", "`gh "]) {
        w.push("Uses the GitHub CLI, which has no login in a run".to_string());
    }
    if has(&["git push", "--force-with-lease"]) {
        w.push("Pushes, which never happens in a run".to_string());
    }
    if has(&["ScheduleWakeup", "CronCreate", "/loop", "Monitor tool"]) {
        w.push("Waits on timers or wake-ups, which are refused".to_string());
    }
    if has(&["WebFetch", "WebSearch"]) {
        w.push("Uses the web, which is refused".to_string());
    }
    if has(&["mcp__"]) {
        w.push("Uses MCP tools, which aren't loaded".to_string());
    }
    if has(&["AskUserQuestion"]) {
        w.push("Asks the user questions, which a headless run can't answer".to_string());
    }
    w
}

fn item(kind: &str, name: &str, file: &Path) -> PluginItem {
    let text = fs::read_to_string(file).unwrap_or_default();
    PluginItem {
        id: format!("{kind}/{name}"),
        name: name.into(),
        description: front_matter_description(&text),
        warnings: warnings(&text),
    }
}

/// What a downloaded plugin holds, and what of it never loads.
pub fn contents(dir: &Path) -> PluginContents {
    let manifest = plugin_manifest(dir);
    let mut not_loaded = Vec::new();
    if dir.join("hooks/hooks.json").exists() || !manifest["hooks"].is_null() {
        not_loaded.push("Hooks".to_string());
    }
    if dir.join(".mcp.json").exists() || !manifest["mcpServers"].is_null() {
        not_loaded.push("MCP servers".to_string());
    }
    if dir.join(".lsp.json").exists() || !manifest["lspServers"].is_null() {
        not_loaded.push("LSP servers".to_string());
    }
    if !manifest["outputStyles"].is_null() || dir.join("output-styles").exists() {
        not_loaded.push("Output styles".to_string());
    }
    PluginContents {
        skills: skill_dirs(dir, &manifest)
            .iter()
            .map(|(n, d)| item("skills", n, &d.join("SKILL.md")))
            .collect(),
        agents: md_files(dir, "agents", &manifest, "agents")
            .iter()
            .map(|(n, f)| item("agents", n, f))
            .collect(),
        commands: md_files(dir, "commands", &manifest, "commands")
            .iter()
            .map(|(n, f)| item("commands", n, f))
            .collect(),
        not_loaded,
    }
}

/// Copies regular files only, never following or copying symbolic links.
fn copy_tree(from: &Path, to: &Path, depth: usize) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    if depth > 8 {
        return Ok(());
    }
    for e in fs::read_dir(from)?.flatten() {
        let Ok(kind) = e.file_type() else { continue };
        let dest = to.join(e.file_name());
        if kind.is_dir() {
            copy_tree(&e.path(), &dest, depth + 1)?;
        } else if kind.is_file() {
            fs::copy(e.path(), dest)?;
        }
    }
    Ok(())
}

/// Builds the copy a run loads: the ticked skills, sub-agents and commands of
/// a pinned plugin, with a plugin.json naming nothing else.
pub fn build_for_run(
    store: &Path,
    pins: &[Pin],
    usage: &PluginUse,
    dest: &Path,
) -> Result<usize, String> {
    let pin = pins
        .iter()
        .find(|p| p.name == usage.name)
        .ok_or_else(|| format!("Plugin `{}` isn't in the library.", usage.name))?;
    let src = store_dir(store, pin);
    if !src.is_dir() {
        return Err(format!(
            "Plugin `{}` isn't downloaded yet: download it on the Agents page.",
            pin.name
        ));
    }
    let manifest = plugin_manifest(&src);
    let skills = skill_dirs(&src, &manifest);
    let agents = md_files(&src, "agents", &manifest, "agents");
    let commands = md_files(&src, "commands", &manifest, "commands");
    if let Some(only) = &usage.only {
        for id in only {
            let known = match id.split_once('/') {
                Some(("skills", n)) => skills.iter().any(|(s, _)| s == n),
                Some(("agents", n)) => agents.iter().any(|(s, _)| s == n),
                Some(("commands", n)) => commands.iter().any(|(s, _)| s == n),
                _ => false,
            };
            if !known {
                return Err(format!("Plugin `{}` has no `{id}`.", pin.name));
            }
        }
    }
    let wanted = |id: String| usage.only.as_ref().is_none_or(|o| o.contains(&id));
    let io = |e: std::io::Error| e.to_string();
    let _ = fs::remove_dir_all(dest);
    fs::create_dir_all(dest.join(".claude-plugin")).map_err(io)?;
    fs::write(
        dest.join(".claude-plugin/plugin.json"),
        json!({
            "name": pin.name,
            "version": manifest["version"].as_str().unwrap_or("0.0.0"),
            "description": manifest["description"].as_str().unwrap_or(""),
        })
        .to_string(),
    )
    .map_err(io)?;
    let mut n = 0;
    for (name, dir) in &skills {
        if wanted(format!("skills/{name}")) {
            copy_tree(dir, &dest.join("skills").join(name), 0).map_err(io)?;
            n += 1;
        }
    }
    for (kind, files) in [("agents", &agents), ("commands", &commands)] {
        for (name, file) in files {
            if wanted(format!("{kind}/{name}")) {
                fs::create_dir_all(dest.join(kind)).map_err(io)?;
                fs::copy(file, dest.join(kind).join(format!("{name}.md"))).map_err(io)?;
                n += 1;
            }
        }
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn git(dir: &Path, args: &[&str]) -> String {
        let o = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    }

    /// A plugin with skills (default and listed), agents, commands, hooks and
    /// an MCP server, and a symbolic link that must never be copied.
    fn plugin(dir: &Path) {
        write(
            &dir.join(".claude-plugin/plugin.json"),
            r#"{"name":"kit","version":"1.2.0","description":"A kit","skills":["./extra/grill"],"commands":["./more"],"hooks":"./hooks/hooks.json","mcpServers":{"x":{"command":"x"}}}"#,
        );
        write(
            &dir.join("skills/tdd/SKILL.md"),
            "---\nname: tdd\ndescription: Test first.\n---\nWrite a test.\n",
        );
        write(&dir.join("skills/tdd/refs/notes.md"), "notes");
        write(
            &dir.join("skills/babysit/SKILL.md"),
            "---\ndescription: Watch CI.\n---\nRun `gh pr checks` then ScheduleWakeup.\n",
        );
        write(&dir.join("extra/grill/SKILL.md"), "Grill me.");
        write(
            &dir.join("agents/reviewer.md"),
            "---\nname: reviewer\n---\n",
        );
        write(&dir.join("more/ship.md"), "Ship it.");
        write(&dir.join("hooks/hooks.json"), "{}");
        write(&dir.join("hooks/start.sh"), "echo hi");
        symlink("/etc/hosts", dir.join("skills/tdd/hosts")).unwrap();
    }

    #[test]
    fn lists_what_a_plugin_holds_and_what_never_loads() {
        let tmp = tempfile::tempdir().unwrap();
        plugin(tmp.path());
        let c = contents(tmp.path());
        let ids = |items: &[PluginItem]| items.iter().map(|i| i.id.clone()).collect::<Vec<_>>();
        assert_eq!(
            ids(&c.skills),
            ["skills/babysit", "skills/tdd", "skills/grill"]
        );
        assert_eq!(ids(&c.agents), ["agents/reviewer"]);
        assert_eq!(ids(&c.commands), ["commands/ship"]);
        assert_eq!(c.not_loaded, ["Hooks", "MCP servers"]);
        assert_eq!(c.skills[1].description.as_deref(), Some("Test first."));
        assert_eq!(c.skills[0].warnings.len(), 2);
        assert!(c.skills[1].warnings.is_empty());
    }

    #[test]
    fn a_run_gets_only_the_ticked_parts_and_never_hooks() {
        let tmp = tempfile::tempdir().unwrap();
        let store = tmp.path().join("store");
        let pin = Pin {
            name: "kit".into(),
            repo: "acme/kit".into(),
            path: ".".into(),
            commit: "a".repeat(40),
        };
        plugin(&store_dir(&store, &pin));
        let dest = tmp.path().join("run/kit");

        let all = PluginUse {
            name: "kit".into(),
            only: None,
        };
        assert_eq!(
            build_for_run(&store, std::slice::from_ref(&pin), &all, &dest).unwrap(),
            5
        );
        let manifest: Value = serde_json::from_str(
            &fs::read_to_string(dest.join(".claude-plugin/plugin.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(
            manifest,
            json!({"name":"kit","version":"1.2.0","description":"A kit"})
        );
        assert!(dest.join("skills/tdd/refs/notes.md").is_file());
        assert!(dest.join("skills/grill/SKILL.md").is_file());
        assert!(dest.join("commands/ship.md").is_file());
        assert!(!dest.join("hooks").exists());
        assert!(fs::symlink_metadata(dest.join("skills/tdd/hosts")).is_err());

        let some = PluginUse {
            name: "kit".into(),
            only: Some(vec!["skills/tdd".into(), "agents/reviewer".into()]),
        };
        assert_eq!(
            build_for_run(&store, std::slice::from_ref(&pin), &some, &dest).unwrap(),
            2
        );
        assert!(!dest.join("skills/babysit").exists());
        assert!(!dest.join("commands").exists());

        let unknown = PluginUse {
            name: "kit".into(),
            only: Some(vec!["skills/nope".into()]),
        };
        assert!(build_for_run(&store, std::slice::from_ref(&pin), &unknown, &dest).is_err());
        let missing = PluginUse {
            name: "other".into(),
            only: None,
        };
        assert!(build_for_run(&store, &[pin], &missing, &dest).is_err());
    }

    #[test]
    fn reads_and_checks_the_library_file() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(read_pins(tmp.path()).unwrap().is_empty());
        let c = "b".repeat(40);
        write(
            &tmp.path().join(PINS_FILE),
            &format!(
                r#"{{"plugins":[{{"name":"kit","repo":"acme/kit","path":"plugins/kit","commit":"{c}"}}]}}"#
            ),
        );
        assert_eq!(read_pins(tmp.path()).unwrap()[0].path, "plugins/kit");
        for bad in [
            r#"{"name":"kit","repo":"acme/kit","path":"../x","commit":"CC"}"#,
            r#"{"name":"../kit","repo":"acme/kit","path":".","commit":"CC"}"#,
            r#"{"name":"kit","repo":"acme","path":".","commit":"CC"}"#,
            r#"{"name":"kit","repo":"acme/kit","path":".","commit":"main"}"#,
        ] {
            write(
                &tmp.path().join(PINS_FILE),
                &format!(r#"{{"plugins":[{}]}}"#, bad.replace("CC", &c)),
            );
            assert!(read_pins(tmp.path()).is_err(), "{bad}");
        }
    }

    #[test]
    fn understands_repositories_as_typed() {
        for input in [
            "mattpocock/skills",
            "https://github.com/mattpocock/skills",
            "github.com/mattpocock/skills.git",
            "https://github.com/mattpocock/skills/tree/main/skills",
        ] {
            assert_eq!(
                repo_from_input(input).unwrap(),
                "mattpocock/skills",
                "{input}"
            );
        }
        assert!(repo_from_input("https://gitlab.com/x").is_err());
        assert!(repo_from_input("mattpocock").is_err());
        assert!(repo_from_input("a/..").is_err());
    }

    /// The whole library against a local repository standing in for GitHub:
    /// a marketplace with one plugin in a folder, added, updated and removed.
    #[test]
    fn adds_updates_and_removes_plugins() {
        let tmp = tempfile::tempdir().unwrap();
        let origin = tmp.path().join("origin");
        fs::create_dir_all(&origin).unwrap();
        git(&origin, &["init", "-q", "-b", "main"]);
        git(&origin, &["config", "user.email", "t@example.com"]);
        git(&origin, &["config", "user.name", "T"]);
        write(
            &origin.join(".claude-plugin/marketplace.json"),
            r#"{"name":"m","plugins":[{"name":"kit","source":"./plugins/kit","description":"A kit"},{"name":"far","source":{"source":"github","repo":"other/far"}}]}"#,
        );
        plugin(&origin.join("plugins/kit"));
        fs::remove_file(origin.join("plugins/kit/skills/tdd/hosts")).unwrap();
        git(&origin, &["add", "."]);
        git(&origin, &["commit", "-qm", "one"]);

        let store = tmp.path().join("store");
        let g = Git {
            git: "git".into(),
            store: store.clone(),
            env: Vec::new(),
        };
        // Stand in for GitHub: the bare clone comes from the local repository.
        let cache = g.cache("acme/kit");
        fs::create_dir_all(cache.parent().unwrap()).unwrap();
        git(
            tmp.path(),
            &[
                "clone",
                "--bare",
                "-q",
                &origin.to_string_lossy(),
                &cache.to_string_lossy(),
            ],
        );
        git(
            &cache,
            &["config", "remote.origin.url", &origin.to_string_lossy()],
        );

        let found = g.candidates("acme/kit").unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].path, "plugins/kit");
        assert!(found[0].problem.is_none());
        assert!(found[1].problem.as_deref().unwrap().contains("other/far"));
        assert!(add(&tmp.path().join("agents"), &g, "acme/kit", "far").is_err());

        let root = tmp.path().join("agents");
        fs::create_dir_all(&root).unwrap();
        let pin = add(&root, &g, "acme/kit", "kit").unwrap();
        assert!(
            store_dir(&store, &pin)
                .join("skills/tdd/SKILL.md")
                .is_file()
        );
        assert!(add(&root, &g, "acme/kit", "kit").is_err());
        let lib = library(&root, &store).unwrap();
        assert!(lib[0].downloaded);
        assert_eq!(lib[0].version.as_deref(), Some("1.2.0"));

        write(
            &origin.join("plugins/kit/skills/tdd/SKILL.md"),
            "Changed.\n",
        );
        git(&origin, &["commit", "-qam", "two"]);
        let up = check_update(&root, &g, "kit").unwrap();
        assert_eq!(up.commits, 1);
        assert!(up.diff.contains("+Changed."));
        assert_ne!(up.latest, pin.commit);
        let moved = update(&root, &g, "kit", &up.latest).unwrap();
        assert_eq!(read_pins(&root).unwrap()[0].commit, up.latest);
        assert_eq!(
            fs::read_to_string(store_dir(&store, &moved).join("skills/tdd/SKILL.md")).unwrap(),
            "Changed.\n"
        );

        // A teammate's pin: not downloaded until asked.
        fs::remove_dir_all(store_dir(&store, &moved)).unwrap();
        assert!(!library(&root, &store).unwrap()[0].downloaded);
        download(&root, &g, "kit").unwrap();
        assert!(library(&root, &store).unwrap()[0].downloaded);

        remove(&root, "kit").unwrap();
        assert!(read_pins(&root).unwrap().is_empty());
    }

    /// The three plugins the plan names, from GitHub into a temporary store:
    /// what each offers and holds, as counts. Goes online, so ignored:
    /// `cargo test --manifest-path src-tauri/Cargo.toml real_plugins -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real_plugins() {
        let tmp = tempfile::tempdir().unwrap();
        let g = Git {
            git: "git".into(),
            store: tmp.path().join("store"),
            env: Vec::new(),
        };
        let root = tmp.path().join("agents");
        fs::create_dir_all(&root).unwrap();
        for repo in [
            "mattpocock/skills",
            "michael-denyer/pstack-claude",
            "addyosmani/agent-skills",
        ] {
            let found = g.candidates(repo).unwrap();
            let usable: Vec<_> = found.iter().filter(|c| c.problem.is_none()).collect();
            println!("{repo}: {} plugin(s), {} usable", found.len(), usable.len());
            let pin = add(&root, &g, repo, &usable[0].name).unwrap();
            let c = contents(&store_dir(&g.store, &pin));
            let warned = c.skills.iter().filter(|i| !i.warnings.is_empty()).count();
            println!(
                "  {}: {} skills ({warned} with warnings), {} sub-agents, {} commands, never loaded: {:?}",
                pin.name,
                c.skills.len(),
                c.agents.len(),
                c.commands.len(),
                c.not_loaded
            );
            let dest = tmp.path().join("run").join(&pin.name);
            let all = PluginUse {
                name: pin.name.clone(),
                only: None,
            };
            let n = build_for_run(&g.store, &read_pins(&root).unwrap(), &all, &dest).unwrap();
            assert_eq!(n, c.skills.len() + c.agents.len() + c.commands.len());
            assert!(!dest.join("hooks").exists() && !dest.join(".mcp.json").exists());
        }
    }
}
