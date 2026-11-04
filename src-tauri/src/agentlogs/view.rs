//! One agent session as the Agent view draws it: its agents, what they were
//! asked and handed back, their model calls with the estimated make-up of
//! each call's context, and their tool calls. Text from the log (tasks,
//! results, what a tool was called on) has the project's secrets masked
//! before it leaves Rust.

use serde::Serialize;
use specta::Type;

use super::sessions::AgentSession;
use super::{Agent, CHARS_PER_TOKEN, Session, prices};
use crate::runs::redact::Redactor;

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SessionView {
    pub summary: AgentSession,
    pub claude_code_version: Option<String>,
    /// Lines that weren't JSON, such as a last line still being written.
    pub unreadable_lines: u32,
    /// The ratio the breakdown's estimates use.
    pub chars_per_token: f64,
    /// The main agent first, then sub-agents in the order they were spawned.
    pub agents: Vec<AgentView>,
    pub refusals: Vec<RefusalView>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AgentView {
    /// Its index in `agents`.
    pub index: u32,
    /// The agent that spawned it; `None` for the main agent.
    pub parent: Option<u32>,
    /// 0 for the main agent, 1 for the agents it spawned, and so on.
    pub depth: u32,
    /// `main`, or the sub-agent's `subagent_type`.
    pub role: String,
    pub description: Option<String>,
    pub spawned_at: Option<String>,
    /// Its last line's timestamp.
    pub last_at: Option<String>,
    /// When it handed its result back.
    pub result_at: Option<String>,
    /// How a background agent ended (`completed`, `failed`, `killed`).
    pub outcome: Option<String>,
    /// What it was asked, secrets masked.
    pub task: Option<String>,
    /// The task's size in tokens, estimated from its characters.
    pub task_tokens: u32,
    /// What it handed back, secrets masked.
    pub result: Option<String>,
    pub result_tokens: Option<u32>,
    /// Its share of the session's cost, by what its model calls would cost
    /// at their model's prices; `None` until the session reports its cost.
    pub cost_usd: Option<f64>,
    pub calls: Vec<CallView>,
    pub tools: Vec<ToolView>,
}

/// One model call: its exact context and output, and the estimated make-up
/// of the context.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CallView {
    pub at: Option<String>,
    /// Input, cache read and cache creation together.
    pub context: u32,
    pub input: u32,
    pub cache_read: u32,
    pub cache_creation: u32,
    pub output: u32,
    pub breakdown: Option<BreakdownView>,
}

