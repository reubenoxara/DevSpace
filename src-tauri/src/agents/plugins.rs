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
//! - Scripts in a skill's folder (`validate-findings.cjs`) are listed; the ones
//!   an agent ticks (`plugins[].tools`) are allowed in its runs by the run
//!   copy's exact path and their interpreter (`Bash(node <path>:*)`), and run
//!   inside the agent's sandbox. DevSpace itself never runs them.
//! - The Plugins page reads one skill's, sub-agent's or command's files for
//!   its page ([`item_files`]): real files only, never through a symbolic link
//!   or into a hidden folder, 256 KB a file. It also lists what a plugin's
//!   hooks and servers would run, before the user lets them into the copy
//!   built for their own Claude Code ([`build_for_claude_code`],
//!   `claude_code.rs`).

use std::collections::BTreeSet;
use std::fs;
use std::io::{Read, Write};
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
    /// Scripts in its skills' folders the agent may run, by their path in the
    /// plugin as a run gets it, e.g. `skills/security-audit/validate-findings.cjs`.
    /// Each is allowed by that run's exact path with its interpreter.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<String>,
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
    /// Scripts in its skills' folders, which agents can tick to run.
    pub scripts: Vec<PluginScript>,
    /// What the plugin has that never loads: hooks, MCP servers…
    pub not_loaded: Vec<String>,
    /// What its hooks and servers run, listed before they're let into the
    /// user's own Claude Code.
    pub extras: PluginExtras,
}

/// What a plugin runs besides its skills, sub-agents and commands: its hooks'
/// commands and its MCP and LSP servers, each as one line (`SessionStart:
/// bash ${CLAUDE_PLUGIN_ROOT}/start.sh`, `figma: https://mcp.figma.com/mcp`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PluginExtras {
    pub hooks: Vec<String>,
    pub mcp_servers: Vec<String>,
    pub lsp_servers: Vec<String>,
}

/// A script in a skill's folder, e.g. the security-audit skill's
/// `validate-findings.cjs`. Never run by DevSpace: an agent that ticks it runs
/// it inside its own sandbox.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PluginScript {
    /// Its path in the plugin as a run gets it, which `agent.json` names:
    /// `skills/security-audit/validate-findings.cjs`.
    pub id: String,
    /// The skill whose folder holds it.
    pub skill: String,
    /// Its path in the skill's folder: `validate-findings.cjs`, `scripts/check.py`.
    pub file: String,
    /// Its path in the plugin's own folder, to match it in an update's diff.
    pub source: String,
    /// What runs it, from its `#!` line or its extension: `node`, `python3`, `bash`…
    pub interpreter: String,
    /// A test (`*.test.*`, `*.spec.*`, in a `tests` folder): listed, but not
    /// offered by default.
    pub test: bool,
    /// The lines of its skill's text that name it, so it's clear what it's for.
    pub mentions: Vec<String>,
    /// The agents that tick it (filled in by the library command).
    pub ticked_by: Vec<String>,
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
    /// Sub-agents its text says it starts (a guess, like the warnings), so
    /// they can be named before a run; for a skill, from its folder's
    /// Markdown files too.
    pub roles: Vec<SpottedRole>,
}

/// A sub-agent role a skill's text names, e.g. "Launch several `research`
/// agents", or `subagent_type: reviewer`.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SpottedRole {
    pub name: String,
    /// What the text says it's for, when it defines it ("`research` agent is
    /// a delegated agent for…").
    pub description: Option<String>,
    pub kind: RoleKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum RoleKind {
    /// Not a sub-agent anything defines yet: one for the agent to name.
    Unnamed,
    /// One of Claude Code's own (general-purpose, Explore…).
    BuiltIn,
    /// One of this plugin's sub-agents.
    Plugin,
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
    /// Scripts (by id) whose file the update changes.
    pub changed_scripts: Vec<String>,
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
            .map_err(|e| download_error(repo, "fetch", e))?;
        } else {
            fs::create_dir_all(cache.parent().unwrap_or(&self.store))?;
            let url = format!("https://github.com/{repo}.git");
            self.run(&["clone", "--bare", "--quiet", &url, &cache.to_string_lossy()])
                .map_err(|e| download_error(repo, "download", e))?;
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
                return self.skills_candidate(repo, &cache, commit);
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

    /// A repository of plain skills (folders holding a SKILL.md, as the
    /// Skills CLI installs), offered as one plugin named after the repository.
    fn skills_candidate(
        &self,
        repo: &str,
        cache: &Path,
        commit: String,
    ) -> PluginResult<Vec<PluginCandidate>> {
        let files = self.in_cache(cache, &["ls-tree", "-r", "-z", "--name-only", &commit])?;
        let files = String::from_utf8_lossy(&files);
        let skills = loose_skill_folders(files.split('\0'));
        if skills.is_empty() {
            return Err(PluginError::NotFound(format!(
                "{repo} has no Claude Code plugin or skills (no .claude-plugin/plugin.json, marketplace.json or SKILL.md)."
            )));
        }
        let description = match skills.as_slice() {
            [one] => {
                let file = if one == "." {
                    "SKILL.md".to_string()
                } else {
                    format!("{one}/SKILL.md")
                };
                self.show(cache, &commit, &file)
                    .and_then(|t| front_matter(&t, "description"))
            }
            many => Some(format!("{} skills", many.len())),
        };
        let name = repo.split_once('/').map_or(repo, |(_, n)| n).to_string();
        Ok(vec![PluginCandidate {
            problem: (!is_name(&name)).then(|| format!("`{name}` isn't a name DevSpace can use.")),
            name,
            path: ".".into(),
            description,
            version: None,
            commit,
        }])
    }
}

/// What git's failure to clone or fetch `repo` means. GitHub answers a
/// repository that doesn't exist as if it were private, asking for a login,
/// which git can't give since prompts are off: that's "not found".
fn download_error(repo: &str, doing: &str, err: PluginError) -> PluginError {
    let PluginError::Git(text) = err else {
        return err;
    };
    let missing = [
        "could not read Username",
        "terminal prompts disabled",
        "Repository not found",
    ];
    if missing.iter().any(|m| text.contains(m)) {
        PluginError::NotFound(format!(
            "{repo} wasn't found on GitHub (or it's private). Check the name."
        ))
    } else {
        PluginError::Git(format!("Couldn't {doing} {repo}: {text}"))
    }
}

/// Whether a pinned plugin is a repository of plain skills, with no plugin of
/// its own: its skills can sit anywhere `loose_skill_folders` looks.
fn is_skills_repo(pin: &Pin, dir: &Path) -> bool {
    pin.path == "." && !dir.join(".claude-plugin").exists()
}

/// Deepest a plain skill's folder can be, as in `skills/security/audit`.
const LOOSE_DEPTH: usize = 3;

/// The folder a `SKILL.md` marks as a skill in a repository of plain skills:
/// at most three folders deep, outside `node_modules` and hidden folders
/// (except `.claude` and `.agents`, where agents keep their skills).
fn loose_skill_folder(file: &str) -> Option<&str> {
    if file == "SKILL.md" {
        return Some(".");
    }
    let folder = file.strip_suffix("/SKILL.md")?;
    let parts: Vec<&str> = folder.split('/').collect();
    let allowed = |p: &&str| {
        !p.is_empty()
            && *p != "node_modules"
            && *p != ".."
            && (!p.starts_with('.') || *p == ".claude" || *p == ".agents")
    };
    (parts.len() <= LOOSE_DEPTH && parts.iter().all(allowed)).then_some(folder)
}

