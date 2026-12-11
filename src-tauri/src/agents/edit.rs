//! The Agent tab: reading, saving and creating runner agents' own files.
//!
//! Only an agent's `agent.json`, `SKILL.md`, `subagents/<name>.md` (named sub-agent
//! agents) and `skills/<name>.md` (extra skills) are ever read or written, in
//! the agent's folder under its project's `agents` glob. Never the runner,
//! never jira-pickup or code-review, never a symlink. Every save names the
//! version of each file it saw, and a file that changed since is a conflict.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use specta::Type;

#[cfg(test)]
use super::find;
use super::run::{BUILTIN_AGENTS, DENIED_TOOLS, EDIT_TOOLS, READ_ONLY_TOOLS, deny_paths};
use super::{AgentDef, Permissions, Workspace, is_slug};
use crate::config::version;
use crate::envfile::write_atomic;
use crate::error::AppError;
use crate::manifest::scan::Project;
use crate::manifest::types::Manifest;

/// The largest file the Agent tab reads or writes.
const MAX_FILE: u64 = 1024 * 1024;

/// The only `agents` glob New agent can add a folder to.
pub const NEW_AGENT_PATTERN: &str = "*/agent.json";

#[derive(Debug, thiserror::Error)]
pub enum EditError {
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    NotFound(String),
    #[error("{0} changed since it was opened. Reload before saving.")]
    Conflict(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

impl From<EditError> for AppError {
    fn from(err: EditError) -> Self {
        match err {
            EditError::Invalid(_) => AppError::Invalid(err.to_string()),
            EditError::NotFound(m) => AppError::NotFound(m),
            EditError::Conflict(_) => AppError::Conflict(err.to_string()),
            EditError::Io(e) => AppError::Io(e.to_string()),
        }
    }
}

type EditResult<T> = Result<T, EditError>;

/// An agent's files, for the Agent tab.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AgentFiles {
    pub id: String,
    /// The agent's folder, with the home folder as `~`.
    pub display_dir: String,
    /// `agent.json` as the form edits it; `None` when the form can't
    /// represent it (see `outside`).
    pub def: Option<AgentDef>,
    /// Why the form can't represent `agent.json`: it was edited outside
    /// DevSpace into something that isn't a valid agent.
    pub outside: Option<String>,
    /// `agent.json`, `SKILL.md`, then sub-agents and extra skills by name.
    pub files: Vec<AgentFile>,
    /// What every run of it gets, whatever its files say.
    pub guardrails: Vec<Guardrail>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AgentFile {
    /// Relative to the agent's folder, e.g. `subagents/spec-reviewer.md`.
    pub path: String,
    pub text: String,
    /// Changes whenever the file does; `missing` when it doesn't exist.
    pub version: String,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Guardrail {
    pub label: String,
    pub detail: String,
}

/// One file to write (`text`) or remove (`text: None`), with the version the
/// editor opened (`missing` for a new file).
#[derive(Debug, Clone, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AgentChange {
    pub path: String,
    pub version: String,
    pub text: Option<String>,
}

/// What New agent starts from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum AgentTemplate {
    /// No repository and no ticket: a skill and a report.
    Blank,
    /// A read-only report per ticket, like bug triage.
    Report,
    /// A read-only report on the whole repository, with no ticket: an audit
    /// or a review of the default branch.
    Repository,
    /// Works on a ticket in its own branch of a worktree, committing locally.
    Ticket,
}

/// The folder of agent `id` in the project: the folder of an `agent.json`
/// its `agents` glob matches, whether or not that file parses.
fn agent_dir(project: &Project, manifest: &Manifest, id: &str) -> EditResult<PathBuf> {
    let pattern = manifest
        .agents
        .as_deref()
        .ok_or_else(|| EditError::Invalid(format!("{} has no runner agents.", project.name)))?;
    if !is_slug(id) {
        return Err(EditError::Invalid(format!("`{id}` isn't an agent id.")));
    }
    let root = Path::new(&project.dir);
    let dir = glob::glob(&root.join(pattern).to_string_lossy())
        .map_err(|_| EditError::Invalid(format!("agents: invalid glob `{pattern}`")))?
        .flatten()
        .filter(|p| p.is_file())
        .filter_map(|p| p.parent().map(Path::to_path_buf))
        .find(|d| d.file_name().is_some_and(|n| n == id))
        .ok_or_else(|| EditError::NotFound(format!("agent {id}")))?;
    if fs::symlink_metadata(&dir)?.file_type().is_symlink() {
        return Err(EditError::Invalid(format!(
            "agents/{id} is a symbolic link; DevSpace only edits real folders."
        )));
    }
    Ok(dir)
}

/// Agent `id`'s folder, for deleting it: one its project's `agents` glob
/// matches, a real folder (not a link), inside the project's folder.
pub fn folder(project: &Project, manifest: &Manifest, id: &str) -> EditResult<PathBuf> {
    let dir = agent_dir(project, manifest, id)?;
    let root = Path::new(&project.dir).canonicalize()?;
    if !dir.canonicalize()?.starts_with(&root) || dir.canonicalize()? == root {
        return Err(EditError::Invalid(format!(
            "agents/{id} isn't inside {}'s folder.",
            project.name
        )));
    }
    Ok(dir)
}

/// `agent.json`, `SKILL.md`, `subagents/<slug>.md` or `skills/<slug>.md`.
fn allowed_path(path: &str) -> bool {
    if path == "agent.json" || path == "SKILL.md" {
        return true;
    }
    match path.split_once('/') {
        Some(("subagents" | "skills", name)) => name
            .strip_suffix(".md")
            .is_some_and(|stem| is_slug(stem) && !stem.contains('/')),
        _ => false,
    }
}

fn read_file(dir: &Path, rel: &str) -> EditResult<AgentFile> {
    let path = dir.join(rel);
    let text = match fs::symlink_metadata(&path) {
        Ok(m) if m.file_type().is_symlink() => {
            return Err(EditError::Invalid(format!(
                "{rel} is a symbolic link; DevSpace only edits real files."
            )));
        }
        Ok(m) if m.len() > MAX_FILE => {
            return Err(EditError::Invalid(format!(
                "{rel} is over 1 MB; edit it outside DevSpace."
            )));
        }
        Ok(_) => {
            let mut bytes = Vec::new();
            fs::File::open(&path)?
                .take(MAX_FILE)
                .read_to_end(&mut bytes)?;
            String::from_utf8_lossy(&bytes).into_owned()
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.into()),
    };
    Ok(AgentFile {
        path: rel.to_string(),
        text,
        version: version(&path),
    })
}

/// The `.md` files in `subagents/` or `skills/` with slug names, by name.
fn listed(dir: &Path, sub: &str) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir.join(sub)) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| e.file_name().to_str().map(|n| format!("{sub}/{n}")))
        .filter(|p| allowed_path(p))
        .collect();
    names.sort();
    names
}

