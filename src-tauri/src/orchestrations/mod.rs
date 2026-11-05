//! Orchestrations: a runner agent with `orchestrates` in its `agent.json`
//! decides at run time what else should run. It never calls out of its
//! sandbox: it writes request files (`{"kind":"run","tool":"project/tool",
//! "inputs":{…}}` or `{"kind":"ask","question":"…"}`) and ends its session.
//! DevSpace checks each one (the tool must be on its list, the inputs must
//! pass the Run form's checks, a tool that publishes waits for Approve, a
//! question waits for an answer), runs them as normal runs through the
//! queue, and when they're done resumes the orchestrator's session
//! (`claude --resume`) with the results. Runs it starts can't orchestrate
//! (depth one), and past its caps (runs and spend) it waits for the user.
//!
//! `DevSpace __orchestrate <id> --db <path>` drives one, detached like a
//! pipeline's coordinator.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;

use crate::agents::{ORCHESTRATION_ENV, RESUME_MESSAGE_ENV, RESUME_SESSION_ENV};
use crate::manifest::command::{InputValue, RunInputs};
use crate::manifest::types::Tool;
use crate::runs::{Run, RunStatus};

pub const ORCHESTRATE_ARG: &str = "__orchestrate";
/// An orchestration that goes round more often than this has lost its way.
const MAX_ROUNDS: i64 = 10;
/// How much of each report goes back to the orchestrator.
const REPORT_LIMIT: usize = 8 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum OrchestrationStatus {
    Running,
    /// Something waits for the user: an approval, an answer, or the caps.
    Waiting,
    Finished,
    Failed,
    Stopped,
}

impl OrchestrationStatus {
    fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Waiting => "waiting",
            Self::Finished => "finished",
            Self::Failed => "failed",
            Self::Stopped => "stopped",
        }
    }
    fn parse(s: &str) -> Self {
        match s {
            "running" => Self::Running,
            "waiting" => Self::Waiting,
            "finished" => Self::Finished,
            "stopped" => Self::Stopped,
            _ => Self::Failed,
        }
    }
    pub fn is_over(self) -> bool {
        matches!(self, Self::Finished | Self::Failed | Self::Stopped)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ItemKind {
    /// One of the orchestrator's own runs: the first, then one per round.
    Orchestrator,
    Run,
    Ask,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ItemStatus {
    Pending,
    /// A tool that publishes: waits for Approve.
    Approval,
    /// A question: waits for an answer.
    Question,
    /// Past the orchestration's caps: waits for Allow more.
    Cap,
    Running,
    Done,
    Failed,
    /// Not on the orchestrator's list, or its inputs don't pass.
    Refused,
    Answered,
    Declined,
}

impl ItemStatus {
    fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Approval => "approval",
            Self::Question => "question",
            Self::Cap => "cap",
            Self::Running => "running",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Refused => "refused",
            Self::Answered => "answered",
            Self::Declined => "declined",
        }
    }
    fn parse(s: &str) -> Self {
        match s {
            "pending" => Self::Pending,
            "approval" => Self::Approval,
            "question" => Self::Question,
            "cap" => Self::Cap,
            "running" => Self::Running,
            "done" => Self::Done,
            "refused" => Self::Refused,
            "answered" => Self::Answered,
            "declined" => Self::Declined,
            _ => Self::Failed,
        }
    }
    fn settled(self) -> bool {
        matches!(
            self,
            Self::Done | Self::Failed | Self::Refused | Self::Answered | Self::Declined
        )
    }
    fn waits_for_user(self) -> bool {
        matches!(self, Self::Approval | Self::Question | Self::Cap)
    }
}

/// One thing in an orchestration: an orchestrator run, or a request.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub position: u32,
    pub round: u32,
    pub kind: ItemKind,
    /// `project/tool`, for runs.
    pub tool: Option<String>,
    pub inputs: Option<RunInputs>,
    pub why: Option<String>,
    pub question: Option<String>,
    pub status: ItemStatus,
    pub reason: Option<String>,
    pub run_id: Option<String>,
    pub answer: Option<String>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Orchestration {
    pub id: String,
    pub project_id: String,
    pub agent_id: String,
    pub inputs: RunInputs,
    /// The tools it may ask for, as `project/tool`.
    pub tools: Vec<String>,
    pub status: OrchestrationStatus,
    pub reason: Option<String>,
    pub session_id: Option<String>,
    pub max_spawns: u32,
    pub max_cost_usd: f64,
    pub created_at: String,
    pub ended_at: Option<String>,
    pub items: Vec<Item>,
}

