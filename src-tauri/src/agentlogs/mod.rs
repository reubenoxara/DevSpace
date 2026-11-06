//! Agent logs: Claude Code's `stream-json` log of an agent session (a
//! manifest's `agentLogs`, e.g. code-review's `logs/*.jsonl`), read into the
//! agents it ran, what they handed each other, their model calls and what they
//! were refused. Logs hold client code and ticket text: they're shown in the
//! app and never sent anywhere. Everything here only reads.
//!
//! Each model call's context size is exact, but the logs don't say what it was
//! made of. The breakdown is an estimate: an agent's first call is its
//! instructions and task, and everything added to its conversation after that
//! is counted at [`CHARS_PER_TOKEN`].

pub mod prices;
pub mod sessions;
pub mod view;

use std::collections::{HashMap, HashSet};

use serde_json::Value;

/// Characters per token when estimating what was added to a conversation.
/// Fitted on older real runs and checked on the newest by
/// `tests::real_attribution` (2026-11-04: 2.2 gave a median error of 2.4% on
/// the 10 newest runs).
pub const CHARS_PER_TOKEN: f64 = 2.2;

/// Claude Code's role for a sub-agent spawned without a `subagent_type`.
const DEFAULT_ROLE: &str = "general-purpose";

/// The most of a task or result kept for the view, in bytes.
const TEXT_CAP: usize = 20_000;

/// The most of a tool call's input kept as its summary, in characters.
const SUMMARY_CAP: usize = 160;

#[derive(Debug)]
pub struct Session {
    pub session_id: Option<String>,
    pub claude_code_version: Option<String>,
    /// The first and last timestamps in the log, as Claude Code writes them
    /// (`2026-11-03T10:00:01.000Z`).
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
    /// The main agent first, then sub-agents in the order they were spawned.
    pub agents: Vec<Agent>,
    pub refusals: Vec<Refusal>,
    pub rate_limits: Vec<RateLimit>,
    /// `None` while the session is running, or when it was cut off.
    pub result: Option<SessionResult>,
    /// Lines that weren't JSON, such as a last line still being written.
    pub unreadable_lines: usize,
}

#[derive(Debug, Default)]
pub struct Agent {
    /// The `Agent` tool call that spawned it; `None` for the main agent.
    #[cfg_attr(not(test), allow(dead_code))]
    pub spawned_by: Option<String>,
    /// Index in `Session::agents` of the agent that spawned it, when known.
    pub parent: Option<usize>,
    /// Its `subagent_type`, or `main`.
    pub role: String,
    pub description: Option<String>,
    pub spawned_at: Option<String>,
    /// Characters in the task it was given.
    pub task_chars: usize,
    /// The task's text, cut at [`TEXT_CAP`].
    pub task: Option<String>,
    /// Characters in the result it handed back, once it has.
    pub result_chars: Option<usize>,
    /// The result's text, cut at [`TEXT_CAP`], and when it was handed back.
    pub result: Option<String>,
    pub result_at: Option<String>,
    /// How a background agent ended (`completed`, `failed`, `killed`).
    pub outcome: Option<String>,
    /// Its last line's timestamp.
    pub last_at: Option<String>,
    pub calls: Vec<ModelCall>,
    pub tool_calls: usize,
    pub tools: Vec<ToolCall>,
    /// Characters added to its conversation so far.
    pub added: Added,
}

/// One tool call, from its `tool_use` to its `tool_result`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    /// What it was called on: a file, a command, a pattern; cut at [`SUMMARY_CAP`].
    pub summary: String,
    pub started_at: Option<String>,
    /// `None` until its result arrives.
    pub ended_at: Option<String>,
    pub is_error: bool,
    pub refused: bool,
}

/// Characters added to an agent's conversation, by where they came from.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Added {
    /// Raw tool output.
    pub tool: usize,
    /// Results handed back by sub-agents, and other messages passed in.
    pub data: usize,
    /// The agent's own text and tool calls.
    pub own: usize,
}

#[derive(Debug, Clone)]
pub struct ModelCall {
    pub at: Option<String>,
    /// The model that answered, e.g. `claude-opus-5-5`.
    pub model: Option<String>,
    pub input_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_creation_tokens: u64,
    pub output_tokens: u64,
    /// What had been added to the agent's conversation before this call.
    pub added_before: Added,
}

