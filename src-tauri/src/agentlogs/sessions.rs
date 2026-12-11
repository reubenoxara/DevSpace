//! A project's agent sessions: the files matching its manifest's `agentLogs`,
//! each parsed once and again only when it changes, and matched to the run
//! that wrote it. Sessions started outside DevSpace (a terminal, the review
//! UI) have no run.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::SystemTime;

use regex::Regex;
use serde::Serialize;
use specta::Type;

use super::{Session, parse};
use crate::manifest::scan::Project;
use crate::manifest::types::Manifest;
use crate::outputs::{private_dirs, ticket_key, walk};
use crate::runs::RunWindow;

/// Parsed logs, kept until their file changes.
#[derive(Default)]
pub struct AgentLogs(Mutex<HashMap<PathBuf, Cached>>);

struct Cached {
    len: u64,
    modified: Option<SystemTime>,
    session: Arc<Session>,
}

impl AgentLogs {
    /// The parsed log at `path`, read again only when its size or
    /// modification time has changed. Symlinks are refused.
    pub fn session(&self, path: &Path) -> std::io::Result<Arc<Session>> {
        let meta = std::fs::symlink_metadata(path)?;
        if !meta.is_file() {
            return Err(std::io::Error::other("not a file"));
        }
        let (len, modified) = (meta.len(), meta.modified().ok());
        let mut cache = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(cached) = cache.get(path)
            && cached.len == len
            && cached.modified == modified
        {
            return Ok(cached.session.clone());
        }
        let bytes = std::fs::read(path)?;
        let session = Arc::new(parse(&String::from_utf8_lossy(&bytes)));
        cache.insert(
            path.to_path_buf(),
            Cached {
                len,
                modified,
                session: session.clone(),
            },
        );
        Ok(session)
    }
}

/// One agent session, as the run page and the tool page list it.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AgentSession {
    /// The log's path relative to the project's root, which names it.
    pub id: String,
    /// The ticket key in the log's name, e.g. `DE-3215` or `NOTICKET-154`.
    pub ticket: Option<String>,
    /// The repository in the log's name, before its ticket key
    /// (`acme__shop-DE-3215-…` is `acme/shop`).
    pub repo: Option<String>,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
    /// The DevSpace run that wrote it; `None` for sessions started elsewhere.
    pub run_id: Option<String>,
    /// Whether the log has its closing result: `false` while the session is
    /// going, or when it was cut off.
    pub finished: bool,
    pub is_error: bool,
    pub cost_usd: Option<f64>,
    pub turns: Option<u32>,
    /// The main agent and its sub-agents.
    pub agents: u32,
    pub model_calls: u32,
    /// The largest context any of its model calls had, in tokens.
    pub peak_context: u32,
    pub refusals: u32,
    /// The tool of each refused call, e.g. `Bash`, one entry per refusal.
    pub refused_tools: Vec<String>,
    /// Whether a model call was turned away by a rate limit.
    pub rate_limited: bool,
}

/// The project's agent sessions, newest first.
pub fn list(
    logs: &AgentLogs,
    project: &Project,
    manifest: &Manifest,
    runs: &[RunWindow],
) -> Vec<AgentSession> {
    let Some(pattern) = &manifest.agent_logs else {
        return Vec::new();
    };
    let root = Path::new(&project.dir);
    let (ids, _) = walk(root, pattern, &private_dirs(root, manifest));
    let mut sessions: Vec<AgentSession> = ids
        .into_iter()
        .filter_map(|id| {
            let session = logs.session(&root.join(&id)).ok()?;
            Some(summary(id, &session, runs))
        })
        .collect();
    sessions.sort_by(|a, b| {
        b.started_at
            .cmp(&a.started_at)
            .then_with(|| a.id.cmp(&b.id))
    });
    sessions
}