impl Orchestration {
    pub fn spawns(&self) -> u32 {
        self.items
            .iter()
            .filter(|i| i.kind == ItemKind::Run && i.run_id.is_some())
            .count() as u32
    }
}

// ---- Storage ----

/// Records a new orchestration with the orchestrator's list of tools and
/// caps as they are now.
pub fn create(
    conn: &Connection,
    project_id: &str,
    agent_id: &str,
    inputs: &RunInputs,
    orchestrates: &crate::agents::Orchestrates,
) -> rusqlite::Result<String> {
    let id = crate::runs::new_id();
    conn.execute(
        "INSERT INTO orchestrations (id, project_id, agent_id, inputs_json, tools_json, status, max_spawns, max_cost)
         VALUES (?1, ?2, ?3, ?4, ?5, 'running', ?6, ?7)",
        params![
            id,
            project_id,
            agent_id,
            serde_json::to_string(inputs).unwrap_or_default(),
            serde_json::to_string(&orchestrates.tools).unwrap_or_default(),
            orchestrates.max_spawns,
            orchestrates.max_cost_usd
        ],
    )?;
    Ok(id)
}

fn items(conn: &Connection, id: &str) -> rusqlite::Result<Vec<Item>> {
    let mut stmt = conn.prepare(
        "SELECT position, round, kind, tool, inputs_json, why, question, status, reason, run_id, answer
         FROM orchestration_items WHERE orchestration_id = ?1 ORDER BY position",
    )?;
    stmt.query_map([id], |r| {
        Ok(Item {
            position: r.get(0)?,
            round: r.get(1)?,
            kind: match r.get::<_, String>(2)?.as_str() {
                "orchestrator" => ItemKind::Orchestrator,
                "ask" => ItemKind::Ask,
                _ => ItemKind::Run,
            },
            tool: r.get(3)?,
            inputs: r
                .get::<_, Option<String>>(4)?
                .and_then(|t| serde_json::from_str(&t).ok()),
            why: r.get(5)?,
            question: r.get(6)?,
            status: ItemStatus::parse(&r.get::<_, String>(7)?),
            reason: r.get(8)?,
            run_id: r.get(9)?,
            answer: r.get(10)?,
        })
    })?
    .collect()
}

pub fn get(conn: &Connection, id: &str) -> rusqlite::Result<Option<Orchestration>> {
    let row = conn
        .query_row(
            "SELECT id, project_id, agent_id, inputs_json, status, reason, session_id, max_spawns,
                    max_cost, created_at, ended_at, tools_json
             FROM orchestrations WHERE id = ?1",
            [id],
            |r| {
                Ok(Orchestration {
                    id: r.get(0)?,
                    project_id: r.get(1)?,
                    agent_id: r.get(2)?,
                    inputs: serde_json::from_str(&r.get::<_, String>(3)?).unwrap_or_default(),
                    tools: serde_json::from_str(&r.get::<_, String>(11)?).unwrap_or_default(),
                    status: OrchestrationStatus::parse(&r.get::<_, String>(4)?),
                    reason: r.get(5)?,
                    session_id: r.get(6)?,
                    max_spawns: r.get(7)?,
                    max_cost_usd: r.get(8)?,
                    created_at: r.get(9)?,
                    ended_at: r.get(10)?,
                    items: vec![],
                })
            },
        )
        .optional()?;
    match row {
        Some(mut o) => {
            o.items = items(conn, &o.id)?;
            Ok(Some(o))
        }
        None => Ok(None),
    }
}