/// The full path of one of an agent's own files, for Open and Show in Finder.
pub fn file_path(
    project: &Project,
    manifest: &Manifest,
    id: &str,
    rel: &str,
) -> EditResult<PathBuf> {
    if !allowed_path(rel) {
        return Err(EditError::Invalid(format!(
            "`{rel}` isn't one of the agent's files."
        )));
    }
    let path = agent_dir(project, manifest, id)?.join(rel);
    if !path.is_file() {
        return Err(EditError::NotFound(rel.to_string()));
    }
    Ok(path)
}

pub fn read(project: &Project, manifest: &Manifest, id: &str) -> EditResult<AgentFiles> {
    let dir = agent_dir(project, manifest, id)?;
    let mut paths = vec!["agent.json".to_string(), "SKILL.md".to_string()];
    paths.extend(listed(&dir, "subagents"));
    paths.extend(listed(&dir, "skills"));
    let files = paths
        .iter()
        .map(|p| read_file(&dir, p))
        .collect::<EditResult<Vec<_>>>()?;
    let (def, outside) = match serde_json::from_str::<AgentDef>(&files[0].text) {
        Ok(def) => (Some(def), None),
        Err(e) => (None, Some(e.to_string())),
    };
    let guardrails = guardrails(def.as_ref(), manifest, Path::new(&project.dir));
    Ok(AgentFiles {
        id: id.to_string(),
        display_dir: crate::paths::tilde(&dir),
        def,
        outside,
        files,
        guardrails,
    })
}