/// The skills in a repository of plain skills, from its files' paths: a
/// `SKILL.md` at the top makes the repository one skill; otherwise every
/// folder `loose_skill_folder` allows, but not one inside another skill, and
/// the first of each name (`skills/` first, then by path).
fn loose_skill_folders<'a>(files: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut folders: Vec<&str> = files.filter_map(loose_skill_folder).collect();
    if folders.contains(&".") {
        return vec![".".into()];
    }
    // `skills/` first, then where agents keep theirs, then anywhere else.
    let rank = |f: &str| {
        if f.starts_with("skills/") {
            0
        } else if f.starts_with(".claude/") || f.starts_with(".agents/") {
            1
        } else {
            2
        }
    };
    folders.sort_unstable_by(|a, b| (rank(a), a).cmp(&(rank(b), b)));
    folders.dedup();
    let mut picked: Vec<String> = Vec::new();
    for f in folders {
        let name = f.rsplit('/').next().unwrap_or(f);
        let inside = picked.iter().any(|p| f.starts_with(&format!("{p}/")));
        let taken = picked.iter().any(|p| p.rsplit('/').next() == Some(name));
        if !inside && !taken && is_name(name) {
            picked.push(f.to_string());
        }
    }
    picked
}

/// The SKILL.md files a walk of `dir` finds where `loose_skill_folder` looks,
/// never following symbolic links.
fn loose_skill_files(dir: &Path, rel: &str, depth: usize, out: &mut Vec<String>) {
    if depth > LOOSE_DEPTH {
        return;
    }
    let file = if rel.is_empty() {
        "SKILL.md".to_string()
    } else {
        format!("{rel}/SKILL.md")
    };
    if is_real_file(&dir.join("SKILL.md")) {
        out.push(file);
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let path = e.path();
        let Some(name) = e.file_name().to_str().map(String::from) else {
            continue;
        };
        let sub = if rel.is_empty() {
            name
        } else {
            format!("{rel}/{name}")
        };
        if is_real_dir(&path) && loose_skill_folder(&format!("{sub}/SKILL.md")).is_some() {
            loose_skill_files(&path, &sub, depth + 1, out);
        }
    }
}

/// The skills of a downloaded repository of plain skills. One that is itself
/// a skill takes the name its SKILL.md gives, else `skill`.
fn loose_skill_dirs(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut files = Vec::new();
    loose_skill_files(dir, "", 0, &mut files);
    loose_skill_folders(files.iter().map(String::as_str))
        .into_iter()
        .map(|f| {
            if f == "." {
                let text = fs::read_to_string(dir.join("SKILL.md")).unwrap_or_default();
                let name = front_matter(&text, "name")
                    .filter(|n| is_name(n))
                    .unwrap_or_else(|| "skill".into());
                (name, dir.to_path_buf())
            } else {
                let name = f.rsplit('/').next().unwrap_or(&f).to_string();
                (name, dir.join(&f))
            }
        })
        .collect()
}

/// The library with what each downloaded plugin holds.
pub fn library(root: &Path, store: &Path) -> PluginResult<Vec<PluginInfo>> {
    Ok(read_pins(root)?
        .into_iter()
        .map(|pin| {
            let dir = store_dir(store, &pin);
            let downloaded = dir.is_dir();
            let manifest = downloaded.then(|| plugin_manifest(&dir));
            let skills_repo = is_skills_repo(&pin, &dir);
            let field = |k: &str| {
                manifest
                    .as_ref()
                    .and_then(|m| m[k].as_str().map(String::from))
            };
            PluginInfo {
                version: field("version"),
                description: field("description"),
                contents: downloaded.then(|| contents(&dir, skills_repo)),
                downloaded,
                pin,
            }
        })
        .collect())
}

/// One file of a plugin's skill, sub-agent or command, as its page shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ItemFile {
    /// Its path in the skill's folder (`SKILL.md`, `references/api.md`), or
    /// the file's name for a sub-agent or command.
    pub path: String,
    pub size: u32,
    /// Its text, up to [`ITEM_FILE_MAX`]; `None` for a binary file or one
    /// past the page's total.
    pub text: Option<String>,
    pub truncated: bool,
}

/// Most of one file shown on an item's page, and of all its files together.
pub const ITEM_FILE_MAX: usize = 256 * 1024;
const ITEM_TOTAL_MAX: usize = 2 * 1024 * 1024;
/// Most files listed from one skill's folder, and how deep.
const ITEM_FILES: usize = 80;
const ITEM_DEPTH: usize = 3;

/// The files of `id` (`skills/tdd`, `agents/reviewer`, `commands/build`) in
/// the downloaded plugin `name`, to read on its page: real files only, never
/// through a symbolic link or into a hidden folder, its main file first.
/// Nothing in it is run.
pub fn item_files(root: &Path, store: &Path, name: &str, id: &str) -> PluginResult<Vec<ItemFile>> {
    let pin = read_pins(root)?
        .into_iter()
        .find(|p| p.name == name)
        .ok_or_else(|| PluginError::NotFound(format!("No plugin {name} in the library.")))?;
    let dir = store_dir(store, &pin);
    if !is_real_dir(&dir) {
        return Err(PluginError::Invalid(format!(
            "{name} isn't downloaded: download it first."
        )));
    }
    let manifest = plugin_manifest(&dir);
    let not_found = || PluginError::NotFound(format!("{name} has no {id}."));
    let (kind, item) = id.split_once('/').ok_or_else(not_found)?;
    let mut files: Vec<(String, PathBuf)> = match kind {
        "skills" => {
            let (_, folder) = skill_dirs(&dir, &manifest, is_skills_repo(&pin, &dir))
                .into_iter()
                .find(|(n, _)| n == item)
                .ok_or_else(not_found)?;
            let mut out = Vec::new();
            walk_item(&folder, "", 1, &mut out);
            out
        }
        "agents" | "commands" => {
            let (_, file) = md_files(&dir, kind, &manifest, kind)
                .into_iter()
                .find(|(n, _)| n == item)
                .ok_or_else(not_found)?;
            let shown = file
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            vec![(shown, file)]
        }
        _ => return Err(not_found()),
    };
    // SKILL.md, then the other Markdown, then the rest, each by path.
    files.sort_by_key(|(p, _)| (p != "SKILL.md", !p.ends_with(".md"), p.clone()));
    let mut total = 0;
    Ok(files
        .into_iter()
        .map(|(path, full)| {
            let bytes = fs::read(&full).unwrap_or_default();
            let size = bytes.len().min(u32::MAX as usize) as u32;
            let head = &bytes[..bytes.len().min(ITEM_FILE_MAX)];
            let binary = head.contains(&0);
            let text = (!binary && total < ITEM_TOTAL_MAX).then(|| {
                total += head.len();
                String::from_utf8_lossy(head).into_owned()
            });
            ItemFile {
                truncated: text.is_some() && bytes.len() > ITEM_FILE_MAX,
                path,
                size,
                text,
            }
        })
        .collect())
}