/// One session by its id, if the project's `agentLogs` lists it: an id from
/// anywhere else is never opened.
pub fn find(
    logs: &AgentLogs,
    project: &Project,
    manifest: &Manifest,
    runs: &[RunWindow],
    id: &str,
) -> Option<(AgentSession, Arc<Session>)> {
    let pattern = manifest.agent_logs.as_ref()?;
    let root = Path::new(&project.dir);
    let (ids, _) = walk(root, pattern, &private_dirs(root, manifest));
    let id = ids.into_iter().find(|i| i == id)?;
    let session = logs.session(&root.join(&id)).ok()?;
    Some((summary(id, &session, runs), session))
}

fn summary(id: String, s: &Session, runs: &[RunWindow]) -> AgentSession {
    let name = id.rsplit('/').next().unwrap_or(&id);
    let ticket = ticket_key(name);
    let mut names: Vec<String> = ticket.iter().cloned().collect();
    names.extend(pr_name(name));
    let run_id = s
        .started_at
        .as_deref()
        .and_then(|at| match_run(at, &names, runs));
    let calls = s.agents.iter().flat_map(|a| &a.calls);
    let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    AgentSession {
        repo: ticket.as_deref().and_then(|t| repo_name(name, t)),
        ticket,
        started_at: s.started_at.clone(),
        ended_at: s.ended_at.clone(),
        run_id,
        finished: s.result.is_some(),
        is_error: s.result.as_ref().is_some_and(|r| r.is_error),
        cost_usd: s.result.as_ref().and_then(|r| r.cost_usd),
        turns: s
            .result
            .as_ref()
            .and_then(|r| r.turns)
            .map(|t| u32::try_from(t).unwrap_or(u32::MAX)),
        agents: count(s.agents.len()),
        model_calls: count(calls.clone().count()),
        peak_context: calls
            .map(|c| u32::try_from(c.context()).unwrap_or(u32::MAX))
            .max()
            .unwrap_or(0),
        refusals: count(s.refusals.len()),
        refused_tools: s.refusals.iter().map(|r| r.tool_name.clone()).collect(),
        rate_limited: s
            .rate_limits
            .iter()
            .any(|r| r.status.as_deref() == Some("rejected")),
        id,
    }
}

/// The repository before the ticket key in a log's name, as `owner/repo`:
/// the tools name logs `<owner>__<repo>-<KEY>-…`.
fn repo_name(name: &str, ticket: &str) -> Option<String> {
    let end = name.find(&format!("-{ticket}"))?;
    let prefix = &name[..end];
    (!prefix.is_empty()).then(|| prefix.replace("__", "/"))
}

/// The PR a log's name points at, as `pr<n>` the way the tools take it
/// (`…-NOTICKET-154-pr154-20261101-2148.jsonl`).
fn pr_name(name: &str) -> Option<String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"-(pr[0-9]+)(?:-|\.)").expect("valid regex"));
    re.captures(name).map(|c| c[1].to_string())
}