/// Checks every change, then writes them: nothing is written unless all of
/// them can be.
pub fn save(
    project: &Project,
    manifest: &Manifest,
    id: &str,
    changes: &[AgentChange],
) -> EditResult<AgentFiles> {
    let dir = agent_dir(project, manifest, id)?;
    for c in changes {
        if !allowed_path(&c.path) {
            return Err(EditError::Invalid(format!(
                "DevSpace only edits agent.json, SKILL.md, subagents/<name>.md and skills/<name>.md, not `{}`.",
                c.path
            )));
        }
        let path = dir.join(&c.path);
        if fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(EditError::Invalid(format!(
                "{} is a symbolic link; DevSpace only edits real files.",
                c.path
            )));
        }
        if version(&path) != c.version {
            return Err(EditError::Conflict(c.path.clone()));
        }
        match &c.text {
            None if c.path == "agent.json" || c.path == "SKILL.md" => {
                return Err(EditError::Invalid(format!(
                    "An agent needs its {}.",
                    c.path
                )));
            }
            Some(t) if t.len() as u64 > MAX_FILE => {
                return Err(EditError::Invalid(format!("{} is over 1 MB.", c.path)));
            }
            Some(t) if c.path == "agent.json" => {
                if let Err(e) = serde_json::from_str::<AgentDef>(t) {
                    return Err(EditError::Invalid(format!("agent.json isn't valid: {e}.")));
                }
            }
            _ => {}
        }
    }
    for c in changes {
        let path = dir.join(&c.path);
        match &c.text {
            Some(text) => {
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent)?;
                }
                write_atomic(&path, text, 0o644)?;
            }
            None => match fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            },
        }
    }
    read(project, manifest, id)
}

/// Makes `agents/<id>/` with an `agent.json` and `SKILL.md` from a template.
pub fn create(
    project: &Project,
    manifest: &Manifest,
    id: &str,
    name: &str,
    template: AgentTemplate,
) -> EditResult<AgentFiles> {
    if manifest.agents.as_deref() != Some(NEW_AGENT_PATTERN) {
        return Err(EditError::Invalid(format!(
            "New agent needs `\"agents\": \"{NEW_AGENT_PATTERN}\"` in {}'s manifest.",
            project.name
        )));
    }
    if !is_slug(id) {
        return Err(EditError::Invalid(
            "Use lowercase letters, digits and dashes for the id, e.g. `release-notes`.".into(),
        ));
    }
    if super::is_reserved_folder(id) {
        return Err(EditError::Invalid(format!(
            "`{id}` is the folder of the tool library or the shared skills: pick another id."
        )));
    }
    let name = name.trim();
    if name.is_empty() || name.contains('\n') {
        return Err(EditError::Invalid("Give the agent a name.".into()));
    }
    let dir = Path::new(&project.dir).join(id);
    if fs::symlink_metadata(&dir).is_ok() {
        return Err(EditError::Invalid(format!(
            "There's already an agent `{id}`."
        )));
    }
    let (def, skill) = template_files(id, name, template);
    fs::create_dir_all(&dir)?;
    write_atomic(&dir.join("SKILL.md"), &skill, 0o644)?;
    // agent.json last: the watcher lists the agent once it exists.
    write_atomic(&dir.join("agent.json"), &def, 0o644)?;
    read(project, manifest, id)
}

/// Checks a new agent's id and name, and returns its folder.
fn new_agent_dir(
    project: &Project,
    manifest: &Manifest,
    id: &str,
    name: &str,
) -> EditResult<PathBuf> {
    if manifest.agents.as_deref() != Some(NEW_AGENT_PATTERN) {
        return Err(EditError::Invalid(format!(
            "New agents need `\"agents\": \"{NEW_AGENT_PATTERN}\"` in {}'s manifest.",
            project.name
        )));
    }
    if !is_slug(id) || super::is_reserved_folder(id) {
        return Err(EditError::Invalid(
            "Use lowercase letters, digits and dashes for the id (and not `tools` or `skills`)."
                .into(),
        ));
    }
    let name = name.trim();
    if name.is_empty() || name.contains('\n') {
        return Err(EditError::Invalid("Give the agent a name.".into()));
    }
    let dir = Path::new(&project.dir).join(id);
    if fs::symlink_metadata(&dir).is_ok() {
        return Err(EditError::Invalid(format!(
            "There's already an agent `{id}`."
        )));
    }
    Ok(dir)
}