pub fn list(conn: &Connection, limit: u32) -> rusqlite::Result<Vec<Orchestration>> {
    let ids: Vec<String> = {
        let mut stmt = conn
            .prepare("SELECT id FROM orchestrations ORDER BY created_at DESC, id DESC LIMIT ?1")?;
        stmt.query_map([limit], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?
    };
    let mut out = Vec::new();
    for id in ids {
        if let Some(o) = get(conn, &id)? {
            out.push(o);
        }
    }
    Ok(out)
}

pub fn set_status(
    conn: &Connection,
    id: &str,
    status: OrchestrationStatus,
    reason: Option<&str>,
) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE orchestrations SET status = ?2, reason = ?3,
           ended_at = CASE WHEN ?4 THEN COALESCE(ended_at, strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) ELSE NULL END
         WHERE id = ?1",
        params![id, status.as_str(), reason, status.is_over()],
    )?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn add_item(
    conn: &Connection,
    id: &str,
    round: u32,
    kind: ItemKind,
    tool: Option<&str>,
    inputs: Option<&RunInputs>,
    why: Option<&str>,
    question: Option<&str>,
    status: ItemStatus,
    reason: Option<&str>,
) -> rusqlite::Result<u32> {
    let position: u32 = conn.query_row(
        "SELECT COALESCE(MAX(position) + 1, 0) FROM orchestration_items WHERE orchestration_id = ?1",
        [id],
        |r| r.get(0),
    )?;
    conn.execute(
        "INSERT INTO orchestration_items
           (orchestration_id, position, round, kind, tool, inputs_json, why, question, status, reason)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            id,
            position,
            round,
            match kind {
                ItemKind::Orchestrator => "orchestrator",
                ItemKind::Run => "run",
                ItemKind::Ask => "ask",
            },
            tool,
            inputs.map(|i| serde_json::to_string(i).unwrap_or_default()),
            why,
            question,
            status.as_str(),
            reason
        ],
    )?;
    Ok(position)
}

pub fn set_item(
    conn: &Connection,
    id: &str,
    position: u32,
    status: ItemStatus,
    run_id: Option<&str>,
    reason: Option<&str>,
) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE orchestration_items SET status = ?3, run_id = COALESCE(?4, run_id), reason = ?5
         WHERE orchestration_id = ?1 AND position = ?2",
        params![id, position, status.as_str(), run_id, reason],
    )?;
    Ok(())
}

/// The user's answer to a waiting item: Approve, an answer, or Decline.
/// False if it wasn't waiting for that.
pub fn decide(
    conn: &Connection,
    id: &str,
    position: u32,
    approve: bool,
    answer: Option<&str>,
) -> rusqlite::Result<bool> {
    let Some(o) = get(conn, id)? else {
        return Ok(false);
    };
    let Some(item) = o.items.iter().find(|i| i.position == position) else {
        return Ok(false);
    };
    let next = match (item.status, approve, answer) {
        (ItemStatus::Approval, true, _) => ItemStatus::Pending,
        (ItemStatus::Question, true, Some(a)) if !a.trim().is_empty() => ItemStatus::Answered,
        (ItemStatus::Approval | ItemStatus::Question, false, _) => ItemStatus::Declined,
        _ => return Ok(false),
    };
    conn.execute(
        "UPDATE orchestration_items SET status = ?3, answer = ?4, approved = ?5
         WHERE orchestration_id = ?1 AND position = ?2",
        params![
            id,
            position,
            next.as_str(),
            answer.map(str::trim),
            next == ItemStatus::Pending
        ],
    )?;
    set_status(conn, id, OrchestrationStatus::Running, None)?;
    Ok(true)
}

/// Raises the caps by the orchestrator's own amounts again, letting runs
/// held back by them go.
pub fn allow_more(conn: &Connection, id: &str, spawns: u32, cost: f64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE orchestrations SET max_spawns = max_spawns + ?2, max_cost = max_cost + ?3 WHERE id = ?1",
        params![id, spawns, cost],
    )?;
    conn.execute(
        "UPDATE orchestration_items SET status = 'pending', reason = NULL
         WHERE orchestration_id = ?1 AND status = 'cap'",
        [id],
    )?;
    set_status(conn, id, OrchestrationStatus::Running, None)
}

fn approved(conn: &Connection, id: &str, position: u32) -> bool {
    conn.query_row(
        "SELECT approved FROM orchestration_items WHERE orchestration_id = ?1 AND position = ?2",
        params![id, position],
        |r| r.get::<_, bool>(0),
    )
    .unwrap_or(false)
}

// ---- Requests ----

/// A request file as the orchestrator writes it.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RequestFile {
    Run {
        tool: String,
        #[serde(default)]
        inputs: BTreeMap<String, Value>,
        #[serde(default)]
        why: Option<String>,
    },
    Ask {
        question: String,
    },
}