/// The run that wrote a session started at `started_at`: one that was going
/// then. When several were, the newest whose inputs name the session's
/// ticket or PR (`names`), else the newest. `runs` is newest first, and its
/// times are in the same format as Claude Code's, so they compare as text.
pub fn match_run(started_at: &str, names: &[String], runs: &[RunWindow]) -> Option<String> {
    let going: Vec<&RunWindow> = runs
        .iter()
        .filter(|r| {
            r.started_at.as_str() <= started_at
                && r.ended_at.as_deref().is_none_or(|end| started_at <= end)
        })
        .collect();
    let text = |r: &RunWindow| r.text.to_lowercase();
    going
        .iter()
        .find(|r| names.iter().any(|n| text(r).contains(&n.to_lowercase())))
        .or(going.first())
        .map(|r| r.id.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(id: &str, started: &str, ended: Option<&str>, text: &str) -> RunWindow {
        RunWindow {
            id: id.into(),
            started_at: format!("2026-11-03T{started}.000Z"),
            ended_at: ended.map(|e| format!("2026-11-03T{e}.000Z")),
            text: text.into(),
        }
    }

    fn at(time: &str) -> String {
        format!("2026-11-03T{time}.000Z")
    }

    #[test]
    fn matches_the_run_that_was_going() {
        let runs = [
            run("later", "11:00:00", Some("11:10:00"), "{}"),
            run("earlier", "10:00:00", Some("10:10:00"), "{}"),
        ];
        assert_eq!(
            match_run(&at("10:05:00"), &[], &runs).as_deref(),
            Some("earlier")
        );
        assert_eq!(match_run(&at("10:30:00"), &[], &runs), None);
        // A run that hasn't ended yet is still going.
        let open = [run("open", "12:00:00", None, "{}")];
        assert_eq!(
            match_run(&at("12:30:00"), &[], &open).as_deref(),
            Some("open")
        );
        assert_eq!(match_run(&at("11:59:59"), &[], &open), None);
    }

    #[test]
    fn prefers_the_run_naming_the_ticket_when_runs_overlap() {
        let runs = [
            run("b", "10:01:00", None, r#"{"params":{"ticket":"DE-1"}}"#),
            run("a", "10:00:00", None, r#"{"params":{"ticket":"pr3610"}}"#),
        ];
        let names = ["DE-3215".to_string(), "pr3610".to_string()];
        assert_eq!(
            match_run(&at("10:02:00"), &names, &runs).as_deref(),
            Some("a")
        );
        // Neither names it: the newest.
        assert_eq!(
            match_run(&at("10:02:00"), &["DE-9".into()], &runs).as_deref(),
            Some("b")
        );
    }

    #[test]
    fn reads_the_pr_from_a_log_name() {
        assert_eq!(
            pr_name("acme__web-DE-3215-pr3610-20261103-1504.jsonl").as_deref(),
            Some("pr3610")
        );
        assert_eq!(
            pr_name("acme__web-DE-3215-pr3610-revise-20261103-1504.jsonl").as_deref(),
            Some("pr3610")
        );
        assert_eq!(pr_name("acme__web-DE-3215-20261103-1504.jsonl"), None);
    }

    #[test]
    fn reads_the_repo_from_a_log_name() {
        let repo = |name: &str, ticket: &str| repo_name(name, ticket);
        assert_eq!(
            repo(
                "acme__shop-web-DE-3215-pr3610-20261103-1504.jsonl",
                "DE-3215"
            )
            .as_deref(),
            Some("acme/shop-web")
        );
        assert_eq!(
            repo(
                "acme__shop-NOTICKET-154-pr154-20261101-2148.jsonl",
                "NOTICKET-154"
            )
            .as_deref(),
            Some("acme/shop")
        );
        assert_eq!(repo("DE-3215-20261103.jsonl", "DE-3215"), None);
    }

    fn project(dir: &Path) -> Project {
        crate::manifest::scan::Project {
            id: "code-review".into(),
            name: "Code review".into(),
            manifest_path: String::new(),
            display_manifest_path: String::new(),
            dir: dir.display().to_string(),
            display_dir: String::new(),
            workspace_id: 1,
            manifest: None,
            errors: Vec::new(),
            agent_problems: Vec::new(),
            agent_variants: Default::default(),
            clients: Vec::new(),
            client_options: Vec::new(),
        }
    }

    fn manifest(agent_logs: Option<&str>) -> Manifest {
        serde_json::from_value(serde_json::json!({
            "id": "code-review",
            "name": "Code review",
            "tools": [],
            "agentLogs": agent_logs,
            "private": ["accounts"],
        }))
        .unwrap()
    }

    const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/agentlogs");

    #[test]
    fn lists_sessions_with_their_runs_and_never_private_folders() {
        let dir = tempfile::tempdir().unwrap();
        let logs_dir = dir.path().join("logs");
        std::fs::create_dir_all(&logs_dir).unwrap();
        std::fs::create_dir_all(dir.path().join("accounts")).unwrap();
        let named = "acme__web-DE-3215-pr3610-20261103-1000.jsonl";
        std::fs::copy(format!("{FIXTURES}/subagents.jsonl"), logs_dir.join(named)).unwrap();
        // The same fixture an hour later, when no run was going.
        let cut_off = std::fs::read_to_string(format!("{FIXTURES}/cut-off.jsonl")).unwrap();
        std::fs::write(
            logs_dir.join("acme__web-NOTICKET-7-pr7-20261103-1100.jsonl"),
            cut_off.replace("2026-11-03T10:", "2026-11-03T11:"),
        )
        .unwrap();
        std::fs::write(logs_dir.join(".claude-settings-1.json"), "{}").unwrap();
        std::fs::copy(
            format!("{FIXTURES}/single.jsonl"),
            dir.path().join("accounts/secret.jsonl"),
        )
        .unwrap();

        let runs = [run(
            "run-1",
            "09:59:00",
            Some("10:05:00"),
            r#"{"params":{"ticket":"DE-3215"}}"#,
        )];
        let logs = AgentLogs::default();
        let p = project(dir.path());
        let sessions = list(&logs, &p, &manifest(Some("**/*.jsonl")), &runs);
        let ids: Vec<_> = sessions.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids.len(), 2, "accounts/ is private: {ids:?}");
        assert!(ids.iter().all(|id| id.starts_with("logs/")));

        let s = sessions
            .iter()
            .find(|s| s.id == format!("logs/{named}"))
            .unwrap();
        assert_eq!(s.ticket.as_deref(), Some("DE-3215"));
        assert_eq!(s.run_id.as_deref(), Some("run-1"));
        assert!(s.finished);
        assert_eq!(s.agents, 3);
        assert_eq!(s.model_calls, 5);
        assert_eq!(s.peak_context, 2300);
        assert_eq!(s.cost_usd, Some(0.98));

        let cut = sessions
            .iter()
            .find(|s| s.id != format!("logs/{named}"))
            .unwrap();
        assert_eq!(cut.ticket.as_deref(), Some("NOTICKET-7"));
        assert!(!cut.finished);
        assert_eq!(cut.run_id, None, "started outside any run");

        assert!(list(&logs, &p, &manifest(None), &runs).is_empty());
    }

    #[test]
    fn rereads_a_log_only_when_it_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.jsonl");
        std::fs::copy(format!("{FIXTURES}/cut-off.jsonl"), &path).unwrap();
        let logs = AgentLogs::default();
        let first = logs.session(&path).unwrap();
        assert!(Arc::ptr_eq(&first, &logs.session(&path).unwrap()));

        std::fs::copy(format!("{FIXTURES}/single.jsonl"), &path).unwrap();
        let second = logs.session(&path).unwrap();
        assert!(!Arc::ptr_eq(&first, &second));
        assert!(second.result.is_some());

        let link = dir.path().join("link.jsonl");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert!(logs.session(&link).is_err(), "symlinks are refused");
    }

    /// Lists code-review's real sessions twice, the second time from the
    /// cache. Prints counts and timings only.
    #[test]
    #[ignore = "reads the real tools' agent logs"]
    fn real_sessions() {
        let dir = crate::paths::tools_manifests()
            .expect("the tools' manifests: set DEVSPACE_TOOLS_MANIFESTS");
        let p = crate::manifest::scan::load_project(&dir.join("code-review.devspace.json"), 1);
        let m = p.manifest.clone().unwrap();
        let logs = AgentLogs::default();
        let started = std::time::Instant::now();
        let sessions = list(&logs, &p, &m, &[]);
        let cold = started.elapsed();
        let started = std::time::Instant::now();
        assert_eq!(list(&logs, &p, &m, &[]), sessions);
        let cached = started.elapsed();
        let count = |f: fn(&AgentSession) -> bool| sessions.iter().filter(|s| f(s)).count();
        println!(
            "code-review: {} sessions ({} finished, {} with a ticket, {} with a repository, {} with sub-agents, {} rate-limited), ${:.2}, listed in {cold:?}, again from the cache in {cached:?}",
            sessions.len(),
            count(|s| s.finished),
            count(|s| s.ticket.is_some()),
            count(|s| s.repo.is_some()),
            count(|s| s.agents > 1),
            count(|s| s.rate_limited),
            sessions.iter().filter_map(|s| s.cost_usd).sum::<f64>(),
        );
    }
}