/// Duplicate as variant: a copy of an agent's own files (not its `out/`) in
/// a new folder, named `name` and marked as a variant of the original (the
/// original's original, for a variant of a variant).
pub fn duplicate(
    project: &Project,
    manifest: &Manifest,
    source: &str,
    id: &str,
    name: &str,
) -> EditResult<AgentFiles> {
    let dir = new_agent_dir(project, manifest, id, name)?;
    let from = agent_dir(project, manifest, source)?;
    let text = fs::read_to_string(from.join("agent.json"))?;
    let mut def: AgentDef = serde_json::from_str(&text)
        .map_err(|e| EditError::Invalid(format!("{source}'s agent.json can't be read: {e}")))?;
    def.variant_of = Some(def.variant_of.take().unwrap_or_else(|| source.to_string()));
    def.name = name.trim().to_string();
    fs::create_dir_all(&dir)?;
    for sub in ["subagents", "skills"] {
        for rel in listed(&from, sub) {
            fs::create_dir_all(dir.join(sub))?;
            write_atomic(
                &dir.join(&rel),
                &fs::read_to_string(from.join(&rel))?,
                0o644,
            )?;
        }
    }
    write_atomic(
        &dir.join("SKILL.md"),
        &fs::read_to_string(from.join("SKILL.md")).unwrap_or_default(),
        0o644,
    )?;
    let json = serde_json::to_string_pretty(&def).map_err(|e| EditError::Invalid(e.to_string()))?;
    write_atomic(&dir.join("agent.json"), &format!("{json}\n"), 0o644)?;
    read(project, manifest, id)
}

fn template_files(id: &str, name: &str, template: AgentTemplate) -> (String, String) {
    let mut def = serde_json::Map::new();
    def.insert("name".into(), name.into());
    let (description, intro, args, steps, report, rules) = match template {
        AgentTemplate::Blank => {
            def.insert("workspace".into(), "none".into());
            def.insert(
                "context".into(),
                serde_json::json!({ "ticket": false, "images": false }),
            );
            (
                format!("{name}."),
                "Describe what this agent does and what it is given.",
                "`report` (where to write your report)",
                "1. …\n2. …",
                "Write it to the `report` path with the Write tool.",
                "- Use only the tools you are given. If a tool call is refused, carry on without it.",
            )
        }
        AgentTemplate::Report => {
            def.insert("workspace".into(), "readOnly".into());
            def.insert("reportFields".into(), serde_json::json!([]));
            (
                format!(
                    "{name}: reads a ticket and the code, and writes a report. Changes nothing."
                ),
                "You are given a Jira ticket and a read-only worktree of the repository at its default branch (your working directory). You change nothing.",
                "`ticket` (the ticket as Jira's JSON), `images` (a folder of its screenshots, possibly empty), `report` (where to write your report) and `fields` (the fields your report must start with, if any)",
                "1. Read the ticket file, and open every file in the images folder with Read.\n2. Find the code involved with Grep and Glob, and read it.\n3. …",
                "Write it to the `report` path with the Write tool. If `fields` names any, start with one `field: value` line for each, then a blank line. Then:\n\n- `## Summary`: …",
                "- Don't edit, create or delete any file except the report. Don't commit, push or contact anyone.\n- Use only the tools you are given. If a tool call is refused, carry on without it.",
            )
        }
        AgentTemplate::Repository => {
            def.insert("workspace".into(), "readOnly".into());
            def.insert(
                "context".into(),
                serde_json::json!({ "ticket": false, "images": false }),
            );
            def.insert("reportFields".into(), serde_json::json!([]));
            (
                format!("{name}: reads the repository and writes a report. Changes nothing."),
                "You are given a read-only worktree of the repository at its default branch (your working directory), and no ticket. You change nothing.",
                "`report` (where to write your report) and `fields` (the fields your report must start with, if any)",
                "1. Map the repository: its layout, languages, entry points and how it's built, with Glob, Grep and Read.\n2. Look at the parts that matter for this job, and read them closely.\n3. …",
                "Write it to the `report` path with the Write tool. If `fields` names any, start with one `field: value` line for each, then a blank line. Then:\n\n- `## Summary`: …\n- `## Findings`: each with the file and line, what's wrong and why it matters.",
                "- Don't edit, create or delete any file except the report. Don't commit, push or contact anyone.\n- Use only the tools you are given. If a tool call is refused, carry on without it.",
            )
        }
        AgentTemplate::Ticket => {
            def.insert("workspace".into(), "ticket".into());
            def.insert("permissions".into(), "edit".into());
            (
                format!("{name}: works on a ticket in its own branch and commits locally."),
                "You are given a Jira ticket and a worktree of the repository on a branch of its own for this ticket (your working directory).",
                "`ticket` (the ticket as Jira's JSON), `images` (a folder of its screenshots, possibly empty) and `report` (where to write your report)",
                "1. Read the ticket file, and open every file in the images folder with Read.\n2. Find the code involved and make the change.\n3. Run the project's checks with its npm scripts, and fix what fails.\n4. Commit on this branch with a short, plain message. Never push.",
                "Write it to the `report` path with the Write tool:\n\n- `## Summary`: what you changed and why.\n- `## Checks`: what you ran and the result.\n- `## Questions`: anything the team should answer first.",
                "- Work only in your working directory. Commit locally; never push, open a pull request or contact anyone.\n- Use only the tools you are given. If a tool call is refused, carry on without it.",
            )
        }
    };
    def.insert("description".into(), description.clone().into());
    let def = serde_json::to_string_pretty(&serde_json::Value::Object(def)).unwrap_or_default();
    let skill = format!(
        "---\nname: {id}\ndescription: {description}\n---\n\n# {name}\n\n{intro}\n\nThe arguments are: {args}. If the agent has inputs, `inputs` is a JSON file of what the user told you for this run (a file input is `{{\"file\": path, \"name\": its name}}`): read it first.\n\n## Steps\n\n{steps}\n\n## The report\n\n{report}\n\n## Rules\n\n{rules}\n- Write in British English, plainly. Don't mention Claude, Anthropic or AI anywhere in the report.\n- Never copy a secret, token or password into the report, even if you come across one.\n"
    );
    (format!("{def}\n"), skill)
}

