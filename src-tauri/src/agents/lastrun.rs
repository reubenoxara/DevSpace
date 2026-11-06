//! An agent's last run, for its canvas: what each part was used for, from
//! the run's own session log. Only counts and names leave this module, never
//! the log's text.

use std::collections::BTreeMap;

use serde::Serialize;
use specta::Type;

use crate::agentlogs::Session;
use crate::agentlogs::sessions::AgentSession;

/// How often one thing was used in the run, and how often it was refused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Use {
    /// What was used: `tool:Read`, `mcp:jira_issue`, `file:routes.sh` (a
    /// custom tool), `script:kit/skills/audit/check.cjs` (a plugin's script),
    /// `skill:pstack:interrogate`, `subagent:devspace-agent:checker`.
    pub key: String,
    pub calls: u32,
    pub refused: u32,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LastRun {
    /// The session, for a link to its Agent view.
    pub session_id: String,
    pub run_id: Option<String>,
    pub started_at: Option<String>,
    pub finished: bool,
    pub is_error: bool,
    pub cost_usd: Option<f64>,
    pub turns: Option<u32>,
    pub uses: Vec<Use>,
}

/// The custom tool a Bash command ran, by its file name, if it ran one.
fn custom_tool(command: &str) -> Option<String> {
    let after = command.split("/tools/").nth(1)?;
    let file = after
        .split(|c: char| c.is_whitespace() || c == '`' || c == '\'' || c == '"')
        .next()?;
    super::tools::is_tool_file(file).then(|| file.to_string())
}

/// What each tool, read, skill and sub-agent was used for in `session`.
pub fn uses(session: &Session) -> Vec<Use> {
    let mut counts: BTreeMap<String, (u32, u32)> = BTreeMap::new();
    let mut add = |key: String, refused: bool| {
        let e = counts.entry(key).or_default();
        e.0 += 1;
        if refused {
            e.1 += 1;
        }
    };
    for agent in &session.agents {
        for t in &agent.tools {
            let key = if let Some(read) = t.name.strip_prefix("mcp__devspace__") {
                format!("mcp:{read}")
            } else if t.name == "Skill" {
                format!("skill:{}", t.summary)
            } else if t.name == "Agent" || t.name == "Task" {
                // Counted by the sub-agent it spawned, below.
                continue;
            } else {
                format!("tool:{}", t.name)
            };
            if t.name == "Bash"
                && let Some(file) = custom_tool(&t.summary)
            {
                add(format!("file:{file}"), t.refused);
            }
            if t.name == "Bash"
                && let Some((plugin, id)) = super::allow::plugin_script(&t.summary)
            {
                add(format!("script:{plugin}/{id}"), t.refused);
            }
            add(key, t.refused);
        }
    }
    for agent in session.agents.iter().skip(1) {
        add(format!("subagent:{}", agent.role), false);
    }
    counts
        .into_iter()
        .map(|(key, (calls, refused))| Use {
            key,
            calls,
            refused,
        })
        .collect()
}