/// A request's inputs typed for its tool: params by name, env inputs by
/// variable. The orchestration's own variables are never taken from it.
pub fn typed_inputs(tool: &Tool, given: &BTreeMap<String, Value>) -> Result<RunInputs, String> {
    let mut out = RunInputs::default();
    for (name, v) in given {
        let into = if tool.params.iter().any(|p| &p.name == name) {
            &mut out.params
        } else if tool.env.iter().any(|p| &p.name == name) && !name.starts_with("DEVSPACE_") {
            &mut out.env
        } else {
            return Err(format!("{} has no input {name}.", tool.name));
        };
        let value = match v {
            Value::Bool(b) => InputValue::Bool(*b),
            Value::Number(n) => InputValue::Number(n.as_f64().unwrap_or_default()),
            Value::String(s) => InputValue::Text(s.clone()),
            Value::Array(a) => InputValue::List(
                a.iter()
                    .map(|x| {
                        x.as_str()
                            .map(String::from)
                            .unwrap_or_else(|| x.to_string())
                    })
                    .collect(),
            ),
            _ => {
                return Err(format!(
                    "{name}: give it text, a number, true/false or a list."
                ));
            }
        };
        into.insert(name.clone(), value);
    }
    Ok(out)
}

/// The requests in an orchestrator run's folder, oldest name first.
fn read_requests(run_dir: &Path) -> Vec<Result<RequestFile, String>> {
    let dir = run_dir.join(crate::agents::run::RUN_REQUESTS);
    let Ok(entries) = fs::read_dir(&dir) else {
        return vec![];
    };
    let mut files: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    files.sort();
    files
        .iter()
        .map(|f| {
            let text = fs::read_to_string(f).map_err(|e| e.to_string())?;
            serde_json::from_str::<RequestFile>(&text)
                .map_err(|e| format!("{}: not a request DevSpace understands ({e}).", f.display()))
        })
        .collect()
}

/// `session.json` from a run's folder: its session id and cost.
fn session_of(run_dir: &Path) -> (Option<String>, Option<f64>) {
    let v: Value = fs::read_to_string(run_dir.join(crate::agents::run::RUN_SESSION))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null);
    (
        v["sessionId"].as_str().map(String::from),
        v["costUsd"].as_f64(),
    )
}

fn run_dir(run: &Run) -> PathBuf {
    Path::new(&run.log_path)
        .parent()
        .unwrap_or(Path::new("."))
        .to_path_buf()
}

// ---- The coordinator ----

/// What the coordinator does outside the orchestration's own records.
pub trait Ops {
    /// A tool by `project/tool`.
    fn tool(&mut self, key: &str) -> Option<(Tool, Vec<String>)>;
    /// Starts a run of `project/tool`.
    fn start(&mut self, key: &str, inputs: RunInputs) -> Result<String, String>;
    fn run(&mut self, run_id: &str) -> Option<Run>;
    /// Where a resume message is written.
    fn message_file(&mut self, id: &str, round: u32) -> PathBuf;
    fn notify_waiting(&mut self, o: &Orchestration, what: &str);
}

/// Spend so far: the orchestrator's sessions and the runner agents it started.
pub fn spent(o: &Orchestration, ops: &mut dyn Ops) -> f64 {
    o.items
        .iter()
        .filter_map(|i| i.run_id.as_deref())
        .filter_map(|r| ops.run(r))
        .filter_map(|r| session_of(&run_dir(&r)).1)
        .sum()
}