/// Estimated tokens of a call's context by where they came from.
/// `unattributed` is the exact context minus the estimate, and can be negative.
#[derive(Debug, Clone, Copy, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BreakdownView {
    pub sys: f64,
    pub task: f64,
    pub data: f64,
    pub tool: f64,
    pub own: f64,
    pub unattributed: f64,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ToolView {
    pub name: String,
    /// What it was called on, secrets masked.
    pub summary: String,
    pub started_at: Option<String>,
    /// `None` while it's going (or when the log was cut off).
    pub ended_at: Option<String>,
    pub is_error: bool,
    pub refused: bool,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RefusalView {
    pub tool_name: String,
    pub agent: Option<u32>,
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn tokens(n: u64) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn estimate(chars: usize) -> u32 {
    (chars as f64 / CHARS_PER_TOKEN).round() as u32
}

/// The session as the view draws it, with `redactor` masking every text.
pub fn build(summary: AgentSession, s: &Session, redactor: &Redactor) -> SessionView {
    let mask = |t: &Option<String>| t.as_deref().map(|t| redactor.mask_text(t));
    let depth = |mut i: usize| {
        let mut d = 0;
        // Bounded, in case a log names an agent as its own ancestor.
        while let Some(p) = s.agents[i].parent
            && d < s.agents.len()
        {
            i = p;
            d += 1;
        }
        d
    };
    // Each agent's share of the session's reported cost.
    let weights: Vec<f64> = s
        .agents
        .iter()
        .map(|a| a.calls.iter().map(prices::weight).sum())
        .collect();
    let total: f64 = weights.iter().sum();
    let cost = s.result.as_ref().and_then(|r| r.cost_usd);
    let share = |i: usize| match cost {
        Some(cost) if total > 0.0 => Some(cost * weights[i] / total),
        _ => None,
    };
    let agents = s
        .agents
        .iter()
        .enumerate()
        .map(|(i, a)| AgentView {
            index: count(i),
            parent: a.parent.map(count),
            depth: count(depth(i)),
            role: a.role.clone(),
            description: mask(&a.description),
            spawned_at: a.spawned_at.clone(),
            last_at: a.last_at.clone(),
            result_at: a.result_at.clone(),
            outcome: a.outcome.clone(),
            task: mask(&a.task),
            task_tokens: estimate(a.task_chars),
            result: mask(&a.result),
            result_tokens: a.result_chars.map(estimate),
            cost_usd: share(i),
            calls: calls(a),
            tools: a
                .tools
                .iter()
                .map(|t| ToolView {
                    name: t.name.clone(),
                    summary: redactor.mask_text(&t.summary),
                    started_at: t.started_at.clone(),
                    ended_at: t.ended_at.clone(),
                    is_error: t.is_error,
                    refused: t.refused,
                })
                .collect(),
        })
        .collect();
    SessionView {
        summary,
        claude_code_version: s.claude_code_version.clone(),
        unreadable_lines: count(s.unreadable_lines),
        chars_per_token: CHARS_PER_TOKEN,
        agents,
        refusals: s
            .refusals
            .iter()
            .map(|r| RefusalView {
                tool_name: r.tool_name.clone(),
                agent: r.agent.map(count),
            })
            .collect(),
    }
}

fn calls(a: &Agent) -> Vec<CallView> {
    a.calls
        .iter()
        .enumerate()
        .map(|(n, c)| CallView {
            at: c.at.clone(),
            context: tokens(c.context()),
            input: tokens(c.input_tokens),
            cache_read: tokens(c.cache_read_tokens),
            cache_creation: tokens(c.cache_creation_tokens),
            output: tokens(c.output_tokens),
            breakdown: a.breakdown(n, CHARS_PER_TOKEN).map(|b| BreakdownView {
                sys: b.sys,
                task: b.task,
                data: b.data,
                tool: b.tool,
                own: b.own,
                unattributed: b.unattributed,
            }),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agentlogs::parse;

    const SUBAGENTS: &str = include_str!("../../tests/fixtures/agentlogs/subagents.jsonl");
    const BACKGROUND: &str = include_str!("../../tests/fixtures/agentlogs/background.jsonl");

    fn summary() -> AgentSession {
        AgentSession {
            id: "logs/x.jsonl".into(),
            ticket: None,
            repo: None,
            started_at: None,
            ended_at: None,
            run_id: None,
            finished: true,
            is_error: false,
            cost_usd: None,
            turns: None,
            agents: 0,
            model_calls: 0,
            peak_context: 0,
            refusals: 0,
            refused_tools: Vec::new(),
            rate_limited: false,
        }
    }

    #[test]
    fn draws_agents_their_handoffs_and_calls() {
        let s = parse(SUBAGENTS);
        let v = build(summary(), &s, &Redactor::new([]));
        assert_eq!(v.agents.len(), 3);
        let spec = &v.agents[1];
        assert_eq!((spec.parent, spec.depth), (Some(0), 1));
        assert_eq!(spec.task.as_deref().map(str::len), Some(250));
        assert_eq!(spec.result.as_deref().map(str::len), Some(400));
        assert_eq!(spec.result_at.as_deref(), Some("2026-11-03T10:00:08.000Z"));
        assert_eq!(spec.result_tokens, Some(estimate(400)));
        assert_eq!(spec.calls.len(), 2);
        assert!(spec.calls[1].breakdown.is_some());
        assert_eq!(spec.tools.len(), 1);
        assert_eq!(spec.tools[0].name, "Grep");
        assert_eq!(spec.tools[0].summary, "x");
        assert_eq!(
            spec.tools[0].ended_at.as_deref(),
            Some("2026-11-03T10:00:04.000Z")
        );
        assert_eq!(v.agents[0].depth, 0);
        assert_eq!(v.agents[0].tools.len(), 2, "the two Agent calls");
        // The session's $0.98 is split by usage, and adds back up.
        let costs: Vec<f64> = v.agents.iter().map(|a| a.cost_usd.unwrap()).collect();
        assert!((costs.iter().sum::<f64>() - 0.98).abs() < 1e-9);
        assert!(costs.iter().all(|c| *c > 0.0));
    }

    #[test]
    fn takes_a_background_agents_result_from_its_notification() {
        let s = parse(BACKGROUND);
        let v = build(summary(), &s, &Redactor::new([]));
        let helper = &v.agents[1];
        assert_eq!(helper.outcome.as_deref(), Some("completed"));
        assert_eq!(
            helper.result.as_deref(),
            Some("Found two problems in the cart.")
        );
        // Notifications have no timestamp: the latest line's time before it.
        assert_eq!(
            helper.result_at.as_deref(),
            Some("2026-11-03T10:00:04.000Z")
        );
        assert_eq!(helper.last_at.as_deref(), Some("2026-11-03T10:00:04.000Z"));
        assert_eq!(v.agents[0].task.as_deref(), Some("/review-ticket DE-1"));
    }

    #[test]
    fn masks_secrets_in_every_text() {
        let s = parse(BACKGROUND);
        let secret = "sk-test-0123456789";
        let v = build(summary(), &s, &Redactor::new([secret.to_string()]));
        let json = serde_json::to_string(&v).unwrap();
        assert!(!json.contains(secret), "a secret reached the view");
        assert!(json.contains("Bearer ••••"), "the task's secret is masked");
        assert!(
            json.contains("curl -H ••••"),
            "the tool call's secret is masked"
        );
    }

    /// Builds every real code-review and jira-pickup session's view with the
    /// tools' dotenv secrets masked, and checks none of those values is left
    /// in it. Prints counts only, never log content or names.
    #[test]
    #[ignore = "reads the real tools' agent logs and config files"]
    fn real_views_never_expose_secrets() {
        use crate::agentlogs::sessions::{AgentLogs, find, list};
        use std::path::Path;
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../manifests");
        for name in ["code-review", "jira-pickup"] {
            let p =
                crate::manifest::scan::load_project(&dir.join(format!("{name}.devspace.json")), 1);
            let m = p.manifest.clone().unwrap();
            let secrets =
                crate::runs::redact::secrets_from_files(&crate::config::secret_files(&p, &m));
            let redactor = Redactor::new(secrets.clone());
            let logs = AgentLogs::default();
            let started = std::time::Instant::now();
            let (mut views, mut bytes, mut texts) = (0, 0, 0);
            let mut largest = None;
            for summary in list(&logs, &p, &m, &[]) {
                let (summary, session) = find(&logs, &p, &m, &[], &summary.id).unwrap();
                let view = build(summary, &session, &redactor);
                let json = serde_json::to_string(&view).unwrap();
                assert!(
                    !secrets.iter().any(|s| json.contains(s.as_str())),
                    "a secret reached a view"
                );
                views += 1;
                bytes += json.len();
                let shape = (
                    view.agents.len(),
                    view.agents.iter().map(|a| a.calls.len()).sum::<usize>(),
                    view.agents.iter().map(|a| a.tools.len()).sum::<usize>(),
                    json.len() / 1024,
                );
                if largest.is_none_or(|l: (usize, usize, usize, usize)| shape.3 > l.3) {
                    largest = Some(shape);
                }
                texts += view
                    .agents
                    .iter()
                    .filter(|a| a.task.is_some() || a.result.is_some())
                    .count();
            }
            if let Some((agents, calls, tools, kb)) = largest {
                println!(
                    "{name}: the largest view has {agents} agents, {calls} model calls, {tools} tool calls, {kb} KB"
                );
            }
            println!(
                "{name}: {views} views ({texts} agents with a task or result, {} KB in all) built in {:?}, checked against {} secret values",
                bytes / 1024,
                started.elapsed(),
                secrets.len()
            );
        }
    }
}