/// What the runner gives every run, for the Agent tab's padlocked list.
fn guardrails(def: Option<&AgentDef>, manifest: &Manifest, root: &Path) -> Vec<Guardrail> {
    let g = |label: &str, detail: String| Guardrail {
        label: label.into(),
        detail,
    };
    let deny: Vec<String> = deny_paths(manifest, root)
        .into_iter()
        .map(|p| crate::paths::tilde(Path::new(&p)))
        .collect();
    let edits = def.is_some_and(|d| d.permissions == Permissions::Edit);
    let mut tools: Vec<&str> = READ_ONLY_TOOLS.to_vec();
    if edits {
        tools.extend(EDIT_TOOLS);
    }
    let workspace = match def.map(|d| d.workspace) {
        Some(Workspace::None) => "No repository: it works in a folder of its own.".to_string(),
        Some(Workspace::Ticket) => {
            "A fresh worktree on its own branch, `agent/<id>/<KEY>`, in DevSpace's data folder. It may commit there; nothing is ever pushed.".to_string()
        }
        Some(Workspace::PullRequest) if edits => {
            "A worktree at the pull request's head on its own branch, `agent/<id>/<name>`, in DevSpace's data folder, with the PR, its threads, its checks and its diff read for it (it can read them, not change them). It may commit there; nothing is ever pushed or posted. A publish step pushes its commits to the PR after Continue.".to_string()
        }
        Some(Workspace::PullRequest) => {
            "A detached worktree at the pull request's head, in DevSpace's data folder, with the PR, its threads and its diff read for it (it can read them, not change them). Anything changed in the worktree is reset after the run; nothing is ever pushed or posted.".to_string()
        }
        _ => "A fresh, detached worktree of the default branch, in DevSpace's data folder. Edit and Write in it are denied.".to_string(),
    };
    vec![
        g(
            "Sandbox",
            "Every command runs in Claude Code's sandbox, with no way around it, and reaches only the network it needs.".into(),
        ),
        g("Workspace", workspace),
        g(
            "Secrets",
            format!(
                "DevSpace fetches the ticket itself; the agent never holds a token. It can't read: {}.",
                deny.join(", ")
            ),
        ),
        g(
            "Tools",
            format!(
                "{}; and the git reads among them naming its worktree (`git -C <worktree> log`), by that run's exact path.",
                tools.join(", ")
            ),
        ),
        g("Never allowed", DENIED_TOOLS.join(", ")),
        g(
            "Connectors only",
            "No MCP servers but DevSpace's own read-only connector reads (Jira, GitHub, Figma, Google and the rest), and only those ticked in Settings. DevSpace makes each read with the client's logins; nothing can write, and secret values are masked in what comes back.".into(),
        ),
        g(
            "Custom tools",
            "Only the library's tools ticked under Tools, each allowed by its exact path, never a broader Bash rule. They run in the sandbox like any command: no secrets, writes only to the worktree.".into(),
        ),
        g(
            "Plugins",
            "Only the skills, sub-agents and commands ticked in Plugins, from the pinned version, and the scripts ticked there, each allowed by its exact path in the run's copy with its interpreter. They run in the sandbox like any command; DevSpace never runs them. A plugin's hooks, MCP and LSP servers never load, and nothing in a plugin can lift these guardrails.".into(),
        ),
        g(
            "Sub-agents",
            if def.is_some_and(|d| d.only_named_subagents) {
                format!(
                    "Only its own named sub-agents and its plugins'. Claude Code's ({}) are refused, unless Allow lets one through.",
                    BUILTIN_AGENTS.join(", ")
                )
            } else {
                "Its own named sub-agents, its plugins', and Claude Code's (general-purpose, Explore…). Each runs inside these same guardrails.".into()
            },
        ),
        g(
            "Never publishes",
            "It never pushes, opens pull requests or writes to Jira or GitHub. Reports and commits that mention Claude or AI are flagged.".into(),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (tempfile::TempDir, Project, Manifest) {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("agents");
        fs::create_dir_all(root.join("triage/subagents")).unwrap();
        fs::write(
            root.join("triage/agent.json"),
            r#"{"name":"Triage","reportFields":["size"]}"#,
        )
        .unwrap();
        fs::write(root.join("triage/SKILL.md"), "# Triage\n").unwrap();
        fs::write(
            root.join("triage/subagents/checker.md"),
            "---\nname: checker\n---\n",
        )
        .unwrap();
        fs::write(root.join("triage/subagents/Not A Slug.md"), "x").unwrap();
        fs::write(root.join("triage/notes.txt"), "not listed").unwrap();
        let manifest: Manifest = serde_json::from_value(serde_json::json!({
            "id": "agents", "name": "Agents", "agents": "*/agent.json",
            "configFiles": [{ "path": "../pickup/clients/*.env", "format": "dotenv" }]
        }))
        .unwrap();
        let project = Project {
            id: "agents".into(),
            name: "Agents".into(),
            manifest_path: String::new(),
            display_manifest_path: String::new(),
            dir: root.to_string_lossy().into_owned(),
            display_dir: String::new(),
            workspace_id: 1,
            manifest: Some(manifest.clone()),
            errors: Vec::new(),
            agent_problems: Vec::new(),
            agent_variants: Default::default(),
            clients: Vec::new(),
            client_options: Vec::new(),
        };
        (tmp, project, manifest)
    }

    #[test]
    fn finds_only_a_real_agent_folder_to_delete() {
        let (tmp, project, manifest) = setup();
        let root = Path::new(&project.dir);
        assert_eq!(
            folder(&project, &manifest, "triage").unwrap(),
            root.join("triage")
        );
        assert!(folder(&project, &manifest, "nope").is_err());
        assert!(folder(&project, &manifest, "../agents").is_err());
        // A linked agent folder is never followed out of the project.
        let outside = tmp.path().join("outside/linked");
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("agent.json"), r#"{"name":"L"}"#).unwrap();
        std::os::unix::fs::symlink(&outside, root.join("linked")).unwrap();
        assert!(folder(&project, &manifest, "linked").is_err());
    }

    fn change(files: &AgentFiles, path: &str, text: Option<&str>) -> AgentChange {
        AgentChange {
            path: path.into(),
            version: files
                .files
                .iter()
                .find(|f| f.path == path)
                .map(|f| f.version.clone())
                .unwrap_or_else(|| "missing".into()),
            text: text.map(String::from),
        }
    }

    #[test]
    fn reads_only_the_agents_own_files() {
        let (_tmp, project, manifest) = setup();
        let files = read(&project, &manifest, "triage").unwrap();
        let paths: Vec<_> = files.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, ["agent.json", "SKILL.md", "subagents/checker.md"]);
        assert_eq!(files.def.as_ref().unwrap().report_fields, ["size"]);
        assert!(files.outside.is_none());
        let labels: Vec<_> = files.guardrails.iter().map(|g| g.label.as_str()).collect();
        assert!(labels.contains(&"Sandbox") && labels.contains(&"Never allowed"));
        let secrets = files
            .guardrails
            .iter()
            .find(|g| g.label == "Secrets")
            .unwrap();
        assert!(
            secrets.detail.contains("clients/*.env"),
            "{}",
            secrets.detail
        );
        assert!(matches!(
            read(&project, &manifest, "nope"),
            Err(EditError::NotFound(_))
        ));
        assert!(matches!(
            read(&project, &manifest, "../x"),
            Err(EditError::Invalid(_))
        ));
    }

    #[test]
    fn an_agent_json_the_form_cant_show_is_edited_outside() {
        let (_tmp, project, manifest) = setup();
        let dir = Path::new(&project.dir).join("triage");
        fs::write(dir.join("agent.json"), r#"{"name":"T","colour":"red"}"#).unwrap();
        let files = read(&project, &manifest, "triage").unwrap();
        assert!(files.def.is_none());
        assert!(files.outside.unwrap().contains("colour"));
        assert!(files.files[0].text.contains("colour"));
    }

    #[test]
    fn saves_adds_and_removes_files_after_checking_every_change() {
        let (_tmp, project, manifest) = setup();
        let dir = Path::new(&project.dir).join("triage");
        let files = read(&project, &manifest, "triage").unwrap();

        // One bad change and nothing is written.
        let err = save(
            &project,
            &manifest,
            "triage",
            &[
                change(&files, "SKILL.md", Some("# New\n")),
                change(
                    &files,
                    "agent.json",
                    Some(r#"{"name":"T","maxTurns":"lots"}"#),
                ),
            ],
        )
        .unwrap_err();
        assert!(matches!(err, EditError::Invalid(_)), "{err}");
        assert_eq!(
            fs::read_to_string(dir.join("SKILL.md")).unwrap(),
            "# Triage\n"
        );

        for (path, text) in [
            ("run.sh", Some("rm -rf /")),
            ("../other/SKILL.md", Some("x")),
            ("subagents/../../x.md", Some("x")),
            ("subagents/a/b.md", Some("x")),
            ("tools/x.sh", Some("x")),
            ("tools/a/b.sh", Some("x")),
            ("SKILL.md", None),
        ] {
            assert!(
                save(&project, &manifest, "triage", &[change(&files, path, text)]).is_err(),
                "{path}"
            );
        }

        let saved = save(
            &project,
            &manifest,
            "triage",
            &[
                change(&files, "SKILL.md", Some("# New\n")),
                change(&files, "skills/style.md", Some("# Style\n")),
                change(&files, "subagents/checker.md", None),
            ],
        )
        .unwrap();
        assert_eq!(fs::read_to_string(dir.join("SKILL.md")).unwrap(), "# New\n");
        assert_eq!(
            fs::read_to_string(dir.join("skills/style.md")).unwrap(),
            "# Style\n"
        );
        assert!(!dir.join("subagents/checker.md").exists());
        let paths: Vec<_> = saved.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, ["agent.json", "SKILL.md", "skills/style.md"]);

        // Saving over a file that changed since it was opened is a conflict.
        std::thread::sleep(std::time::Duration::from_millis(10));
        fs::write(dir.join("SKILL.md"), "# Changed elsewhere, longer\n").unwrap();
        let err = save(
            &project,
            &manifest,
            "triage",
            &[change(&saved, "SKILL.md", Some("# Mine\n"))],
        )
        .unwrap_err();
        assert!(matches!(err, EditError::Conflict(_)));
    }

    #[test]
    fn never_writes_through_a_symlink() {
        let (tmp, project, manifest) = setup();
        let dir = Path::new(&project.dir).join("triage");
        let outside = tmp.path().join("outside.md");
        fs::write(&outside, "keep").unwrap();
        fs::create_dir_all(dir.join("skills")).unwrap();
        std::os::unix::fs::symlink(&outside, dir.join("skills/linked.md")).unwrap();
        // A link isn't listed, and isn't written through.
        let listed = read(&project, &manifest, "triage").unwrap();
        assert!(listed.files.iter().all(|f| f.path != "skills/linked.md"));
        let err = save(
            &project,
            &manifest,
            "triage",
            &[AgentChange {
                path: "skills/linked.md".into(),
                version: version(&dir.join("skills/linked.md")),
                text: Some("changed".into()),
            }],
        )
        .unwrap_err();
        assert!(matches!(err, EditError::Invalid(_)));
        assert_eq!(fs::read_to_string(&outside).unwrap(), "keep");
    }

    #[test]
    fn creates_agents_from_templates() {
        let (_tmp, project, manifest) = setup();
        for (id, template) in [
            ("notes", AgentTemplate::Blank),
            ("audit", AgentTemplate::Report),
            ("review", AgentTemplate::Repository),
            ("fixer", AgentTemplate::Ticket),
        ] {
            let files = create(&project, &manifest, id, "Some agent", template).unwrap();
            let def = files.def.expect("the form can show a new agent");
            assert_eq!(def.name, "Some agent");
            assert!(
                files.files[1]
                    .text
                    .starts_with(&format!("---\nname: {id}\n"))
            );
            match template {
                AgentTemplate::Blank => {
                    assert_eq!(def.workspace, Workspace::None);
                    assert!(!def.context.ticket);
                }
                AgentTemplate::Report => {
                    assert_eq!(def.workspace, Workspace::ReadOnly);
                    assert_eq!(def.permissions, Permissions::ReadOnly);
                }
                AgentTemplate::Repository => {
                    assert_eq!(def.workspace, Workspace::ReadOnly);
                    assert_eq!(def.permissions, Permissions::ReadOnly);
                    assert!(!def.context.ticket && !def.context.images);
                    assert!(!files.files[1].text.contains("ticket`"));
                }
                AgentTemplate::Ticket => {
                    assert_eq!(def.workspace, Workspace::Ticket);
                    assert_eq!(def.permissions, Permissions::Edit);
                }
            }
        }
        let (found, errors) = find(Path::new(&project.dir), NEW_AGENT_PATTERN);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(found.len(), 5);

        assert!(create(&project, &manifest, "triage", "Again", AgentTemplate::Blank).is_err());
        assert!(create(&project, &manifest, "Bad Id", "X", AgentTemplate::Blank).is_err());
        assert!(create(&project, &manifest, "x", "  ", AgentTemplate::Blank).is_err());
        let mut other = manifest.clone();
        other.agents = Some("agents/*/agent.json".into());
        assert!(create(&project, &other, "y", "Y", AgentTemplate::Blank).is_err());
    }

    #[test]
    fn duplicates_an_agent_as_a_variant_of_the_original() {
        let (_tmp, project, manifest) = setup();
        let dir = Path::new(&project.dir);
        let v = duplicate(
            &project,
            &manifest,
            "triage",
            "triage-opus",
            "Triage (Opus)",
        )
        .unwrap();
        let def = v.def.unwrap();
        assert_eq!(def.variant_of.as_deref(), Some("triage"));
        assert_eq!(def.name, "Triage (Opus)");
        assert_eq!(
            fs::read_to_string(dir.join("triage-opus/SKILL.md")).unwrap(),
            fs::read_to_string(dir.join("triage/SKILL.md")).unwrap()
        );
        assert!(dir.join("triage-opus/subagents/checker.md").is_file());
        assert!(!dir.join("triage-opus/out").exists());
        // A variant of a variant points at the original.
        let w = duplicate(&project, &manifest, "triage-opus", "triage-b", "B").unwrap();
        assert_eq!(w.def.unwrap().variant_of.as_deref(), Some("triage"));
        assert!(duplicate(&project, &manifest, "triage", "triage-opus", "X").is_err());
        assert!(duplicate(&project, &manifest, "triage", "tools", "X").is_err());
        assert!(duplicate(&project, &manifest, "triage", "skills", "X").is_err());
    }
}