/// The agent's newest session among the project's, with what it used.
pub fn last_run(
    agent_id: &str,
    sessions: &[AgentSession],
    open: impl Fn(&str) -> Option<std::sync::Arc<Session>>,
) -> Option<LastRun> {
    let prefix = format!("{agent_id}/");
    let latest = sessions.iter().find(|s| s.id.starts_with(&prefix))?;
    let session = open(&latest.id)?;
    Some(LastRun {
        session_id: latest.id.clone(),
        run_id: latest.run_id.clone(),
        started_at: latest.started_at.clone(),
        finished: latest.finished,
        is_error: latest.is_error,
        cost_usd: latest.cost_usd,
        turns: latest.turns,
        uses: uses(&session),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn line(v: serde_json::Value) -> String {
        format!("{v}\n")
    }

    #[test]
    fn counts_what_each_part_was_used_for() {
        let tool = |id: &str, name: &str, input: serde_json::Value, parent: Option<&str>| {
            line(json!({
                "type": "assistant",
                "parent_tool_use_id": parent,
                "timestamp": "2026-11-04T10:00:00.000Z",
                "message": { "id": format!("m-{id}"), "content": [{ "type": "tool_use", "id": id, "name": name, "input": input }], "usage": { "input_tokens": 1 } }
            }))
        };
        let mut log = String::new();
        log += &line(
            json!({ "type": "system", "subtype": "init", "session_id": "s1", "timestamp": "2026-11-04T10:00:00.000Z" }),
        );
        log += &tool("t1", "Read", json!({ "file_path": "src/a.ts" }), None);
        log += &tool("t2", "Read", json!({ "file_path": "src/b.ts" }), None);
        log += &tool(
            "t3",
            "mcp__devspace__jira_issue",
            json!({ "key": "DE-2" }),
            None,
        );
        log += &tool(
            "t4",
            "Bash",
            json!({ "command": "/x/out/.plugin-1/tools/routes.sh src" }),
            None,
        );
        log += &tool("t5", "Bash", json!({ "command": "wc -l a.ts" }), None);
        log += &tool(
            "t6",
            "Skill",
            json!({ "skill": "pstack:interrogate" }),
            None,
        );
        log += &tool(
            "t7",
            "Agent",
            json!({ "description": "Check", "subagent_type": "devspace-agent:checker", "prompt": "check" }),
            None,
        );
        log += &tool("t8", "Grep", json!({ "pattern": "total" }), Some("t7"));
        log += &tool(
            "t9",
            "Bash",
            json!({ "command": "node /x/out/.plugins-3/kit/skills/audit/check.cjs out.json" }),
            None,
        );
        log += &line(json!({
            "type": "result", "is_error": false, "num_turns": 4, "total_cost_usd": 0.3,
            "permission_denials": [{ "tool_name": "Bash", "tool_use_id": "t5", "tool_input": { "command": "wc -l a.ts" } }]
        }));
        let session = crate::agentlogs::parse(&log);
        let uses = uses(&session);
        let get = |k: &str| {
            uses.iter()
                .find(|u| u.key == k)
                .map(|u| (u.calls, u.refused))
        };
        assert_eq!(get("tool:Read"), Some((2, 0)));
        assert_eq!(get("tool:Bash"), Some((3, 1)));
        assert_eq!(get("script:kit/skills/audit/check.cjs"), Some((1, 0)));
        assert_eq!(get("mcp:jira_issue"), Some((1, 0)));
        assert_eq!(get("file:routes.sh"), Some((1, 0)));
        assert_eq!(get("skill:pstack:interrogate"), Some((1, 0)));
        assert_eq!(get("subagent:devspace-agent:checker"), Some((1, 0)));
        assert_eq!(
            get("tool:Grep"),
            Some((1, 0)),
            "a sub-agent's calls count too"
        );
        assert!(get("tool:Agent").is_none());
    }

    #[test]
    fn finds_a_custom_tool_in_a_command() {
        assert_eq!(
            custom_tool("/p/tools/routes.sh src").as_deref(),
            Some("routes.sh")
        );
        assert_eq!(
            custom_tool("'/p/tools/pages.js'").as_deref(),
            Some("pages.js")
        );
        assert!(custom_tool("ls tools/").is_none());
        assert!(custom_tool("cat /p/tools/notes.txt").is_none());
    }

    /// The newest real Bug triage log, as counts by part only:
    /// `cargo test --manifest-path src-tauri/Cargo.toml real_last_run -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real_last_run() {
        let dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../agents/bug-triage/out/logs");
        let newest = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .max()
            .expect("a log");
        let session = crate::agentlogs::parse(&std::fs::read_to_string(newest).unwrap());
        for u in uses(&session) {
            println!("{}: {} calls, {} refused", u.key, u.calls, u.refused);
        }
    }
}