/// One pass. Returns whether the coordinator can stop.
pub fn tick(conn: &Connection, id: &str, ops: &mut dyn Ops) -> rusqlite::Result<bool> {
    let Some(o) = get(conn, id)? else {
        return Ok(true);
    };
    if o.status.is_over() {
        return Ok(true);
    }
    let key = format!("{}/{}", o.project_id, o.agent_id);

    // Runs that ended; an orchestrator run that ended brings its requests.
    for item in o.items.iter().filter(|i| i.status == ItemStatus::Running) {
        let Some(run) = item.run_id.as_deref().and_then(|r| ops.run(r)) else {
            set_item(
                conn,
                id,
                item.position,
                ItemStatus::Failed,
                None,
                Some("Its run is gone."),
            )?;
            continue;
        };
        if matches!(run.status, RunStatus::Queued | RunStatus::Running) {
            continue;
        }
        let ok = run.status == RunStatus::Succeeded;
        if item.kind != ItemKind::Orchestrator {
            let (status, reason) = if ok {
                (ItemStatus::Done, None)
            } else {
                (ItemStatus::Failed, Some("Its run didn't succeed."))
            };
            set_item(conn, id, item.position, status, None, reason)?;
            continue;
        }
        if !ok {
            set_item(conn, id, item.position, ItemStatus::Failed, None, None)?;
            set_status(
                conn,
                id,
                OrchestrationStatus::Failed,
                Some("The orchestrator's run failed."),
            )?;
            return Ok(true);
        }
        let dir = run_dir(&run);
        if let (Some(session), _) = session_of(&dir) {
            conn.execute(
                "UPDATE orchestrations SET session_id = ?2 WHERE id = ?1",
                params![id, session],
            )?;
        }
        let tx = conn.unchecked_transaction()?;
        set_item(&tx, id, item.position, ItemStatus::Done, None, None)?;
        for request in read_requests(&dir) {
            match request {
                Err(e) => {
                    add_item(
                        &tx,
                        id,
                        item.round,
                        ItemKind::Run,
                        None,
                        None,
                        None,
                        None,
                        ItemStatus::Refused,
                        Some(&e),
                    )?;
                }
                Ok(RequestFile::Ask { question }) => {
                    add_item(
                        &tx,
                        id,
                        item.round,
                        ItemKind::Ask,
                        None,
                        None,
                        None,
                        Some(&question),
                        ItemStatus::Question,
                        None,
                    )?;
                }
                Ok(RequestFile::Run { tool, inputs, why }) => {
                    let (status, typed, reason) = check(&tool, &inputs, &o.tools, &key, ops);
                    add_item(
                        &tx,
                        id,
                        item.round,
                        ItemKind::Run,
                        Some(&tool),
                        typed.as_ref(),
                        why.as_deref(),
                        None,
                        status,
                        reason.as_deref(),
                    )?;
                }
            }
        }
        tx.commit()?;
    }

    let o = get(conn, id)?.unwrap_or(o);
    let round = o.items.iter().map(|i| i.round).max().unwrap_or(0);
    if o.items.is_empty() {
        // The first round.
        let pos = add_item(
            conn,
            id,
            0,
            ItemKind::Orchestrator,
            Some(&key),
            Some(&o.inputs),
            None,
            None,
            ItemStatus::Pending,
            None,
        )?;
        return start_orchestrator(conn, &o, pos, None, ops);
    }

    // Requests that can go.
    let mut spawns = o.spawns();
    let cost = spent(&o, ops);
    for item in o
        .items
        .iter()
        .filter(|i| i.round == round && i.kind == ItemKind::Run && i.status == ItemStatus::Pending)
    {
        let publishes = item
            .tool
            .as_deref()
            .and_then(|t| ops.tool(t))
            .is_some_and(|(t, _)| t.publishes);
        if publishes && !approved(conn, id, item.position) {
            set_item(
                conn,
                id,
                item.position,
                ItemStatus::Approval,
                None,
                Some("It publishes."),
            )?;
            continue;
        }
        if spawns >= o.max_spawns || cost >= o.max_cost_usd {
            let reason = format!(
                "Past the caps: {spawns} of {} runs, ${cost:.2} of ${:.2}.",
                o.max_spawns, o.max_cost_usd
            );
            set_item(
                conn,
                id,
                item.position,
                ItemStatus::Cap,
                None,
                Some(&reason),
            )?;
            continue;
        }
        let inputs = item.inputs.clone().unwrap_or_default();
        match ops.start(item.tool.as_deref().unwrap_or_default(), inputs) {
            Ok(r) => {
                set_item(conn, id, item.position, ItemStatus::Running, Some(&r), None)?;
                spawns += 1;
            }
            Err(e) => set_item(conn, id, item.position, ItemStatus::Failed, None, Some(&e))?,
        }
    }

    let o = get(conn, id)?.unwrap_or(o);
    let current: Vec<&Item> = o.items.iter().filter(|i| i.round == round).collect();
    if current.iter().any(|i| i.status == ItemStatus::Running) {
        set_status(conn, id, OrchestrationStatus::Running, None)?;
        return Ok(false);
    }
    if let Some(waiting) = current.iter().find(|i| i.status.waits_for_user()) {
        if o.status != OrchestrationStatus::Waiting {
            let what = match waiting.status {
                ItemStatus::Approval => "A run that publishes waits for Approve.",
                ItemStatus::Question => "It asks you something.",
                _ => "It reached its caps.",
            };
            set_status(conn, id, OrchestrationStatus::Waiting, Some(what))?;
            ops.notify_waiting(&o, what);
        }
        return Ok(true);
    }
    // Everything this round is settled. Asked for nothing: it's done.
    let asked: Vec<&&Item> = current
        .iter()
        .filter(|i| i.kind != ItemKind::Orchestrator)
        .collect();
    if asked.is_empty() {
        set_status(conn, id, OrchestrationStatus::Finished, None)?;
        return Ok(true);
    }
    if i64::from(round) + 1 >= MAX_ROUNDS {
        set_status(
            conn,
            id,
            OrchestrationStatus::Failed,
            Some("It went round ten times; stopped there."),
        )?;
        return Ok(true);
    }
    let cost = spent(&o, ops);
    if cost >= o.max_cost_usd {
        let reason = format!(
            "Spent ${cost:.2} of ${:.2}: Allow more to resume it.",
            o.max_cost_usd
        );
        if o.status != OrchestrationStatus::Waiting {
            set_status(conn, id, OrchestrationStatus::Waiting, Some(&reason))?;
            ops.notify_waiting(&o, &reason);
        }
        return Ok(true);
    }
    let message = results(&asked, ops);
    let file = ops.message_file(id, round + 1);
    if let Some(parent) = file.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Err(e) = crate::envfile::write_atomic(&file, &message, 0o600) {
        set_status(
            conn,
            id,
            OrchestrationStatus::Failed,
            Some(&format!("Couldn't write the results: {e}")),
        )?;
        return Ok(true);
    }
    let pos = add_item(
        conn,
        id,
        round + 1,
        ItemKind::Orchestrator,
        Some(&key),
        Some(&o.inputs),
        None,
        None,
        ItemStatus::Pending,
        None,
    )?;
    start_orchestrator(conn, &o, pos, Some(&file), ops)
}