/// A skill folder's real files, never into hidden folders or `node_modules`.
fn walk_item(dir: &Path, prefix: &str, depth: usize, out: &mut Vec<(String, PathBuf)>) {
    let mut entries: Vec<_> = fs::read_dir(dir).into_iter().flatten().flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        if out.len() >= ITEM_FILES {
            return;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name == "node_modules" {
            continue;
        }
        let path = e.path();
        let rel = format!("{prefix}{name}");
        if is_real_file(&path) {
            out.push((rel, path));
        } else if depth < ITEM_DEPTH && is_real_dir(&path) {
            walk_item(&path, &format!("{rel}/"), depth + 1, out);
        }
    }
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
    let changed = git.in_cache(
        &cache,
        &["diff", "--name-only", &pin.commit, &latest, "--", path],
    )?;
    let changed: BTreeSet<String> = String::from_utf8_lossy(&changed)
        .lines()
        .map(String::from)
        .collect();
    let dir = store_dir(&git.store, pin);
    let changed_scripts = if dir.is_dir() {
        contents(&dir, is_skills_repo(pin, &dir))
            .scripts
            .into_iter()
            .filter(|s| {
                let in_repo = if pin.path == "." {
                    s.source.clone()
                } else {
                    format!("{}/{}", pin.path, s.source)
                };
                changed.contains(&in_repo)
            })
            .map(|s| s.id)
            .collect()
    } else {
        Vec::new()
    };
    Ok(PluginUpdate {
        current: pin.commit.clone(),
        commits: String::from_utf8_lossy(&count).trim().parse().unwrap_or(0),
        latest,
        diff,
        truncated,
        changed_scripts,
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
/// (folders of skills, or skill folders themselves); in a repository of plain
/// skills, wherever `loose_skill_folder` looks.
fn skill_dirs(dir: &Path, manifest: &Value, skills_repo: bool) -> Vec<(String, PathBuf)> {
    if skills_repo {
        return loose_skill_dirs(dir);
    }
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

/// A field (`description`, `name`) from a Markdown file's front matter.
pub(crate) fn front_matter(text: &str, key: &str) -> Option<String> {
    let rest = text.strip_prefix("---")?;
    let end = rest.find("\n---")?;
    let prefix = format!("{key}:");
    rest[..end].lines().find_map(|l| {
        l.strip_prefix(prefix.as_str())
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

/// Words that come before "agent" without naming a role: "the `parent` agent".
const NOT_ROLES: &[&str] = &[
    "parent",
    "main",
    "root",
    "child",
    "coding",
    "current",
    "calling",
    "the",
    "this",
    "that",
    "your",
    "our",
    "an",
    "a",
    "any",
    "other",
    "each",
    "every",
    "task",
    "background",
    "sub",
    "agent",
    "agents",
    "subagent",
    "completed",
    "running",
    "finished",
    "failed",
    "done",
    "new",
    "spawned",
    "launched",
];

/// Largest Markdown file read for roles, and most read from one skill.
const MAX_ROLE_FILE: u64 = 512 * 1024;
const MAX_ROLE_FILES: usize = 40;

/// The sub-agent roles `texts` name, in the order they first appear: a
/// backticked name before "agent(s)" or "sub-agent(s)", or a `subagent_type`.
/// A guess from the text: it can miss roles, and name a few that aren't.
pub fn spot_roles(texts: &[String]) -> Vec<SpottedRole> {
    static NAMED: OnceLock<Regex> = OnceLock::new();
    static TYPED: OnceLock<Regex> = OnceLock::new();
    let named = re(
        &NAMED,
        r"`([A-Za-z][A-Za-z0-9_:-]{0,63})`\*{0,2}\s+(?i:sub-?agents?|agents?)\b",
    );
    let typed = re(
        &TYPED,
        r#"subagent_type["'`]?\s*[:=]\s*["'`]?([A-Za-z][A-Za-z0-9_:.-]{0,63})"#,
    );
    let mut found: Vec<SpottedRole> = Vec::new();
    for text in texts {
        for line in text.lines() {
            let mut hits: Vec<(usize, String, Option<String>)> = Vec::new();
            for c in named.captures_iter(line) {
                let whole = c.get(0).map_or(0..0, |m| m.range());
                hits.push((
                    whole.start,
                    c[1].to_string(),
                    definition(&line[whole.end..]),
                ));
            }
            for c in typed.captures_iter(line) {
                let at = c.get(0).map_or(0, |m| m.start());
                hits.push((at, c[1].to_string(), None));
            }
            hits.sort_by_key(|h| h.0);
            for (_, name, description) in hits {
                if NOT_ROLES.contains(&name.to_lowercase().as_str()) {
                    continue;
                }
                match found
                    .iter_mut()
                    .find(|r| r.name.eq_ignore_ascii_case(&name))
                {
                    Some(r) => {
                        if r.description.is_none() {
                            r.description = description;
                        }
                    }
                    None => found.push(SpottedRole {
                        kind: if super::run::BUILTIN_AGENTS
                            .iter()
                            .any(|b| b.eq_ignore_ascii_case(&name))
                        {
                            RoleKind::BuiltIn
                        } else {
                            RoleKind::Unnamed
                        },
                        name,
                        description,
                    }),
                }
            }
        }
    }
    found
}

/// What follows a role's name when it defines it: "** is a delegated agent
/// for focused source exploration." → "A delegated agent for focused source
/// exploration".
fn definition(after: &str) -> Option<String> {
    let rest = after.trim_start_matches(['*', '_']).trim_start();
    let rest = ["is ", "are ", ": ", "— ", "– ", "- "]
        .iter()
        .find_map(|p| rest.strip_prefix(p))?;
    let end = rest.find(". ").map_or(rest.len(), |i| i + 1);
    let text: String = rest[..end]
        .trim()
        .trim_end_matches('.')
        .chars()
        .filter(|c| !matches!(c, '`' | '*'))
        .take(200)
        .collect();
    let mut chars = text.chars();
    let first = chars.next()?;
    Some(first.to_uppercase().chain(chars).collect())
}

/// A skill's Markdown, SKILL.md first, then the rest of its folder (two
/// folders deep), never through a symbolic link.
fn skill_texts(dir: &Path) -> Vec<String> {
    fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        paths.sort();
        for p in paths {
            if is_real_file(&p) && p.extension().is_some_and(|x| x == "md") {
                out.push(p);
            } else if depth < 2 && is_real_dir(&p) {
                walk(&p, depth + 1, out);
            }
        }
    }
    let mut files = vec![dir.join("SKILL.md")];
    walk(dir, 0, &mut files);
    let mut seen = BTreeSet::new();
    files
        .into_iter()
        .filter(|f| seen.insert(f.clone()))
        .take(MAX_ROLE_FILES)
        .filter(|f| fs::symlink_metadata(f).is_ok_and(|m| m.is_file() && m.len() <= MAX_ROLE_FILE))
        .filter_map(|f| fs::read_to_string(f).ok())
        .collect()
}

fn item(kind: &str, name: &str, file: &Path) -> PluginItem {
    let text = fs::read_to_string(file).unwrap_or_default();
    let roles = if kind == "skills" {
        file.parent()
            .map(|d| spot_roles(&skill_texts(d)))
            .unwrap_or_default()
    } else {
        spot_roles(std::slice::from_ref(&text))
    };
    PluginItem {
        id: format!("{kind}/{name}"),
        name: name.into(),
        description: front_matter(&text, "description"),
        warnings: warnings(&text),
        roles,
    }
}

/// Deepest a script can be in its skill's folder (`scripts/lib/x.py`), and
/// most listed from one skill.
const SCRIPT_DEPTH: usize = 3;
const MAX_SCRIPTS: usize = 60;

/// Interpreters a script can name in its `#!` line.
const INTERPRETERS: &[&str] = &["node", "python3", "bash", "sh", "zsh", "ruby", "perl"];

/// What runs a script: its `#!` line's program when it's one DevSpace knows
/// (`#!/usr/bin/env node`, `#!/bin/bash`), else its extension's.
pub fn interpreter(file: &str, first_line: &str) -> Option<String> {
    if let Some(shebang) = first_line.strip_prefix("#!") {
        let mut words = shebang.split_whitespace();
        let mut program = words.next().unwrap_or_default().rsplit('/').next();
        if program == Some("env") {
            program = words.find(|w| !w.starts_with('-'));
        }
        let program = match program {
            Some("python") => Some("python3"),
            p => p,
        };
        if let Some(p) = program.filter(|p| INTERPRETERS.contains(p)) {
            return Some(p.to_string());
        }
    }
    let ext = file.rsplit_once('.').map(|(_, e)| e)?;
    let program = match ext {
        "js" | "mjs" | "cjs" => "node",
        "py" => "python3",
        "sh" => "sh",
        "bash" => "bash",
        "zsh" => "zsh",
        "rb" => "ruby",
        "pl" => "perl",
        _ => return None,
    };
    Some(program.to_string())
}

/// Whether a script is a test: `*.test.*`, `*.spec.*`, `test_*.py`, or in a
/// `test`, `tests` or `__tests__` folder.
pub fn is_test_script(file: &str) -> bool {
    let (folders, name) = file.rsplit_once('/').unwrap_or(("", file));
    name.contains(".test.")
        || name.contains(".spec.")
        || name.starts_with("test_")
        || folders
            .split('/')
            .any(|f| matches!(f, "test" | "tests" | "__tests__"))
}

/// The scripts in a skill's folder (`dir`, inside the plugin's `root`): real
/// files with a tool library extension, never through a symbolic link, a
/// hidden folder or `node_modules`, with what the skill's text says of them.
fn skill_scripts(root: &Path, skill: &str, dir: &Path) -> Vec<PluginScript> {
    fn walk(dir: &Path, rel: &str, depth: usize, out: &mut Vec<(String, PathBuf)>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        let mut paths: Vec<(String, PathBuf)> = entries
            .flatten()
            .filter_map(|e| Some((e.file_name().to_str()?.to_string(), e.path())))
            .filter(|(name, _)| !name.starts_with('.') && name != "node_modules")
            .collect();
        paths.sort();
        for (name, path) in paths {
            if out.len() >= MAX_SCRIPTS {
                return;
            }
            let file = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            };
            let ext = name.rsplit_once('.').map(|(_, e)| e);
            if is_real_file(&path) && ext.is_some_and(|e| super::tools::EXTENSIONS.contains(&e)) {
                out.push((file, path));
            } else if depth < SCRIPT_DEPTH && is_real_dir(&path) {
                walk(&path, &file, depth + 1, out);
            }
        }
    }
    let mut files = Vec::new();
    walk(dir, "", 1, &mut files);
    if files.is_empty() {
        return Vec::new();
    }
    let texts = skill_texts(dir);
    let in_plugin = dir
        .strip_prefix(root)
        .ok()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| format!("{}/", p.to_string_lossy()))
        .unwrap_or_default();
    files
        .into_iter()
        .filter_map(|(file, path)| {
            let mut head = String::new();
            let _ = fs::File::open(&path).and_then(|f| f.take(512).read_to_string(&mut head));
            let first = head.lines().next().unwrap_or_default();
            let interpreter = interpreter(&file, first)?;
            Some(PluginScript {
                id: format!("skills/{skill}/{file}"),
                skill: skill.to_string(),
                source: format!("{in_plugin}{file}"),
                interpreter,
                test: is_test_script(&file),
                mentions: mentions(&texts, &file),
                ticked_by: Vec::new(),
                file,
            })
        })
        .collect()
}

/// Up to three lines of `texts` naming `file` (by its file name), tidied.
fn mentions(texts: &[String], file: &str) -> Vec<String> {
    let name = file.rsplit('/').next().unwrap_or(file);
    let mut found: Vec<String> = Vec::new();
    for line in texts.iter().flat_map(|t| t.lines()) {
        if !line.contains(name) {
            continue;
        }
        let tidy: String = line
            .trim()
            .trim_start_matches(['-', '*', '#', '>', ' '])
            .chars()
            .take(200)
            .collect();
        if !tidy.is_empty() && !found.contains(&tidy) {
            found.push(tidy);
        }
        if found.len() == 3 {
            break;
        }
    }
    found
}

/// Marks each script with the agents that tick it.
pub fn mark_ticked(plugins: &mut [PluginInfo], agents: &[super::Found]) {
    for p in plugins {
        let Some(c) = &mut p.contents else { continue };
        for s in &mut c.scripts {
            s.ticked_by = agents
                .iter()
                .filter(|a| {
                    a.def
                        .plugins
                        .iter()
                        .any(|u| u.name == p.pin.name && u.tools.contains(&s.id))
                })
                .map(|a| a.id.clone())
                .collect();
        }
    }
}

/// What a downloaded plugin holds, and what of it never loads. `skills_repo`:
/// a repository of plain skills (`is_skills_repo`).
pub fn contents(dir: &Path, skills_repo: bool) -> PluginContents {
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
    let skills = skill_dirs(dir, &manifest, skills_repo);
    PluginContents {
        scripts: skills
            .iter()
            .flat_map(|(n, d)| skill_scripts(dir, n, d))
            .collect(),
        skills: skills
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
        extras: extras(dir, &manifest),
    }
    .with_plugin_roles()
}

impl PluginContents {
    /// Marks the roles that are this plugin's own sub-agents (`reviewer`, or
    /// `kit:reviewer` namespaced), and drops a sub-agent's role naming itself.
    fn with_plugin_roles(mut self) -> Self {
        let own: Vec<String> = self.agents.iter().map(|a| a.name.clone()).collect();
        let is_own = |name: &str| {
            let bare = name.rsplit(':').next().unwrap_or(name);
            own.iter().any(|a| a.eq_ignore_ascii_case(bare))
        };
        for list in [&mut self.skills, &mut self.agents, &mut self.commands] {
            for item in list.iter_mut() {
                let me = item.name.clone();
                item.roles.retain(|r| !r.name.eq_ignore_ascii_case(&me));
                for r in &mut item.roles {
                    if r.kind == RoleKind::Unnamed && is_own(&r.name) {
                        r.kind = RoleKind::Plugin;
                    }
                }
            }
        }
        self
    }
}

/// A manifest field as JSON values: inline objects as they are, and the files
/// it names (inside `dir` only, real files only) read.
fn manifest_values(dir: &Path, field: &Value) -> Vec<Value> {
    let read = |s: &str| {
        let s = s.trim_start_matches("./");
        if !is_inner_path(s) || !is_real_file(&dir.join(s)) {
            return None;
        }
        fs::read_to_string(dir.join(s))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
    };
    match field {
        Value::String(s) => read(s).into_iter().collect(),
        Value::Array(a) => a
            .iter()
            .filter_map(|v| match v {
                Value::String(s) => read(s),
                Value::Object(_) => Some(v.clone()),
                _ => None,
            })
            .collect(),
        Value::Object(_) => vec![field.clone()],
        _ => Vec::new(),
    }
}

/// A server's command line or URL.
fn server_line(name: &str, server: &Value) -> String {
    if let Some(url) = server["url"].as_str() {
        return format!("{name}: {url}");
    }
    let mut line = server["command"].as_str().unwrap_or("?").to_string();
    for arg in server["args"].as_array().into_iter().flatten() {
        if let Some(a) = arg.as_str() {
            line.push(' ');
            line.push_str(a);
        }
    }
    format!("{name}: {line}")
}

/// What a plugin's hooks and servers run, from its default files and its
/// manifest's fields.
fn extras(dir: &Path, manifest: &Value) -> PluginExtras {
    let mut out = PluginExtras::default();
    let mut hook_files = Vec::new();
    if is_real_file(&dir.join("hooks/hooks.json")) {
        hook_files.extend(manifest_values(dir, &json!("hooks/hooks.json")));
    }
    // The manifest may name the default file again; it's listed once.
    for v in manifest_values(dir, &manifest["hooks"]) {
        if !hook_files.contains(&v) {
            hook_files.push(v);
        }
    }
    for file in &hook_files {
        let events = if file["hooks"].is_object() {
            &file["hooks"]
        } else {
            file
        };
        for (event, groups) in events.as_object().into_iter().flatten() {
            for group in groups.as_array().into_iter().flatten() {
                let matcher = group["matcher"]
                    .as_str()
                    .filter(|m| !m.is_empty() && *m != "*")
                    .map(|m| format!(" ({m})"))
                    .unwrap_or_default();
                for hook in group["hooks"].as_array().into_iter().flatten() {
                    let what = match hook["type"].as_str().unwrap_or("command") {
                        "command" => hook["command"].as_str().unwrap_or("?").to_string(),
                        "http" => hook["url"].as_str().unwrap_or("?").to_string(),
                        kind => format!("{kind}: {}", hook["prompt"].as_str().unwrap_or("?")),
                    };
                    out.hooks.push(format!("{event}{matcher}: {what}"));
                }
            }
        }
    }
    for (file, field, list) in [
        (".mcp.json", "mcpServers", &mut out.mcp_servers),
        (".lsp.json", "lspServers", &mut out.lsp_servers),
    ] {
        let mut values = Vec::new();
        if is_real_file(&dir.join(file)) {
            values.extend(manifest_values(dir, &json!(file)));
        }
        for v in manifest_values(dir, &manifest[field]) {
            if !values.contains(&v) {
                values.push(v);
            }
        }
        for v in &values {
            let servers = if v[field].is_object() { &v[field] } else { v };
            for (name, server) in servers.as_object().into_iter().flatten() {
                list.push(server_line(name, server));
            }
        }
    }
    out
}

/// DevSpace's own revision of the copies it builds for Claude Code. Bump it
/// whenever what DevSpace adds to a copy changes (the session hook, the
/// manifest it writes): Claude Code caches a plugin by version, so a copy
/// rebuilt at the same version is never picked up.
const COPY_REVISION: u32 = 2;

/// The version DevSpace gives a plugin it builds for Claude Code: the
/// plugin's own `x.y.z` (else `0.0.0`), the pinned commit and
/// `COPY_REVISION`, so Claude Code sees a new version whenever the pin moves
/// or DevSpace's part of the copy changes (`1.2.0-devspace-7c6715c.2`).
pub fn claude_code_version(version: Option<&str>, commit: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    let base = version
        .and_then(|v| re(&RE, r"^\d+\.\d+\.\d+").find(v))
        .map_or("0.0.0", |m| m.as_str());
    format!(
        "{base}-devspace-{}.{COPY_REVISION}",
        &commit[..7.min(commit.len())]
    )
}

/// The short commit in a version `claude_code_version` made, with or without
/// the revision (copies built before it have none).
pub fn commit_from_version(version: &str) -> Option<String> {
    let (_, rest) = version.rsplit_once("-devspace-")?;
    let short = rest.split_once('.').map_or(rest, |(c, _)| c);
    (short.len() >= 7 && short.chars().all(|c| c.is_ascii_hexdigit())).then(|| short.into())
}

/// Where DevSpace's session-start hook lives in a copy it builds.
const SESSION_HOOK_FILE: &str = "devspace/session-hook.json";

/// DevSpace's one `SessionStart` hook: it prints which plugin loaded, at which
/// commit, and nothing else. The name and commit are checked (letters, digits,
/// `.`, `_`, `-`; hex), so nothing in them needs quoting. The plugin's name is
/// bright cyan and `DevSpace` bright blue, in the terminal's own palette; each
/// resets only the foreground (`39`), so Claude Code's dimming of the line stays.
/// JSON carries the escapes as `\u001b`; `printf %s` prints them untouched,
/// where some shells' `echo` would turn them into raw bytes and break the JSON.
fn session_hook(pin: &Pin) -> Value {
    let message = format!(
        "\x1b[96m{}\x1b[39m ({}) loaded from \x1b[94mDevSpace\x1b[39m",
        pin.name,
        &pin.commit[..7.min(pin.commit.len())]
    );
    let output = json!({ "systemMessage": message }).to_string();
    json!({
        "description": "DevSpace: says which plugin this session loaded",
        "hooks": {
            "SessionStart": [{
                "matcher": "startup",
                "hooks": [{ "type": "command", "command": format!("printf '%s\\n' '{output}'") }]
            }]
        }
    })
}

/// Builds the copy the user's own Claude Code installs (Phase 28). Like a
/// run's copy, it holds the plugin's skills, sub-agents and commands with a
/// plugin.json of its own; with `let_in` (and a plugin.json of the plugin's
/// own), it's the whole plugin as published, hooks and servers too. Either
/// way its version names the pinned commit, and with `session_line` it gets
/// DevSpace's one `SessionStart` hook saying it loaded.
pub fn build_for_claude_code(
    store: &Path,
    pin: &Pin,
    dest: &Path,
    let_in: bool,
    session_line: bool,
) -> Result<(), String> {
    if !is_name(&pin.name) || !is_commit(&pin.commit) {
        return Err(format!("Plugin `{}` has a bad name or commit.", pin.name));
    }
    let src = store_dir(store, pin);
    if !src.is_dir() {
        return Err(format!(
            "Plugin `{}` isn't downloaded yet: download it on its page.",
            pin.name
        ));
    }
    let io = |e: std::io::Error| e.to_string();
    let original = plugin_manifest(&src);
    let whole = let_in && !is_skills_repo(pin, &src) && original.is_object();
    let mut manifest = if whole {
        let _ = fs::remove_dir_all(dest);
        copy_tree(&src, dest, 0).map_err(io)?;
        original.clone()
    } else {
        let usage = PluginUse {
            name: pin.name.clone(),
            only: None,
            tools: Vec::new(),
        };
        build_for_run(store, std::slice::from_ref(pin), &usage, dest)?;
        json!({ "description": original["description"].as_str().unwrap_or("") })
    };
    manifest["name"] = json!(pin.name);
    manifest["version"] = json!(claude_code_version(
        original["version"].as_str(),
        &pin.commit
    ));
    if session_line {
        let file = dest.join(SESSION_HOOK_FILE);
        fs::create_dir_all(file.parent().unwrap_or(dest)).map_err(io)?;
        fs::write(&file, session_hook(pin).to_string()).map_err(io)?;
        let ours = json!(format!("./{SESSION_HOOK_FILE}"));
        manifest["hooks"] = match manifest["hooks"].take() {
            Value::Null => ours,
            Value::String(s) => json!([s, ours]),
            Value::Array(mut a) => {
                a.push(ours);
                Value::Array(a)
            }
            // Inline hooks go in a file of their own beside ours.
            inline @ Value::Object(_) => {
                let theirs = dest.join("devspace/plugin-hooks.json");
                let inline = if inline["hooks"].is_object() {
                    inline
                } else {
                    json!({ "hooks": inline })
                };
                fs::write(&theirs, inline.to_string()).map_err(io)?;
                json!(["./devspace/plugin-hooks.json", ours])
            }
            _ => ours,
        };
    }
    fs::create_dir_all(dest.join(".claude-plugin")).map_err(io)?;
    fs::write(
        dest.join(".claude-plugin/plugin.json"),
        serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?,
    )
    .map_err(io)?;
    Ok(())
}

/// Copies regular files only, never following or copying symbolic links.
pub(crate) fn copy_tree(from: &Path, to: &Path, depth: usize) -> std::io::Result<()> {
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

/// A plugin's script as a run gets it.
#[derive(Debug, Clone, PartialEq)]
pub struct RunScript {
    /// `skills/security-audit/validate-findings.cjs`.
    pub id: String,
    /// Its absolute path in the run's copy: the only way it's allowed.
    pub path: PathBuf,
    pub interpreter: String,
}

impl RunScript {
    /// The Bash rule that allows exactly this script with its interpreter.
    pub fn rule(&self) -> String {
        format!("Bash({} {}:*)", self.interpreter, self.path.display())
    }

    /// How the agent runs it.
    pub fn command(&self) -> String {
        format!("{} {}", self.interpreter, self.path.display())
    }
}

/// What a run's copy of a plugin holds.
#[derive(Debug, Clone, PartialEq)]
pub struct Built {
    /// Skills, sub-agents and commands.
    pub items: usize,
    /// The scripts the agent ticked.
    pub scripts: Vec<RunScript>,
}

/// Builds the copy a run loads: the ticked skills, sub-agents and commands of
/// a pinned plugin, with a plugin.json naming nothing else, and the ticked
/// scripts (copied on their own when their skill isn't loaded).
pub fn build_for_run(
    store: &Path,
    pins: &[Pin],
    usage: &PluginUse,
    dest: &Path,
) -> Result<Built, String> {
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
    let skills = skill_dirs(&src, &manifest, is_skills_repo(pin, &src));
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
    let scripts: Vec<(PluginScript, PathBuf)> = if usage.tools.is_empty() {
        Vec::new()
    } else {
        skills
            .iter()
            .flat_map(|(n, d)| {
                skill_scripts(&src, n, d)
                    .into_iter()
                    .map(|s| {
                        let from = d.join(&s.file);
                        (s, from)
                    })
                    .collect::<Vec<_>>()
            })
            .collect()
    };
    for id in &usage.tools {
        if !scripts.iter().any(|(s, _)| s.id == *id) {
            return Err(format!(
                "Plugin `{}` has no script `{id}`: untick it in the agent's Plugins.",
                pin.name
            ));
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
    let mut ticked = Vec::new();
    for (script, from) in scripts {
        if !usage.tools.contains(&script.id) {
            continue;
        }
        let path = dest.join(&script.id);
        if !is_real_file(&path) {
            fs::create_dir_all(path.parent().unwrap_or(dest)).map_err(io)?;
            fs::copy(&from, &path).map_err(io)?;
        }
        ticked.push(RunScript {
            id: script.id,
            path,
            interpreter: script.interpreter,
        });
    }
    Ok(Built {
        items: n,
        scripts: ticked,
    })
}

/// The part of the agent's skill that names the plugins' scripts it may run.
pub fn scripts_section(scripts: &[(String, RunScript)]) -> String {
    let mut s = String::from(
        "\n\n## Scripts from plugins\n\nThese scripts from your plugins' skills are allowed. Run each with Bash exactly as written here, by its full path and with this interpreter (not after `cd`, and not through another program); other ways of running them are refused.\n\n",
    );
    for (plugin, script) in scripts {
        s.push_str(&format!(
            "- `{}` ({plugin}, {})\n",
            script.command(),
            script.id
        ));
    }
    s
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
        write(&dir.join("skills/tdd/check.js"), "console.log(1);\n");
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
        let c = contents(tmp.path(), false);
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
    fn reads_an_items_files_for_its_page() {
        let tmp = tempfile::tempdir().unwrap();
        let (root, store) = (tmp.path().join("agents"), tmp.path().join("store"));
        let pin = Pin {
            name: "kit".into(),
            repo: "acme/kit".into(),
            path: "kit".into(),
            commit: "a".repeat(40),
        };
        fs::create_dir_all(&root).unwrap();
        write_pins(&root, std::slice::from_ref(&pin)).unwrap();
        let err = item_files(&root, &store, "kit", "skills/tdd").unwrap_err();
        assert!(err.to_string().contains("download it first"), "{err}");

        let dir = store_dir(&store, &pin);
        plugin(&dir);
        write(&dir.join("skills/tdd/.secret/x.md"), "hidden");
        write(&dir.join("skills/tdd/logo.png"), "\u{0}png");
        let files = item_files(&root, &store, "kit", "skills/tdd").unwrap();
        let paths: Vec<&str> = files.iter().map(|f| f.path.as_str()).collect();
        // SKILL.md first, Markdown next; never the link or a hidden folder.
        assert_eq!(paths, ["SKILL.md", "refs/notes.md", "check.js", "logo.png"]);
        assert!(files[0].text.as_deref().unwrap().contains("Write a test."));
        assert_eq!(files[3].text, None, "binary");

        let agent = item_files(&root, &store, "kit", "agents/reviewer").unwrap();
        assert_eq!(agent[0].path, "reviewer.md");
        assert!(item_files(&root, &store, "kit", "skills/nope").is_err());
        assert!(item_files(&root, &store, "kit", "hooks/start").is_err());
        assert!(item_files(&root, &store, "kit", "skills/../hooks").is_err());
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
            tools: Vec::new(),
        };
        assert_eq!(
            build_for_run(&store, std::slice::from_ref(&pin), &all, &dest)
                .unwrap()
                .items,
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
            tools: Vec::new(),
        };
        assert_eq!(
            build_for_run(&store, std::slice::from_ref(&pin), &some, &dest)
                .unwrap()
                .items,
            2
        );
        assert!(!dest.join("skills/babysit").exists());
        assert!(!dest.join("commands").exists());

        let unknown = PluginUse {
            name: "kit".into(),
            only: Some(vec!["skills/nope".into()]),
            tools: Vec::new(),
        };
        assert!(build_for_run(&store, std::slice::from_ref(&pin), &unknown, &dest).is_err());
        let missing = PluginUse {
            name: "other".into(),
            only: None,
            tools: Vec::new(),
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
        write(
            &origin.join("plugins/kit/skills/tdd/check.js"),
            "console.log(2);\n",
        );
        git(&origin, &["commit", "-qam", "two"]);
        let up = check_update(&root, &g, "kit").unwrap();
        assert_eq!(up.commits, 1);
        assert_eq!(up.changed_scripts, ["skills/tdd/check.js"]);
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

    #[test]
    fn a_missing_repository_is_not_found_rather_than_a_login_prompt() {
        let prompt =
            "fatal: could not read Username for 'https://github.com': terminal prompts disabled";
        let err = download_error("acme/nope", "download", PluginError::Git(prompt.into()));
        assert!(matches!(&err, PluginError::NotFound(_)));
        assert_eq!(
            err.to_string(),
            "acme/nope wasn't found on GitHub (or it's private). Check the name."
        );
        let offline = "fatal: unable to access 'https://github.com/acme/kit.git/': Could not resolve host: github.com";
        let err = download_error("acme/kit", "fetch", PluginError::Git(offline.into()));
        assert!(matches!(&err, PluginError::Git(_)));
        assert!(
            err.to_string()
                .starts_with("Couldn't fetch acme/kit: fatal: unable to access")
        );
    }

    #[test]
    fn spots_the_sub_agents_a_skill_starts() {
        let skill = "## Platform terminology\n\n- **Parent** is the agent that coordinates the run.\n- **`research` agent** is a delegated agent for focused source exploration and factual verification.\n- **`general` agent** is a delegated agent for broad investigation. It may run tests.\n\nThe `parent` agent owns shared state.\n";
        let hunting = "Launch several `research` agents in parallel. Assign units to `general` agents.\nThen call the Agent tool with subagent_type: \"code-reviewer\" and `Explore` sub-agents.\n";
        let roles = spot_roles(&[skill.to_string(), hunting.to_string()]);
        let names: Vec<&str> = roles.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["research", "general", "code-reviewer", "Explore"]);
        assert_eq!(
            roles[0].description.as_deref(),
            Some("A delegated agent for focused source exploration and factual verification")
        );
        assert_eq!(
            roles[1].description.as_deref(),
            Some("A delegated agent for broad investigation")
        );
        assert!(roles[2].description.is_none());
        assert!(spot_roles(&["Use Read and Grep.".to_string()]).is_empty());

        // From a skill's folder: its SKILL.md and the files beside it.
        let tmp = tempfile::tempdir().unwrap();
        plugin(tmp.path());
        write(
            &tmp.path().join("skills/tdd/refs/roles.md"),
            "Hand it to a `tester` agent.",
        );
        let c = contents(tmp.path(), false);
        let tdd = c.skills.iter().find(|i| i.name == "tdd").unwrap();
        assert_eq!(
            tdd.roles,
            [SpottedRole {
                name: "tester".into(),
                description: None,
                kind: RoleKind::Unnamed
            }]
        );
        // The plugin's own sub-agent, and Claude Code's, are told apart.
        write(
            &tmp.path().join("skills/tdd/refs/more.md"),
            "Ask the `kit:reviewer` agent, or an `Explore` agent.",
        );
        let c = contents(tmp.path(), false);
        let tdd = c.skills.iter().find(|i| i.name == "tdd").unwrap();
        let kinds: Vec<(&str, RoleKind)> = tdd
            .roles
            .iter()
            .map(|r| (r.name.as_str(), r.kind))
            .collect();
        assert_eq!(
            kinds,
            [
                ("kit:reviewer", RoleKind::Plugin),
                ("Explore", RoleKind::BuiltIn),
                ("tester", RoleKind::Unnamed)
            ]
        );
    }

    #[test]
    fn finds_plain_skills_where_the_skills_cli_keeps_them() {
        let pick = |files: &[&str]| loose_skill_folders(files.iter().copied());
        assert_eq!(
            pick(&[
                "README.md",
                "skills/audit/SKILL.md",
                "skills/audit/refs/SKILL.md",
                "skills/audit/HUNTING.md",
                ".claude/skills/tdd/SKILL.md",
                ".agents/skills/grill/SKILL.md",
                "docs/xlsx/SKILL.md",
                "other/audit/SKILL.md",
                ".github/skills/ci/SKILL.md",
                "node_modules/x/SKILL.md",
                "a/b/c/d/SKILL.md",
                "skills/bad name/SKILL.md",
            ]),
            [
                "skills/audit",
                ".agents/skills/grill",
                ".claude/skills/tdd",
                "docs/xlsx",
            ]
        );
        assert_eq!(pick(&["SKILL.md", "skills/x/SKILL.md"]), ["."]);
        assert!(pick(&["README.md", "src/main.rs"]).is_empty());

        // On disk, the same rules, without following symbolic links.
        let tmp = tempfile::tempdir().unwrap();
        write(&tmp.path().join("skills/audit/SKILL.md"), "Audit.");
        write(&tmp.path().join("docs/xlsx/SKILL.md"), "Sheets.");
        write(&tmp.path().join(".github/skills/ci/SKILL.md"), "CI.");
        let outside = tempfile::tempdir().unwrap();
        write(&outside.path().join("linked/SKILL.md"), "Linked.");
        symlink(outside.path(), tmp.path().join("skills/link")).unwrap();
        let found = loose_skill_dirs(tmp.path());
        let names: Vec<&str> = found.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["audit", "xlsx"]);
        assert_eq!(found[1].1, tmp.path().join("docs/xlsx"));

        let one = tempfile::tempdir().unwrap();
        write(
            &one.path().join("SKILL.md"),
            "---\nname: review\ndescription: Review it.\n---\n",
        );
        assert_eq!(loose_skill_dirs(one.path())[0].0, "review");
    }

    /// A repository of plain skills, as the Skills CLI installs from, against
    /// a local repository standing in for GitHub: offered as one plugin named
    /// after the repository, listed and copied into a run like any other.
    #[test]
    fn adds_a_repository_of_plain_skills() {
        let tmp = tempfile::tempdir().unwrap();
        let origin = tmp.path().join("origin");
        fs::create_dir_all(&origin).unwrap();
        git(&origin, &["init", "-q", "-b", "main"]);
        git(&origin, &["config", "user.email", "t@example.com"]);
        git(&origin, &["config", "user.name", "T"]);
        write(&origin.join("README.md"), "npx skills add …");
        write(
            &origin.join("skills/security-audit/SKILL.md"),
            "---\nname: security-audit\ndescription: Audit a codebase.\n---\nRead HUNTING.md.\n",
        );
        write(&origin.join("skills/security-audit/HUNTING.md"), "Hunt.");
        write(&origin.join("skills/security-audit/check.cjs"), "// check");
        git(&origin, &["add", "."]);
        git(&origin, &["commit", "-qm", "one"]);

        let store = tmp.path().join("store");
        let g = Git {
            git: "git".into(),
            store: store.clone(),
            env: Vec::new(),
        };
        let cache = g.cache("acme/security-audit-skill");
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

        let found = g.candidates("acme/security-audit-skill").unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "security-audit-skill");
        assert_eq!(found[0].path, ".");
        assert_eq!(found[0].description.as_deref(), Some("Audit a codebase."));
        assert!(found[0].problem.is_none());

        let root = tmp.path().join("agents");
        fs::create_dir_all(&root).unwrap();
        let pin = add(
            &root,
            &g,
            "acme/security-audit-skill",
            "security-audit-skill",
        )
        .unwrap();
        let lib = library(&root, &store).unwrap();
        let c = lib[0].contents.as_ref().unwrap();
        assert_eq!(c.skills.len(), 1);
        assert_eq!(c.skills[0].id, "skills/security-audit");
        assert!(c.not_loaded.is_empty());

        let dest = tmp.path().join("run/security-audit-skill");
        let some = PluginUse {
            name: pin.name.clone(),
            only: Some(vec!["skills/security-audit".into()]),
            tools: Vec::new(),
        };
        assert_eq!(
            build_for_run(&store, &[pin], &some, &dest).unwrap().items,
            1
        );
        assert!(dest.join("skills/security-audit/HUNTING.md").is_file());
        assert!(dest.join("skills/security-audit/check.cjs").is_file());
        assert!(!dest.join("README.md").exists());

        // A repository with neither a plugin nor skills says so.
        git(&origin, &["rm", "-rq", "skills"]);
        git(&origin, &["commit", "-qm", "two"]);
        let err = g.candidates("acme/security-audit-skill").unwrap_err();
        assert!(err.to_string().contains("no Claude Code plugin or skills"));
    }

    #[test]
    fn knows_what_runs_a_script() {
        assert_eq!(
            interpreter("a.cjs", "'use strict';").as_deref(),
            Some("node")
        );
        assert_eq!(interpreter("a.py", "").as_deref(), Some("python3"));
        assert_eq!(
            interpreter("a.js", "#!/usr/bin/env -S node --no-warnings").as_deref(),
            Some("node")
        );
        assert_eq!(
            interpreter("a", "#!/usr/bin/python").as_deref(),
            Some("python3")
        );
        assert_eq!(interpreter("a.sh", "#!/bin/bash").as_deref(), Some("bash"));
        // A program DevSpace doesn't know falls back to the extension.
        assert_eq!(
            interpreter("a.sh", "#!/usr/local/bin/fish").as_deref(),
            Some("sh")
        );
        assert_eq!(interpreter("a.json", ""), None);
        for test in [
            "a.test.cjs",
            "a.spec.js",
            "test_a.py",
            "tests/a.sh",
            "x/__tests__/a.js",
        ] {
            assert!(is_test_script(test), "{test}");
        }
        assert!(!is_test_script("validate-findings.cjs"));
        assert!(!is_test_script("attest.js"));
    }

    #[test]
    fn lists_the_scripts_in_a_skills_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        write(
            &dir.join("skills/audit/SKILL.md"),
            "---\nname: audit\n---\n- Check the findings with `node validate-findings.cjs out.json`.\nThen run validate-coverage.py on the ledger.\n",
        );
        write(
            &dir.join("skills/audit/validate-findings.cjs"),
            "'use strict';\n",
        );
        write(
            &dir.join("skills/audit/validate-findings.test.cjs"),
            "test\n",
        );
        write(
            &dir.join("skills/audit/validate-coverage.py"),
            "#!/usr/bin/env python3\n",
        );
        write(
            &dir.join("skills/audit/scripts/check.sh"),
            "#!/usr/bin/env bash\n",
        );
        write(&dir.join("skills/audit/scripts/run"), "#!/bin/sh\n");
        write(&dir.join("skills/audit/report-schema.json"), "{}");
        write(&dir.join("skills/audit/node_modules/x/index.js"), "");
        write(&dir.join("skills/audit/.cache/x.js"), "");
        symlink("/etc/hosts", dir.join("skills/audit/linked.js")).unwrap();
        symlink(
            dir.join("skills/audit/scripts"),
            dir.join("skills/audit/more"),
        )
        .unwrap();

        let c = contents(dir, false);
        let got: Vec<(&str, &str, bool)> = c
            .scripts
            .iter()
            .map(|s| (s.id.as_str(), s.interpreter.as_str(), s.test))
            .collect();
        assert_eq!(
            got,
            [
                ("skills/audit/scripts/check.sh", "bash", false),
                ("skills/audit/validate-coverage.py", "python3", false),
                ("skills/audit/validate-findings.cjs", "node", false),
                ("skills/audit/validate-findings.test.cjs", "node", true),
            ]
        );
        let findings = &c.scripts[2];
        assert_eq!(findings.skill, "audit");
        assert_eq!(findings.file, "validate-findings.cjs");
        assert_eq!(findings.source, "skills/audit/validate-findings.cjs");
        assert_eq!(
            findings.mentions,
            ["Check the findings with `node validate-findings.cjs out.json`."]
        );
        assert_eq!(
            c.scripts[1].mentions,
            ["Then run validate-coverage.py on the ledger."]
        );
        assert!(c.scripts[3].mentions.is_empty());
    }

    #[test]
    fn a_run_gets_the_ticked_scripts_by_their_exact_path() {
        let tmp = tempfile::tempdir().unwrap();
        let store = tmp.path().join("store");
        let pin = Pin {
            name: "kit".into(),
            repo: "acme/kit".into(),
            path: ".".into(),
            commit: "a".repeat(40),
        };
        let src = store_dir(&store, &pin);
        plugin(&src);
        write(
            &src.join("skills/babysit/poll.py"),
            "#!/usr/bin/env python3\n",
        );
        let dest = tmp.path().join("run/kit");

        // Its skill isn't loaded: the script is copied on its own.
        let usage = PluginUse {
            name: "kit".into(),
            only: Some(vec!["skills/tdd".into()]),
            tools: vec![
                "skills/tdd/check.js".into(),
                "skills/babysit/poll.py".into(),
            ],
        };
        let built = build_for_run(&store, std::slice::from_ref(&pin), &usage, &dest).unwrap();
        assert_eq!(built.items, 1);
        assert!(!dest.join("skills/babysit/SKILL.md").exists());
        let rules: Vec<String> = built.scripts.iter().map(RunScript::rule).collect();
        assert_eq!(
            rules,
            [
                format!(
                    "Bash(python3 {}:*)",
                    dest.join("skills/babysit/poll.py").display()
                ),
                format!(
                    "Bash(node {}:*)",
                    dest.join("skills/tdd/check.js").display()
                ),
            ]
        );
        assert!(dest.join("skills/babysit/poll.py").is_file());
        let section = scripts_section(&[("kit".into(), built.scripts[1].clone())]);
        assert!(section.contains(&format!(
            "`node {}`",
            dest.join("skills/tdd/check.js").display()
        )));

        let unknown = PluginUse {
            name: "kit".into(),
            only: None,
            tools: vec!["skills/tdd/../../evil.js".into()],
        };
        let err = build_for_run(&store, &[pin], &unknown, &dest).unwrap_err();
        assert!(err.contains("has no script"), "{err}");
    }

    #[test]
    fn marks_the_scripts_agents_tick() {
        let tmp = tempfile::tempdir().unwrap();
        plugin(tmp.path());
        let mut lib = vec![PluginInfo {
            pin: Pin {
                name: "kit".into(),
                repo: "acme/kit".into(),
                path: ".".into(),
                commit: "a".repeat(40),
            },
            downloaded: true,
            version: None,
            description: None,
            contents: Some(contents(tmp.path(), false)),
        }];
        let def: super::super::AgentDef = serde_json::from_str(
            r#"{"name":"A","plugins":[{"name":"kit","tools":["skills/tdd/check.js"]}]}"#,
        )
        .unwrap();
        let agent = super::super::Found {
            id: "audit".into(),
            dir: tmp.path().join("audit"),
            def,
        };
        mark_ticked(&mut lib, &[agent]);
        let s = &lib[0].contents.as_ref().unwrap().scripts[0];
        assert_eq!(s.id, "skills/tdd/check.js");
        assert_eq!(s.ticked_by, ["audit"]);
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
            "cloudflare/security-audit-skill",
        ] {
            let found = g.candidates(repo).unwrap();
            let usable: Vec<_> = found.iter().filter(|c| c.problem.is_none()).collect();
            println!("{repo}: {} plugin(s), {} usable", found.len(), usable.len());
            let pin = add(&root, &g, repo, &usable[0].name).unwrap();
            let dir = store_dir(&g.store, &pin);
            let c = contents(&dir, is_skills_repo(&pin, &dir));
            let warned = c.skills.iter().filter(|i| !i.warnings.is_empty()).count();
            let roles: BTreeSet<&str> = c
                .skills
                .iter()
                .chain(&c.agents)
                .flat_map(|i| i.roles.iter().map(|r| r.name.as_str()))
                .collect();
            println!("  roles spotted: {roles:?}");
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
                tools: Vec::new(),
            };
            let n = build_for_run(&g.store, &read_pins(&root).unwrap(), &all, &dest)
                .unwrap()
                .items;
            assert_eq!(n, c.skills.len() + c.agents.len() + c.commands.len());
            assert!(!dest.join("hooks").exists() && !dest.join(".mcp.json").exists());
        }
    }
}