impl ModelCall {
    /// The call's whole context, cached or not.
    pub fn context(&self) -> u64 {
        self.input_tokens + self.cache_read_tokens + self.cache_creation_tokens
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Refusal {
    pub tool_name: String,
    pub tool_use_id: Option<String>,
    /// The agent that made the call, when the log names it.
    pub agent: Option<usize>,
    /// What the call was given, as far as Allow needs it (its command, path,
    /// pattern or sub-agent type), each cut at [`INPUT_CAP`]; `null` when the
    /// log doesn't have the call.
    pub input: Value,
}

/// The most of a refused call's command or path kept, in bytes.
const INPUT_CAP: usize = 4_000;

/// The fields of a tool call's input a refusal keeps.
const INPUT_FIELDS: &[&str] = &[
    "command",
    "file_path",
    "path",
    "notebook_path",
    "pattern",
    "subagent_type",
    "url",
    "query",
];

/// A tool call's input with only the fields a refusal keeps.
fn refusal_input(input: &Value) -> Value {
    let mut out = serde_json::Map::new();
    for key in INPUT_FIELDS {
        if let Some(v) = input[*key].as_str() {
            out.insert((*key).to_string(), Value::from(cap(v, INPUT_CAP)));
        }
    }
    Value::Object(out)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RateLimit {
    /// `allowed`, `allowed_warning` or `rejected`.
    pub status: Option<String>,
    /// The window, e.g. `five_hour`.
    pub kind: Option<String>,
    /// Unix time the window resets.
    pub resets_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SessionResult {
    pub cost_usd: Option<f64>,
    pub turns: Option<u64>,
    pub duration_ms: Option<u64>,
    pub is_error: bool,
}

/// The estimated make-up of one model call's context, in tokens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Breakdown {
    /// System prompt, skill, agent instructions and tools.
    pub sys: f64,
    pub task: f64,
    pub data: f64,
    pub tool: f64,
    pub own: f64,
    /// The real context minus the estimate; negative when the estimate is high.
    pub unattributed: f64,
}

#[cfg(test)]
impl Breakdown {
    pub fn estimated(&self) -> f64 {
        self.sys + self.task + self.data + self.tool + self.own
    }

    /// How far the estimate is from the real context, as a share of it.
    pub fn error(&self) -> f64 {
        let actual = self.estimated() + self.unattributed;
        if actual > 0.0 {
            self.unattributed.abs() / actual
        } else {
            0.0
        }
    }
}

impl Agent {
    /// The estimated make-up of model call `n`'s context. The first call is
    /// the baseline: instructions plus task.
    pub fn breakdown(&self, n: usize, chars_per_token: f64) -> Option<Breakdown> {
        let first = self.calls.first()?;
        let call = self.calls.get(n)?;
        let base = first.context() as f64;
        let tokens = |now: usize, then: usize| now.saturating_sub(then) as f64 / chars_per_token;
        let (now, then) = (call.added_before, first.added_before);
        let task = (self.task_chars as f64 / chars_per_token).min(base);
        let data = tokens(now.data, then.data);
        let tool = tokens(now.tool, then.tool);
        let own = tokens(now.own, then.own);
        Some(Breakdown {
            sys: base - task,
            task,
            data,
            tool,
            own,
            unattributed: call.context() as f64 - (base + data + tool + own),
        })
    }
}

/// The estimate's error for every model call after an agent's first, across
/// all of a session's agents.
#[cfg(test)]
pub fn estimate_errors(session: &Session, chars_per_token: f64) -> Vec<f64> {
    session
        .agents
        .iter()
        .flat_map(|a| (1..a.calls.len()).filter_map(move |n| a.breakdown(n, chars_per_token)))
        .map(|b| b.error())
        .collect()
}

/// Reads a whole log, or as much of one as has been written. Lines that aren't
/// JSON, and types and fields this doesn't know, are skipped.
impl Session {
    /// Every refused call, once each, as a run keeps them for Allow:
    /// `{tool, input, agent}`, `agent` naming the sub-agent that made it (its
    /// role, e.g. `devspace-agent:research`), absent for the main agent. As
    /// many as [`Session::refusals`], so the run's numbers agree.
    pub fn refused_calls(&self) -> Vec<Value> {
        self.refusals
            .iter()
            .map(|r| {
                let mut call = serde_json::json!({ "tool": r.tool_name, "input": r.input });
                if let Some(a) = r.agent.filter(|a| *a > 0) {
                    call["agent"] = Value::from(self.agents[a].role.clone());
                }
                call
            })
            .collect()
    }
}

pub fn parse(text: &str) -> Session {
    let mut parser = Parser::new();
    for line in text.lines() {
        parser.line(line);
    }
    parser.session
}

struct Parser {
    session: Session,
    /// Sub-agents by the id of the `Agent` call that spawned them.
    agent_by_call: HashMap<String, usize>,
    /// Tool calls by id, as (agent, index in its `tools`).
    tool_by_id: HashMap<String, (usize, usize)>,
    /// Message ids already counted: each content block repeats its usage.
    seen_messages: HashSet<String>,
    seen_refusals: HashSet<String>,
    /// Each tool call's input as a refusal keeps it, by id.
    inputs: HashMap<String, Value>,
}

impl Parser {
    fn new() -> Self {
        let main = Agent {
            role: "main".into(),
            ..Agent::default()
        };
        Parser {
            session: Session {
                session_id: None,
                claude_code_version: None,
                started_at: None,
                ended_at: None,
                agents: vec![main],
                refusals: Vec::new(),
                rate_limits: Vec::new(),
                result: None,
                unreadable_lines: 0,
            },
            agent_by_call: HashMap::new(),
            tool_by_id: HashMap::new(),
            seen_messages: HashSet::new(),
            seen_refusals: HashSet::new(),
            inputs: HashMap::new(),
        }
    }

    fn line(&mut self, line: &str) {
        let line = line.trim();
        if line.is_empty() {
            return;
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            self.session.unreadable_lines += 1;
            return;
        };
        if let Some(at) = v["timestamp"].as_str() {
            if self.session.started_at.is_none() {
                self.session.started_at = Some(at.to_string());
            }
            self.session.ended_at = Some(at.to_string());
        }
        match v["type"].as_str() {
            Some("system") => self.system(&v),
            Some("assistant") => self.assistant(&v),
            Some("user") => self.user(&v),
            Some("rate_limit_event") => {
                let info = &v["rate_limit_info"];
                self.session.rate_limits.push(RateLimit {
                    status: text(&info["status"]),
                    kind: text(&info["rateLimitType"]),
                    resets_at: info["resetsAt"].as_i64(),
                });
            }
            Some("result") => self.result(&v),
            _ => {}
        }
    }

    fn system(&mut self, v: &Value) {
        match v["subtype"].as_str() {
            Some("init") => {
                self.session.session_id = text(&v["session_id"]);
                self.session.claude_code_version = text(&v["claude_code_version"]);
            }
            Some("task_started") => {
                if let Some(call) = v["tool_use_id"].as_str()
                    && !self.agent_by_call.contains_key(call)
                {
                    let n = self.add_agent(call, None, v, chars(&v["prompt"]));
                    self.session.agents[n].task = v["prompt"].as_str().map(|p| cap(p, TEXT_CAP));
                }
            }
            Some("permission_denied") => {
                self.refusal(&v["tool_name"], &v["tool_use_id"], &Value::Null);
            }
            // A background agent's result arrives here, not as a tool result.
            Some("task_notification") => {
                if let Some(&i) = v["tool_use_id"]
                    .as_str()
                    .and_then(|c| self.agent_by_call.get(c))
                {
                    let at = self.session.ended_at.clone();
                    let agent = &mut self.session.agents[i];
                    if let Some(summary) = v["summary"].as_str() {
                        agent.result_chars = Some(summary.len());
                        agent.result = Some(cap(summary, TEXT_CAP));
                    }
                    agent.result_at = at;
                    agent.outcome = text(&v["status"]);
                }
            }
            _ => {}
        }
    }

    fn assistant(&mut self, v: &Value) {
        let i = self.agent_index(v);
        self.touch(i, v);
        let message = &v["message"];
        if let Some(id) = message["id"].as_str()
            && self.seen_messages.insert(id.to_string())
        {
            let usage = &message["usage"];
            let tokens = |key: &str| usage[key].as_u64().unwrap_or(0);
            let call = ModelCall {
                at: text(&v["timestamp"]),
                model: text(&message["model"]),
                input_tokens: tokens("input_tokens"),
                cache_read_tokens: tokens("cache_read_input_tokens"),
                cache_creation_tokens: tokens("cache_creation_input_tokens"),
                output_tokens: tokens("output_tokens"),
                added_before: self.session.agents[i].added,
            };
            // Some lines carry an empty usage; they aren't a model call.
            if call.context() > 0 {
                self.session.agents[i].calls.push(call);
            }
        }
        for block in message["content"].as_array().into_iter().flatten() {
            match block["type"].as_str() {
                Some("text") => self.session.agents[i].added.own += chars(&block["text"]),
                Some("tool_use") => {
                    let input = &block["input"];
                    let name = block["name"].as_str().unwrap_or_default();
                    let agent = &mut self.session.agents[i];
                    agent.added.own += input.to_string().len();
                    agent.tool_calls += 1;
                    if let Some(id) = block["id"].as_str() {
                        self.inputs.insert(id.to_string(), refusal_input(input));
                        agent.tools.push(ToolCall {
                            id: id.to_string(),
                            name: name.to_string(),
                            summary: summarise(name, input),
                            started_at: text(&v["timestamp"]),
                            ended_at: None,
                            is_error: false,
                            refused: false,
                        });
                        self.tool_by_id
                            .insert(id.to_string(), (i, agent.tools.len() - 1));
                    }
                    let spawns = matches!(block["name"].as_str(), Some("Agent" | "Task"));
                    if spawns
                        && let Some(call) = block["id"].as_str()
                        && !self.agent_by_call.contains_key(call)
                    {
                        let at = text(&v["timestamp"]);
                        let n = self.add_agent(call, Some(i), input, chars(&input["prompt"]));
                        self.session.agents[n].spawned_at = at;
                        self.session.agents[n].task =
                            input["prompt"].as_str().map(|p| cap(p, TEXT_CAP));
                    }
                }
                // Earlier turns' thinking isn't kept in the context.
                _ => {}
            }
        }
    }

    fn user(&mut self, v: &Value) {
        let i = self.agent_index(v);
        self.touch(i, v);
        let content = &v["message"]["content"];
        if let Some(s) = content.as_str() {
            self.passed_in(i, s);
            return;
        }
        for block in content.as_array().into_iter().flatten() {
            match block["type"].as_str() {
                Some("text") => self.passed_in(i, block["text"].as_str().unwrap_or_default()),
                Some("tool_result") => {
                    if let Some(t) = denied_agent_type(block) {
                        let input = serde_json::json!({ "subagent_type": t });
                        self.refusal(&Value::from("Agent"), &block["tool_use_id"], &input);
                    }
                    let n = result_chars(&block["content"]);
                    let id = block["tool_use_id"].as_str();
                    if let Some(&(a, t)) = id.and_then(|id| self.tool_by_id.get(id)) {
                        let call = &mut self.session.agents[a].tools[t];
                        call.ended_at = text(&v["timestamp"]);
                        call.is_error = block["is_error"].as_bool().unwrap_or(false);
                    }
                    let sub = id.and_then(|id| self.agent_by_call.get(id)).copied();
                    match sub {
                        Some(sub) if sub != i => {
                            let agent = &mut self.session.agents[sub];
                            // A background agent's real result comes later,
                            // in its task notification.
                            if agent.outcome.is_none() {
                                agent.result_chars = Some(n);
                                agent.result = Some(cap(&result_text(&block["content"]), TEXT_CAP));
                                agent.result_at = text(&v["timestamp"]);
                            }
                            self.session.agents[i].added.data += n;
                        }
                        _ => self.session.agents[i].added.tool += n,
                    }
                }
                _ => {}
            }
        }
    }

    fn result(&mut self, v: &Value) {
        for denial in v["permission_denials"].as_array().into_iter().flatten() {
            let input = refusal_input(&denial["tool_input"]);
            self.refusal(&denial["tool_name"], &denial["tool_use_id"], &input);
        }
        self.session.result = Some(SessionResult {
            cost_usd: v["total_cost_usd"].as_f64(),
            turns: v["num_turns"].as_u64(),
            duration_ms: v["duration_ms"].as_u64(),
            is_error: v["is_error"].as_bool().unwrap_or(false),
        });
    }

    /// The agent a line belongs to: the main agent, or the sub-agent its
    /// `parent_tool_use_id` names.
    fn agent_index(&mut self, v: &Value) -> usize {
        let Some(call) = v["parent_tool_use_id"].as_str() else {
            return 0;
        };
        match self.agent_by_call.get(call) {
            Some(&i) => i,
            // A sub-agent whose spawning call isn't in the log.
            None => self.add_agent(call, None, v, 0),
        }
    }

    /// Notes the time of an agent's latest line.
    fn touch(&mut self, i: usize, v: &Value) {
        if let Some(at) = text(&v["timestamp"]) {
            self.session.agents[i].last_at = Some(at);
        }
    }

    /// Adds a sub-agent from whichever line names it first: its `Agent` call's
    /// input, its `task_started` event, or one of its own lines.
    fn add_agent(
        &mut self,
        call: &str,
        parent: Option<usize>,
        v: &Value,
        task_chars: usize,
    ) -> usize {
        let description = text(&v["description"]).or_else(|| text(&v["task_description"]));
        self.session.agents.push(Agent {
            spawned_by: Some(call.to_string()),
            parent,
            role: text(&v["subagent_type"]).unwrap_or_else(|| DEFAULT_ROLE.into()),
            description,
            task_chars,
            ..Agent::default()
        });
        let i = self.session.agents.len() - 1;
        self.agent_by_call.insert(call.to_string(), i);
        i
    }

    /// Text passed into an agent's conversation: its task before its first
    /// model call, else data handed to it.
    fn passed_in(&mut self, i: usize, passed: &str) {
        let agent = &mut self.session.agents[i];
        if agent.calls.is_empty() {
            // A sub-agent's task is already counted from the call that spawned it.
            if agent.task_chars == 0 {
                agent.task_chars = passed.len();
            }
            if agent.task.is_none() && !passed.is_empty() {
                agent.task = Some(cap(passed, TEXT_CAP));
            }
        } else {
            agent.added.data += passed.len();
        }
    }

    /// Records a refusal once, though the log reports it as it happens and
    /// again in a result (each result lists the denials since the one
    /// before). `input` stands in when the log doesn't have the call.
    fn refusal(&mut self, tool_name: &Value, tool_use_id: &Value, input: &Value) {
        let tool_use_id = text(tool_use_id);
        if let Some(id) = &tool_use_id
            && !self.seen_refusals.insert(id.clone())
        {
            return;
        }
        let call = tool_use_id
            .as_deref()
            .and_then(|id| self.tool_by_id.get(id))
            .copied();
        if let Some((a, t)) = call {
            self.session.agents[a].tools[t].refused = true;
        }
        let kept = tool_use_id.as_ref().and_then(|id| self.inputs.get(id));
        let input = match kept {
            Some(v) if v.as_object().is_some_and(|o| !o.is_empty()) => v.clone(),
            _ if input.as_object().is_some_and(|o| !o.is_empty()) => input.clone(),
            Some(v) => v.clone(),
            None => Value::Null,
        };
        self.session.refusals.push(Refusal {
            tool_name: text(tool_name).unwrap_or_default(),
            tool_use_id,
            agent: call.map(|(a, _)| a),
            input,
        });
    }
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::to_string)
}

fn chars(v: &Value) -> usize {
    v.as_str().map_or(0, str::len)
}

/// A tool result's text: a string, or a list of blocks of which only text
/// counts.
fn result_chars(content: &Value) -> usize {
    match content {
        Value::String(s) => s.len(),
        Value::Array(blocks) => blocks.iter().map(|b| chars(&b["text"])).sum(),
        _ => 0,
    }
}

/// The sub-agent a tool result says a permission rule refused, e.g. `Explore`
/// from "Agent type 'Explore' has been denied by permission rule …". Claude
/// Code reports these as an error result, not as a permission denial.
pub fn denied_agent_type(block: &Value) -> Option<String> {
    if !block["is_error"].as_bool().unwrap_or(false) {
        return None;
    }
    let text = result_text(&block["content"]);
    let rest = text.trim_start().strip_prefix("Agent type '")?;
    let (name, after) = rest.split_once('\'')?;
    after
        .trim_start()
        .starts_with("has been denied by permission rule")
        .then(|| name.to_string())
}

fn result_text(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter_map(|b| b["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// `text` cut to at most `max` bytes, on a character boundary.
fn cap(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &text[..end])
}

/// What a tool call was made on, on one line: the file it read or edited,
/// the command it ran, the pattern it searched for.
pub(crate) fn summarise(name: &str, input: &Value) -> String {
    let field = |key: &str| input[key].as_str().map(str::to_string);
    let summary = match name {
        "Read" | "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => field("file_path"),
        "Bash" => field("command"),
        "Grep" | "Glob" => field("pattern").map(|p| match field("path") {
            Some(path) => format!("{p}  in {path}"),
            None => p,
        }),
        "Agent" | "Task" => field("description"),
        "Skill" => field("skill").or_else(|| field("command")),
        "WebFetch" => field("url"),
        "WebSearch" => field("query"),
        _ => None,
    }
    .or_else(|| {
        input
            .as_object()
            .and_then(|o| o.values().find_map(|v| v.as_str().map(str::to_string)))
    })
    .unwrap_or_default();
    let line = summary.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= SUMMARY_CAP {
        line
    } else {
        format!("{}…", line.chars().take(SUMMARY_CAP).collect::<String>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    const SINGLE: &str = include_str!("../../tests/fixtures/agentlogs/single.jsonl");
    const SUBAGENTS: &str = include_str!("../../tests/fixtures/agentlogs/subagents.jsonl");
    const REFUSALS: &str = include_str!("../../tests/fixtures/agentlogs/refusals.jsonl");
    const CUT_OFF: &str = include_str!("../../tests/fixtures/agentlogs/cut-off.jsonl");
    const SUBAGENT_REFUSALS: &str =
        include_str!("../../tests/fixtures/agentlogs/subagent-refusals.jsonl");

    /// A round ratio for the fixture tests, so their sums are easy to follow.
    const RATIO: f64 = 2.5;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn reads_one_agent_and_counts_each_message_once() {
        let s = parse(SINGLE);
        assert_eq!(s.session_id.as_deref(), Some("s-1"));
        assert_eq!(s.claude_code_version.as_deref(), Some("2.1.0"));
        assert_eq!(s.started_at.as_deref(), Some("2026-11-03T10:00:01.000Z"));
        assert_eq!(s.ended_at.as_deref(), Some("2026-11-03T10:00:03.000Z"));
        assert_eq!(s.agents.len(), 1);
        let main = &s.agents[0];
        assert_eq!(main.role, "main");
        assert_eq!(main.tool_calls, 1);
        // The first message is written as two lines with the same usage.
        assert_eq!(main.calls.len(), 2);
        assert_eq!(main.calls[0].context(), 1000);
        assert_eq!(main.calls[0].output_tokens, 10);
        assert_eq!(
            main.calls[0].at.as_deref(),
            Some("2026-11-03T10:00:01.000Z")
        );
        assert_eq!(main.calls[1].context(), 1300);
        assert_eq!(main.calls[0].added_before, Added::default());
        let read_input = r#"{"file_path":"a.ts"}"#.len();
        assert_eq!(
            main.calls[1].added_before,
            Added {
                tool: 500,
                data: 0,
                own: "Reading the ticket.".len() + read_input,
            }
        );
        let result = s.result.unwrap();
        assert_eq!(result.cost_usd, Some(0.12));
        assert_eq!(result.turns, Some(2));
        assert!(!result.is_error);
    }

    #[test]
    fn estimates_what_a_call_is_made_of() {
        let s = parse(SINGLE);
        let main = &s.agents[0];
        let b = main.breakdown(1, RATIO).unwrap();
        assert!(close(b.sys, 1000.0));
        assert!(close(b.tool, 200.0));
        assert!(close(b.own, (19 + 20) as f64 / RATIO));
        assert!(close(b.estimated() + b.unattributed, 1300.0));
        assert!(close(b.error(), b.unattributed / 1300.0));
        // The first call is the baseline, so it's fully attributed.
        let first = main.breakdown(0, RATIO).unwrap();
        assert!(close(first.unattributed, 0.0));
        assert_eq!(estimate_errors(&s, RATIO), vec![b.error()]);
        assert!(main.breakdown(2, RATIO).is_none());
    }

    #[test]
    fn follows_sub_agents_and_what_they_hand_back() {
        let s = parse(SUBAGENTS);
        assert_eq!(
            s.agents.len(),
            3,
            "task_started doesn't add the agent twice"
        );
        let roles: Vec<_> = s.agents.iter().map(|a| a.role.as_str()).collect();
        assert_eq!(roles, ["main", "general-purpose", "quality-reviewer"]);

        let spec = &s.agents[1];
        assert_eq!(spec.parent, Some(0));
        assert_eq!(spec.spawned_by.as_deref(), Some("agent1"));
        assert_eq!(spec.description.as_deref(), Some("Spec review"));
        assert_eq!(spec.spawned_at.as_deref(), Some("2026-11-03T10:00:01.000Z"));
        assert_eq!(spec.task_chars, 250);
        assert_eq!(spec.result_chars, Some(400));
        assert_eq!(spec.calls.len(), 2);
        let b = spec.breakdown(1, RATIO).unwrap();
        assert!(close(b.task, 100.0));
        assert!(close(b.sys, 1400.0));
        assert!(close(b.tool, 120.0));

        let quality = &s.agents[2];
        assert_eq!(quality.task_chars, 100);
        assert_eq!(quality.result_chars, Some(100));
        assert_eq!(quality.calls.len(), 1);

        let main = &s.agents[0];
        assert_eq!(main.calls.len(), 2);
        assert_eq!(main.calls[1].added_before.data, 500);
        assert_eq!(main.calls[1].added_before.tool, 0);
        assert_eq!(main.tool_calls, 2);
    }

    #[test]
    fn records_refusals_once_and_rate_limits() {
        let s = parse(REFUSALS);
        let tools: Vec<_> = s.refusals.iter().map(|r| r.tool_name.as_str()).collect();
        assert_eq!(tools, ["Bash", "Read"]);
        assert_eq!(
            s.rate_limits,
            [RateLimit {
                status: Some("allowed_warning".into()),
                kind: Some("five_hour".into()),
                resets_at: Some(1_762_200_000),
            }]
        );
    }

    /// A sub-agent's refusals are only in the log as they happen; a result
    /// lists each denial since the result before. Each counts once, with what
    /// it ran and which sub-agent ran it.
    #[test]
    fn keeps_every_refusal_with_its_call_and_sub_agent() {
        let s = parse(SUBAGENT_REFUSALS);
        let calls = s.refused_calls();
        assert_eq!(calls.len(), s.refusals.len());
        assert_eq!(calls.len(), 5, "{calls:#?}");
        let git = r#"git -C "/data/worktrees/audit/acme" log --oneline -5"#;
        assert_eq!(calls[0]["tool"], "Bash");
        assert_eq!(calls[0]["input"]["command"], git);
        assert_eq!(calls[0]["agent"], "devspace-agent:research");
        assert!(
            calls[0]["input"].get("description").is_none(),
            "only what Allow needs"
        );
        assert_eq!(calls[1]["agent"], "devspace-agent:research");
        assert_eq!(
            calls[2]["input"]["command"],
            "node /data/out/.plugins-1/kit/skills/audit/validate.cjs findings.json"
        );
        assert!(calls[2].get("agent").is_none(), "the main agent's");
        assert_eq!(calls[3]["tool"], "Agent");
        assert_eq!(calls[3]["input"]["subagent_type"], "Explore");
        // Only in a result: its input comes from there.
        assert_eq!(calls[4]["tool"], "Read");
        assert_eq!(calls[4]["input"]["file_path"], "/etc/hosts");
        assert!(s.agents[1].tools.iter().all(|t| t.refused));
    }

    /// Claude Code refuses a sub-agent its rules deny with an error result,
    /// not a permission denial, so it's read from the result's text.
    #[test]
    fn a_refused_sub_agent_counts_as_a_refusal() {
        let log = [
            r#"{"type":"assistant","message":{"id":"m1","content":[{"type":"tool_use","id":"t1","name":"Agent","input":{"subagent_type":"Explore","prompt":"x"}}],"usage":{"input_tokens":10,"output_tokens":1}}}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1","is_error":true,"content":"Agent type 'Explore' has been denied by permission rule 'Agent(Explore)' from cliArg."}]}}"#,
        ]
        .join("\n");
        let s = parse(&log);
        let tools: Vec<_> = s.refusals.iter().map(|r| r.tool_name.as_str()).collect();
        assert_eq!(tools, ["Agent"]);
        assert!(s.agents[0].tools[0].refused);

        let block = |is_error: bool, text: &str| serde_json::json!({ "type": "tool_result", "is_error": is_error, "content": [{ "type": "text", "text": text }] });
        let denied = "Agent type 'probe:helper' has been denied by permission rule 'Agent(probe:helper)' from settings.";
        assert_eq!(
            denied_agent_type(&block(true, denied)).as_deref(),
            Some("probe:helper")
        );
        assert!(denied_agent_type(&block(false, denied)).is_none());
        assert!(denied_agent_type(&block(true, "Agent type 'x' not found")).is_none());
    }

    #[test]
    fn reads_a_log_cut_off_mid_run() {
        let s = parse(CUT_OFF);
        assert_eq!(s.unreadable_lines, 1);
        assert!(s.result.is_none());
        assert_eq!(s.agents[0].calls.len(), 1);
        assert_eq!(s.agents[0].added.tool, 200);
    }

    #[test]
    fn skips_what_it_doesnt_know() {
        let s = parse("not json\n\n{\"type\":\"mystery\",\"x\":1}\n{\"type\":\"assistant\"}\n");
        assert_eq!(s.unreadable_lines, 1);
        assert_eq!(s.agents.len(), 1);
        assert!(s.agents[0].calls.is_empty());
    }

    fn median(mut v: Vec<f64>) -> f64 {
        v.sort_by(f64::total_cmp);
        let mid = v.len() / 2;
        if v.len().is_multiple_of(2) {
            (v[mid - 1] + v[mid]) / 2.0
        } else {
            v[mid]
        }
    }

    /// The median of each run's median error.
    fn score(runs: &[Session], chars_per_token: f64) -> f64 {
        median(
            runs.iter()
                .map(|s| median(estimate_errors(s, chars_per_token)))
                .collect(),
        )
    }

    /// Phase 9's gate: is the estimate good enough to show? Checks the 10 most
    /// recent finished runs of the real tools. Prints error figures only, never
    /// log content or file names.
    #[test]
    #[ignore = "reads the real tools' agent logs"]
    fn real_attribution() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../manifests");
        let mut runs = Vec::new();
        for name in ["code-review", "jira-pickup"] {
            let p =
                crate::manifest::scan::load_project(&dir.join(format!("{name}.devspace.json")), 1);
            let Ok(entries) = std::fs::read_dir(Path::new(&p.dir).join("logs")) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                    continue;
                }
                let modified = entry.metadata().unwrap().modified().unwrap();
                let s = parse(&std::fs::read_to_string(&path).unwrap());
                if s.result.is_some() && !estimate_errors(&s, CHARS_PER_TOKEN).is_empty() {
                    runs.push((modified, s));
                }
            }
        }
        runs.sort_by_key(|run| std::cmp::Reverse(run.0));
        let runs: Vec<Session> = runs.into_iter().map(|(_, s)| s).collect();
        assert!(
            runs.len() >= 10,
            "need 10 finished runs, found {}",
            runs.len()
        );
        let (latest, older) = runs.split_at(10);
        println!(
            "{} finished runs with more than one model call; checking the 10 most recent at {CHARS_PER_TOKEN} chars per token",
            runs.len()
        );

        let mut run_errors = Vec::new();
        for (n, s) in latest.iter().enumerate() {
            let errors = estimate_errors(s, CHARS_PER_TOKEN);
            let worst = errors.iter().copied().fold(0.0, f64::max);
            let m = median(errors.clone());
            run_errors.push(m);
            println!(
                "run {:>2}: {} agents, {:>3} calls checked, median error {:>4.1}%, worst call {:>4.1}%",
                n + 1,
                s.agents.len(),
                errors.len(),
                m * 100.0,
                worst * 100.0
            );
        }
        let overall = median(run_errors.clone());
        let worst_run = run_errors.iter().copied().fold(0.0, f64::max);
        let passed = overall <= 0.10 && worst_run <= 0.25;
        println!(
            "median {:.1}% (gate 10%), worst run {:.1}% (gate 25%): {}",
            overall * 100.0,
            worst_run * 100.0,
            if passed { "PASS" } else { "FAIL" }
        );

        // Fitted on the older runs only, as a check that CHARS_PER_TOKEN
        // isn't just fitted to the runs it's judged on.
        if !older.is_empty() {
            let fitted = (15..=40)
                .map(|t| f64::from(t) / 10.0)
                .min_by(|a, b| score(older, *a).total_cmp(&score(older, *b)))
                .unwrap();
            println!(
                "fitted on the {} older runs: {fitted} chars per token, giving {:.1}% on the 10 most recent",
                older.len(),
                score(latest, fitted) * 100.0
            );
        }
    }
}