/// Checks a run request: on the list, a tool that exists and doesn't ask
/// questions, and inputs the Run form would accept.
fn check(
    tool: &str,
    inputs: &BTreeMap<String, Value>,
    allowed: &[String],
    own: &str,
    ops: &mut dyn Ops,
) -> (ItemStatus, Option<RunInputs>, Option<String>) {
    let refuse = |r: String| (ItemStatus::Refused, None, Some(r));
    if tool == own {
        return refuse("It can't start itself.".into());
    }
    if !allowed.iter().any(|t| t == tool) {
        return refuse(format!("{tool} isn't on its list of tools."));
    }
    let Some((t, clients)) = ops.tool(tool) else {
        return refuse(format!("There's no tool {tool} now."));
    };
    if t.interactive {
        return refuse(format!("{} asks questions while it runs.", t.name));
    }
    let typed = match typed_inputs(&t, inputs) {
        Ok(i) => i,
        Err(e) => return refuse(e),
    };
    if let Err(errors) = crate::manifest::command::build(&t, &clients, &typed) {
        let text = errors
            .into_iter()
            .map(|(k, v)| format!("{k}: {v}"))
            .collect::<Vec<_>>()
            .join(" ");
        return refuse(text);
    }
    (ItemStatus::Pending, Some(typed), None)
}

/// What the orchestrator is told when it resumes.
fn results(asked: &[&&Item], ops: &mut dyn Ops) -> String {
    let mut m = String::from(
        "DevSpace's results for what you asked for. Write any further requests into the same \
         requests folder as before and end your turn, or write the report and end without \
         requests.\n",
    );
    for item in asked {
        match item.kind {
            ItemKind::Ask => {
                m.push_str(&format!(
                    "\n## You asked: {}\n",
                    item.question.as_deref().unwrap_or_default()
                ));
                match item.status {
                    ItemStatus::Answered => m.push_str(&format!(
                        "The user answered: {}\n",
                        item.answer.as_deref().unwrap_or_default()
                    )),
                    _ => m.push_str("The user declined to answer.\n"),
                }
            }
            _ => {
                m.push_str(&format!(
                    "\n## Run {}\n",
                    item.tool.as_deref().unwrap_or("(unreadable request)")
                ));
                let run = item.run_id.as_deref().and_then(|r| ops.run(r));
                match (item.status, run) {
                    (ItemStatus::Done, Some(r)) => {
                        m.push_str("It succeeded.\n");
                        if let Ok(report) = fs::read_to_string(run_dir(&r).join("report.md")) {
                            let cut: String = report.chars().take(REPORT_LIMIT).collect();
                            m.push_str("Its report:\n\n");
                            m.push_str(&cut);
                            if cut.len() < report.len() {
                                m.push_str("\n(cut short)");
                            }
                            m.push('\n');
                        } else {
                            m.push_str(&format!("Its output is in {}.\n", r.log_path));
                        }
                    }
                    (ItemStatus::Declined, _) => m.push_str("The user declined it.\n"),
                    (ItemStatus::Refused, _) => m.push_str(&format!(
                        "DevSpace refused it: {}\n",
                        item.reason.as_deref().unwrap_or_default()
                    )),
                    (_, r) => m.push_str(&format!(
                        "It failed{}.\n",
                        r.map(|r| format!("; its output is in {}", r.log_path))
                            .unwrap_or_default()
                    )),
                }
            }
        }
    }
    m
}

fn start_orchestrator(
    conn: &Connection,
    o: &Orchestration,
    position: u32,
    message: Option<&Path>,
    ops: &mut dyn Ops,
) -> rusqlite::Result<bool> {
    let mut inputs = o.inputs.clone();
    inputs
        .env
        .insert(ORCHESTRATION_ENV.into(), InputValue::Text(o.id.clone()));
    if let (Some(file), Some(session)) = (message, get(conn, &o.id)?.and_then(|x| x.session_id)) {
        inputs
            .env
            .insert(RESUME_SESSION_ENV.into(), InputValue::Text(session));
        inputs.env.insert(
            RESUME_MESSAGE_ENV.into(),
            InputValue::Text(file.to_string_lossy().into_owned()),
        );
    } else if message.is_some() {
        set_item(
            conn,
            &o.id,
            position,
            ItemStatus::Failed,
            None,
            Some("Its session id wasn't kept."),
        )?;
        set_status(
            conn,
            &o.id,
            OrchestrationStatus::Failed,
            Some("The orchestrator's session can't be resumed."),
        )?;
        return Ok(true);
    }
    match ops.start(&format!("{}/{}", o.project_id, o.agent_id), inputs) {
        Ok(r) => {
            set_item(conn, &o.id, position, ItemStatus::Running, Some(&r), None)?;
            set_status(conn, &o.id, OrchestrationStatus::Running, None)?;
            Ok(false)
        }
        Err(e) => {
            set_item(conn, &o.id, position, ItemStatus::Failed, None, Some(&e))?;
            set_status(conn, &o.id, OrchestrationStatus::Failed, Some(&e))?;
            Ok(true)
        }
    }
}

/// Stops an orchestration: its running runs are stopped, nothing else starts.
pub fn stop(conn: &Connection, o: &Orchestration) -> Result<(), String> {
    set_status(conn, &o.id, OrchestrationStatus::Stopped, None).map_err(|e| e.to_string())?;
    for i in &o.items {
        if i.status == ItemStatus::Running
            && let Some(r) = &i.run_id
        {
            let _ = crate::runs::launch::stop(conn, r);
        }
        if !i.status.settled() {
            set_item(
                conn,
                &o.id,
                i.position,
                ItemStatus::Declined,
                None,
                Some("Stopped."),
            )
            .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

pub fn data_dir(db_path: &Path) -> PathBuf {
    db_path
        .parent()
        .unwrap_or(Path::new("."))
        .join("orchestrations")
}

/// Starts the coordinator detached, with the login-shell environment in memory.
pub fn spawn(
    exe: &Path,
    db_path: &Path,
    id: &str,
    shell_env: &BTreeMap<String, String>,
) -> std::io::Result<u32> {
    use std::os::unix::process::CommandExt;
    let dir = data_dir(db_path);
    fs::create_dir_all(&dir)?;
    let log = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(format!("{id}.log")))?;
    let mut cmd = std::process::Command::new(exe);
    cmd.arg(ORCHESTRATE_ARG)
        .arg(id)
        .arg("--db")
        .arg(db_path)
        .env_clear()
        .envs(shell_env)
        .stdin(std::process::Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);
    // SAFETY: setsid is async-signal-safe and only affects the child.
    unsafe {
        cmd.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = cmd.spawn()?;
    let pid = child.id();
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(pid)
}

struct Live {
    exe: PathBuf,
    db_path: PathBuf,
    runs_dir: PathBuf,
    env: BTreeMap<String, String>,
    conn: Connection,
    projects: Option<Vec<crate::manifest::Project>>,
}

impl Live {
    fn projects(&mut self) -> &[crate::manifest::Project] {
        if self.projects.is_none() {
            let workspaces = crate::workspaces::list(&self.conn).unwrap_or_default();
            self.projects = Some(crate::manifest::scan::scan_all(&workspaces));
        }
        self.projects.as_deref().unwrap_or_default()
    }
    fn find(&mut self, key: &str) -> Option<(crate::manifest::Project, Tool)> {
        let (project, tool) = key.split_once('/')?;
        let p = self
            .projects()
            .iter()
            .find(|p| p.id == project && p.errors.is_empty())?
            .clone();
        let t = p
            .manifest
            .as_ref()?
            .tools
            .iter()
            .find(|t| t.id == tool)?
            .clone();
        Some((p, t))
    }
}

impl Ops for Live {
    fn tool(&mut self, key: &str) -> Option<(Tool, Vec<String>)> {
        self.find(key).map(|(p, t)| (t, p.clients))
    }
    fn start(&mut self, key: &str, inputs: RunInputs) -> Result<String, String> {
        let (project, tool) = self
            .find(key)
            .ok_or_else(|| format!("There's no tool {key} now."))?;
        let setup = crate::runs::launch::RunnerSetup {
            exe: &self.exe,
            db_path: &self.db_path,
            runs_dir: &self.runs_dir,
            shell_env: &self.env,
        };
        crate::runs::launch::start(
            &self.conn,
            &setup,
            &project,
            &tool,
            inputs,
            crate::runs::Trigger::Manual,
            None,
        )
        .map(|r| r.id)
        .map_err(|e| e.to_string())
    }
    fn run(&mut self, run_id: &str) -> Option<Run> {
        crate::runs::get(&self.conn, run_id).ok().flatten()
    }
    fn message_file(&mut self, id: &str, round: u32) -> PathBuf {
        data_dir(&self.db_path)
            .join(id)
            .join(format!("round-{round}.md"))
    }
    fn notify_waiting(&mut self, o: &Orchestration, what: &str) {
        let message = crate::notify::Message {
            run_id: format!("{}{}", crate::notify::ORCHESTRATION_PREFIX, o.id),
            title: format!("{} is waiting", o.agent_id),
            subtitle: Some("Orchestration".into()),
            body: what.to_string(),
            thread: "orchestrations".into(),
        };
        if let Err(e) = crate::notify::send(&message) {
            eprintln!("couldn't send the notification: {e}");
        }
    }
}

/// Entry point for `DevSpace __orchestrate <id> --db <path>`.
pub fn main(args: &[String]) -> i32 {
    let (id, db_path) = match args {
        [id, flag, db] if flag == "--db" => (id.clone(), PathBuf::from(db)),
        _ => {
            eprintln!("usage: DevSpace {ORCHESTRATE_ARG} <orchestration id> --db <path>");
            return 2;
        }
    };
    let exe = match std::env::current_exe() {
        Ok(e) => e,
        Err(e) => {
            eprintln!("can't find the DevSpace binary: {e}");
            return 1;
        }
    };
    let dir = data_dir(&db_path);
    let _ = fs::create_dir_all(&dir);
    let Some(_lock) = crate::pipelines::coordinator::lock(
        &dir.join(format!("{id}.lock")),
        Duration::from_secs(15),
    ) else {
        eprintln!("another coordinator has this orchestration");
        return 0;
    };
    let runs_dir = db_path.parent().unwrap_or(Path::new(".")).join("runs");
    loop {
        let (Ok(conn), Ok(own)) = (crate::db::open(&db_path), crate::db::open(&db_path)) else {
            eprintln!("couldn't open the database");
            return 1;
        };
        let _ = crate::runs::reconcile(&conn);
        let mut live = Live {
            exe: exe.clone(),
            db_path: db_path.clone(),
            runs_dir: runs_dir.clone(),
            env: std::env::vars().collect(),
            conn: own,
            projects: None,
        };
        match tick(&conn, &id, &mut live) {
            Ok(true) => return 0,
            Ok(false) => {}
            Err(e) => {
                eprintln!("{e}");
                return 1;
            }
        }
        drop(live);
        drop(conn);
        std::thread::sleep(Duration::from_secs(3));
    }
}

#[cfg(test)]
mod tests;
