//! Pipelines: tools chained into one run. Each step is a whole run of a tool
//! (a script, a hand-written agent or a runner agent); a step starts once the
//! steps it comes after have finished, so steps that don't wait for each
//! other run together. A step's inputs are text with `{inputs.<name>}` (what
//! the pipeline was started with) and `{<step>.<field>}` (an earlier step's
//! output: `status`, `exitCode`, or a field of its report) placeholders.
//!
//! A step can wait on a gate: a condition on an earlier step's field, and a
//! manual Continue. A step whose tool publishes (`publishes` in its manifest)
//! always waits for Continue, whatever the pipeline says, and Continue is
//! only offered on the pipeline run's page.
//!
//! Definitions and pipeline runs live in SQLite; each pipeline run is driven
//! by `DevSpace __pipeline <id> --db <path>` (`coordinator`), detached like
//! runs, so quitting DevSpace doesn't stop it.

pub mod coordinator;

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::manifest::command::{InputValue, RunInputs};
use crate::manifest::types::{ParamType, Tool};

/// A pipeline as the user builds it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PipelineDef {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    /// What the pipeline asks for when it starts, e.g. the client and ticket.
    #[serde(default)]
    pub inputs: Vec<PipelineInput>,
    #[serde(default)]
    pub steps: Vec<Step>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PipelineInput {
    pub name: String,
    pub label: String,
    #[serde(default)]
    pub required: bool,
}

/// One step: a run of one tool.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    /// Lowercase letters, digits and `-`; placeholders name it.
    pub id: String,
    pub project_id: String,
    pub tool_id: String,
    /// The steps that finish before this one starts.
    #[serde(default)]
    pub after: Vec<String>,
    /// Each param's (or env input's) value, by name, as text with placeholders.
    #[serde(default)]
    pub inputs: BTreeMap<String, String>,
    #[serde(default)]
    pub gate: Gate,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Gate {
    /// Waits for Continue on the pipeline run's page.
    #[serde(default)]
    pub manual: bool,
    /// Runs only when an earlier step's field matches.
    #[serde(default)]
    pub condition: Option<Condition>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Condition {
    pub step: String,
    pub field: String,
    pub op: ConditionOp,
    pub value: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ConditionOp {
    Is,
    IsNot,
    Contains,
}

impl Condition {
    /// Whether `got` (the field's value, if it has one) passes. Compared
    /// ignoring case and spaces at the ends.
    pub fn passes(&self, got: Option<&str>) -> bool {
        let norm = |s: &str| s.trim().to_lowercase();
        let want = norm(&self.value);
        match (self.op, got.map(norm)) {
            (ConditionOp::Is, Some(g)) => g == want,
            (ConditionOp::IsNot, Some(g)) => g != want,
            (ConditionOp::IsNot, None) => true,
            (ConditionOp::Contains, Some(g)) => g.contains(&want),
            (_, None) => false,
        }
    }
}

fn valid_step_id(id: &str) -> bool {
    let mut chars = id.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && id.len() <= 40
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn valid_input_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && name.len() <= 40
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// The steps in an order where each comes after the steps it waits for, or
/// the steps on a cycle.
pub fn order(def: &PipelineDef) -> Result<Vec<&Step>, Vec<String>> {
    let mut done: BTreeSet<&str> = BTreeSet::new();
    let mut out = Vec::new();
    while out.len() < def.steps.len() {
        let before = out.len();
        for s in &def.steps {
            if !done.contains(s.id.as_str())
                && s.after
                    .iter()
                    .all(|a| done.contains(a.as_str()) || !def.steps.iter().any(|x| &x.id == a))
            {
                done.insert(&s.id);
                out.push(s);
            }
        }
        if out.len() == before {
            return Err(def
                .steps
                .iter()
                .filter(|s| !done.contains(s.id.as_str()))
                .map(|s| s.id.clone())
                .collect());
        }
    }
    Ok(out)
}

/// Every step `id` waits for, directly or not.
pub fn ancestors<'a>(def: &'a PipelineDef, id: &str) -> BTreeSet<&'a str> {
    let mut seen = BTreeSet::new();
    let mut todo: Vec<&str> = def
        .steps
        .iter()
        .find(|s| s.id == id)
        .map(|s| s.after.iter().map(String::as_str).collect())
        .unwrap_or_default();
    while let Some(next) = todo.pop() {
        if let Some(step) = def.steps.iter().find(|s| s.id == next)
            && seen.insert(step.id.as_str())
        {
            todo.extend(step.after.iter().map(String::as_str));
        }
    }
    seen
}

/// Every step that waits for `id`, directly or not.
pub fn descendants<'a>(def: &'a PipelineDef, id: &str) -> BTreeSet<&'a str> {
    def.steps
        .iter()
        .filter(|s| ancestors(def, &s.id).contains(id))
        .map(|s| s.id.as_str())
        .collect()
}

/// The `{a.b}` placeholders in a text.
pub fn placeholders(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else { break };
        let inner = &after[..close];
        if let Some((a, b)) = inner.split_once('.')
            && !a.is_empty()
            && !b.is_empty()
            && !inner.contains(char::is_whitespace)
        {
            out.push((a.to_string(), b.to_string()));
        }
        rest = &after[close + 1..];
    }
    out
}

/// What's wrong with a pipeline, as `steps.<id>: message` lines. `tool`
/// finds a step's tool among the scanned projects.
pub fn validate(def: &PipelineDef, tool: &dyn Fn(&str, &str) -> Option<Tool>) -> Vec<String> {
    let mut problems = Vec::new();
    if def.name.trim().is_empty() {
        problems.push("name: give the pipeline a name.".to_string());
    }
    let mut names = BTreeSet::new();
    for i in &def.inputs {
        if !valid_input_name(&i.name) {
            problems.push(format!(
                "inputs.{}: name it with lowercase letters, digits and _.",
                i.name
            ));
        } else if !names.insert(i.name.as_str()) {
            problems.push(format!(
                "inputs.{}: there are two inputs with this name.",
                i.name
            ));
        }
    }
    if def.steps.is_empty() {
        problems.push("steps: add a step.".to_string());
    }
    let mut ids = BTreeSet::new();
    for s in &def.steps {
        if !valid_step_id(&s.id) || s.id == "inputs" {
            problems.push(format!(
                "steps.{}: name it with lowercase letters, digits and -, not \"inputs\".",
                s.id
            ));
        } else if !ids.insert(s.id.as_str()) {
            problems.push(format!(
                "steps.{}: there are two steps with this name.",
                s.id
            ));
        }
    }
    if let Err(cycle) = order(def) {
        problems.push(format!(
            "steps: {} wait for each other, so none of them could start.",
            cycle.join(", ")
        ));
    }
    for s in &def.steps {
        let at = format!("steps.{}", s.id);
        for a in &s.after {
            if a == &s.id {
                problems.push(format!("{at}.after: a step can't wait for itself."));
            } else if !ids.contains(a.as_str()) {
                problems.push(format!("{at}.after: there's no step {a}."));
            }
        }
        let before = ancestors(def, &s.id);
        let check_ref = |what: &str, step: &str| -> Option<String> {
            if step == "inputs" {
                return None;
            }
            (!before.contains(step)).then(|| {
                format!("{at}.{what}: {{{step}…}} needs {step} to be among the steps this one comes after.")
            })
        };
        for (name, text) in &s.inputs {
            for (a, b) in placeholders(text) {
                if a == "inputs" && !names.contains(b.as_str()) {
                    problems.push(format!(
                        "{at}.inputs.{name}: the pipeline has no input {b}."
                    ));
                }
                problems.extend(check_ref(&format!("inputs.{name}"), &a));
            }
        }
        if let Some(c) = &s.gate.condition {
            problems.extend(check_ref("gate", &c.step));
        }
        let Some(t) = tool(&s.project_id, &s.tool_id) else {
            problems.push(format!(
                "{at}: there's no tool {} in {} now.",
                s.tool_id, s.project_id
            ));
            continue;
        };
        if t.interactive {
            problems.push(format!(
                "{at}: {} asks questions while it runs, so it can't be a step.",
                t.name
            ));
        }
        for name in s.inputs.keys() {
            if !t.params.iter().chain(&t.env).any(|p| &p.name == name) {
                problems.push(format!(
                    "{at}.inputs.{name}: {} has no input {name}.",
                    t.name
                ));
            }
        }
        for p in t.params.iter().chain(&t.env) {
            let given = s.inputs.get(&p.name).is_some_and(|v| !v.trim().is_empty());
            if p.required && !given && p.default.is_none() {
                problems.push(format!("{at}.inputs.{}: {} needs this.", p.name, t.name));
            }
        }
    }
    problems
}

/// The fields a finished step offers later steps.
pub type Fields = BTreeMap<String, String>;

/// `text` with its placeholders filled in.
pub fn render(
    text: &str,
    inputs: &BTreeMap<String, String>,
    fields: &BTreeMap<String, Fields>,
) -> Result<String, String> {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            out.push_str(&rest[open..]);
            return Ok(out);
        };
        let inner = &after[..close];
        match inner.split_once('.') {
            Some(("inputs", name)) => out.push_str(inputs.get(name).map_or("", String::as_str)),
            Some((step, field)) if !inner.contains(char::is_whitespace) => {
                let value = fields
                    .get(step)
                    .ok_or_else(|| format!("{{{inner}}}: {step} has no output."))?
                    .get(field)
                    .ok_or_else(|| format!("{{{inner}}}: {step} gave no {field}."))?;
                out.push_str(value);
            }
            _ => {
                out.push('{');
                out.push_str(inner);
                out.push('}');
            }
        }
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

/// A step's run inputs: its rendered values, typed for the tool's inputs.
pub fn run_inputs(
    step: &Step,
    tool: &Tool,
    inputs: &BTreeMap<String, String>,
    fields: &BTreeMap<String, Fields>,
) -> Result<RunInputs, String> {
    let mut out = RunInputs::default();
    for (name, text) in &step.inputs {
        let value = render(text, inputs, fields)?;
        let (param, into) = match tool.params.iter().find(|p| &p.name == name) {
            Some(p) => (p, &mut out.params),
            None => match tool.env.iter().find(|p| &p.name == name) {
                Some(p) => (p, &mut out.env),
                None => return Err(format!("{} has no input {name}.", tool.name)),
            },
        };
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        let typed = match param.kind {
            ParamType::Boolean => InputValue::Bool(matches!(
                value.to_lowercase().as_str(),
                "true" | "yes" | "1" | "on"
            )),
            ParamType::Number => InputValue::Number(
                value
                    .parse()
                    .map_err(|_| format!("{name}: {value} isn't a number."))?,
            ),
            _ if param.multiple => InputValue::List(
                value
                    .split([',', ' '])
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .map(String::from)
                    .collect(),
            ),
            _ => InputValue::Text(value.to_string()),
        };
        into.insert(name.clone(), typed);
    }
    Ok(out)
}

/// A step's fields once its run has ended: `status`, `exitCode`, and the
/// fields at the top of its report (runner agents keep one in the run's folder).
pub fn fields_of(run: &crate::runs::Run) -> Fields {
    let mut f = Fields::new();
    f.insert("status".into(), run.status.as_str().to_string());
    if let Some(code) = run.exit_code {
        f.insert("exitCode".into(), code.to_string());
    }
    let report = std::path::Path::new(&run.log_path).with_file_name("report.md");
    if let Ok(text) = std::fs::read_to_string(report) {
        for (k, v) in crate::agents::run::report_fields(&text) {
            f.entry(k).or_insert(v);
        }
    }
    f
}

// ---- Storage ----

/// A saved pipeline.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Pipeline {
    pub id: String,
    pub def: PipelineDef,
    pub created_at: String,
    pub updated_at: String,
}

fn parse_def(text: &str) -> PipelineDef {
    serde_json::from_str(text).unwrap_or(PipelineDef {
        name: "Unreadable pipeline".into(),
        description: None,
        inputs: vec![],
        steps: vec![],
    })
}

pub fn save(conn: &Connection, id: Option<&str>, def: &PipelineDef) -> rusqlite::Result<String> {
    let json = serde_json::to_string(def).unwrap_or_default();
    match id {
        Some(id) => {
            conn.execute(
                "UPDATE pipelines SET definition = ?2, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ?1",
                params![id, json],
            )?;
            Ok(id.to_string())
        }
        None => {
            let id = crate::runs::new_id();
            conn.execute(
                "INSERT INTO pipelines (id, definition) VALUES (?1, ?2)",
                params![id, json],
            )?;
            Ok(id)
        }
    }
}

pub fn get(conn: &Connection, id: &str) -> rusqlite::Result<Option<Pipeline>> {
    conn.query_row(
        "SELECT id, definition, created_at, updated_at FROM pipelines WHERE id = ?1",
        [id],
        |r| {
            Ok(Pipeline {
                id: r.get(0)?,
                def: parse_def(&r.get::<_, String>(1)?),
                created_at: r.get(2)?,
                updated_at: r.get(3)?,
            })
        },
    )
    .optional()
}

pub fn list(conn: &Connection) -> rusqlite::Result<Vec<Pipeline>> {
    let mut stmt = conn.prepare(
        "SELECT id, definition, created_at, updated_at FROM pipelines ORDER BY updated_at DESC",
    )?;
    stmt.query_map([], |r| {
        Ok(Pipeline {
            id: r.get(0)?,
            def: parse_def(&r.get::<_, String>(1)?),
            created_at: r.get(2)?,
            updated_at: r.get(3)?,
        })
    })?
    .collect()
}

/// Deletes a pipeline. Its past runs stay, with the definition they ran.
pub fn delete(conn: &Connection, id: &str) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM pipelines WHERE id = ?1", [id])?;
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum PipelineStatus {
    Running,
    /// Nothing is running; a step waits for Continue.
    Waiting,
    Finished,
    Failed,
    Stopped,
}

impl PipelineStatus {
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
pub enum StepStatus {
    Pending,
    /// Waits for Continue.
    Waiting,
    Running,
    Succeeded,
    Failed,
    /// The user skipped it after it failed; later steps carry on.
    Skipped,
    /// Its condition didn't pass, a step it waits for didn't finish, or the
    /// pipeline was stopped.
    NotRun,
}

impl StepStatus {
    fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Waiting => "waiting",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Skipped => "skipped",
            Self::NotRun => "notRun",
        }
    }
    fn parse(s: &str) -> Self {
        match s {
            "pending" => Self::Pending,
            "waiting" => Self::Waiting,
            "running" => Self::Running,
            "succeeded" => Self::Succeeded,
            "skipped" => Self::Skipped,
            "notRun" => Self::NotRun,
            _ => Self::Failed,
        }
    }
    /// Done, as far as later steps are concerned.
    pub fn lets_others_go(self) -> bool {
        matches!(self, Self::Succeeded | Self::Skipped)
    }
}

/// Where one step of a pipeline run is.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StepState {
    pub step_id: String,
    pub status: StepStatus,
    pub run_id: Option<String>,
    /// Why it failed or didn't run.
    pub reason: Option<String>,
    pub waiting_since: Option<String>,
    /// When the user pressed Continue.
    pub continued_at: Option<String>,
}

/// A pipeline run, with the definition as it was when it started.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PipelineRun {
    pub id: String,
    pub pipeline_id: String,
    pub def: PipelineDef,
    pub inputs: BTreeMap<String, String>,
    pub status: PipelineStatus,
    pub created_at: String,
    pub ended_at: Option<String>,
    /// Shared by the lanes started together, one per value of an input.
    pub batch_id: Option<String>,
    pub steps: Vec<StepState>,
}

/// Records a new pipeline run with every step pending.
pub fn create_run(
    conn: &Connection,
    pipeline_id: &str,
    def: &PipelineDef,
    inputs: &BTreeMap<String, String>,
    batch_id: Option<&str>,
) -> rusqlite::Result<String> {
    let id = crate::runs::new_id();
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "INSERT INTO pipeline_runs (id, pipeline_id, definition, inputs, status, batch_id) VALUES (?1, ?2, ?3, ?4, 'running', ?5)",
        params![
            id,
            pipeline_id,
            serde_json::to_string(def).unwrap_or_default(),
            serde_json::to_string(inputs).unwrap_or_default(),
            batch_id
        ],
    )?;
    for (i, s) in def.steps.iter().enumerate() {
        tx.execute(
            "INSERT INTO pipeline_steps (pipeline_run_id, step_id, position, status) VALUES (?1, ?2, ?3, 'pending')",
            params![id, s.id, i as i64],
        )?;
    }
    tx.commit()?;
    Ok(id)
}

fn steps_of(conn: &Connection, run_id: &str) -> rusqlite::Result<Vec<StepState>> {
    let mut stmt = conn.prepare(
        "SELECT step_id, status, run_id, reason, waiting_since, continued_at
         FROM pipeline_steps WHERE pipeline_run_id = ?1 ORDER BY position",
    )?;
    stmt.query_map([run_id], |r| {
        Ok(StepState {
            step_id: r.get(0)?,
            status: StepStatus::parse(&r.get::<_, String>(1)?),
            run_id: r.get(2)?,
            reason: r.get(3)?,
            waiting_since: r.get(4)?,
            continued_at: r.get(5)?,
        })
    })?
    .collect()
}

pub fn get_run(conn: &Connection, id: &str) -> rusqlite::Result<Option<PipelineRun>> {
    let row = conn
        .query_row(
            "SELECT id, pipeline_id, definition, inputs, status, created_at, ended_at, batch_id
             FROM pipeline_runs WHERE id = ?1",
            [id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, Option<String>>(6)?,
                    r.get::<_, Option<String>>(7)?,
                ))
            },
        )
        .optional()?;
    let Some((id, pipeline_id, def, inputs, status, created_at, ended_at, batch_id)) = row else {
        return Ok(None);
    };
    let steps = steps_of(conn, &id)?;
    Ok(Some(PipelineRun {
        id,
        pipeline_id,
        def: parse_def(&def),
        inputs: serde_json::from_str(&inputs).unwrap_or_default(),
        status: PipelineStatus::parse(&status),
        created_at,
        ended_at,
        batch_id,
        steps,
    }))
}

/// Pipeline runs, newest first: one pipeline's, or all.
pub fn list_runs(
    conn: &Connection,
    pipeline_id: Option<&str>,
    limit: u32,
) -> rusqlite::Result<Vec<PipelineRun>> {
    let ids: Vec<String> = {
        let mut stmt = conn.prepare(
            "SELECT id FROM pipeline_runs WHERE ?1 IS NULL OR pipeline_id = ?1
             ORDER BY created_at DESC, id DESC LIMIT ?2",
        )?;
        stmt.query_map(params![pipeline_id, limit], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?
    };
    let mut out = Vec::new();
    for id in ids {
        if let Some(r) = get_run(conn, &id)? {
            out.push(r);
        }
    }
    Ok(out)
}

/// The lanes started together, oldest first.
pub fn batch(conn: &Connection, batch_id: &str) -> rusqlite::Result<Vec<PipelineRun>> {
    let ids: Vec<String> = {
        let mut stmt = conn
            .prepare("SELECT id FROM pipeline_runs WHERE batch_id = ?1 ORDER BY created_at, id")?;
        stmt.query_map([batch_id], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?
    };
    let mut out = Vec::new();
    for id in ids {
        if let Some(r) = get_run(conn, &id)? {
            out.push(r);
        }
    }
    Ok(out)
}

/// One value per lane: an input's value split at commas and spaces.
pub fn lane_values(value: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for v in value
        .split([',', ' ', '\n'])
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        if !out.iter().any(|o| o == v) {
            out.push(v.to_string());
        }
    }
    out
}

pub fn set_status(conn: &Connection, id: &str, status: PipelineStatus) -> rusqlite::Result<()> {
    let ended = status.is_over();
    conn.execute(
        "UPDATE pipeline_runs SET status = ?2,
           ended_at = CASE WHEN ?3 THEN COALESCE(ended_at, strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) ELSE NULL END
         WHERE id = ?1",
        params![id, status.as_str(), ended],
    )?;
    Ok(())
}

/// Sets a step's status, run and reason; `waiting_since` is set when it
/// starts waiting and kept until it runs.
pub fn set_step(
    conn: &Connection,
    run_id: &str,
    step_id: &str,
    status: StepStatus,
    step_run: Option<&str>,
    reason: Option<&str>,
) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE pipeline_steps SET status = ?3, run_id = ?4, reason = ?5,
           waiting_since = CASE WHEN ?3 = 'waiting' THEN COALESCE(waiting_since, strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) ELSE waiting_since END
         WHERE pipeline_run_id = ?1 AND step_id = ?2",
        params![run_id, step_id, status.as_str(), step_run, reason],
    )?;
    Ok(())
}

/// Records Continue on a waiting step. False if it isn't waiting.
pub fn continue_step(conn: &Connection, run_id: &str, step_id: &str) -> rusqlite::Result<bool> {
    let n = conn.execute(
        "UPDATE pipeline_steps SET continued_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         WHERE pipeline_run_id = ?1 AND step_id = ?2 AND status = 'waiting' AND continued_at IS NULL",
        params![run_id, step_id],
    )?;
    if n > 0 {
        set_status(conn, run_id, PipelineStatus::Running)?;
    }
    Ok(n > 0)
}

/// Puts a failed step back (Retry: pending; Skip: skipped) and the steps
/// after it that didn't run back to pending. False if it hadn't failed.
pub fn reopen_step(
    conn: &Connection,
    run: &PipelineRun,
    step_id: &str,
    skip: bool,
) -> rusqlite::Result<bool> {
    let failed = run
        .steps
        .iter()
        .any(|s| s.step_id == step_id && s.status == StepStatus::Failed);
    if !failed || run.status == PipelineStatus::Stopped {
        return Ok(false);
    }
    let tx = conn.unchecked_transaction()?;
    if skip {
        set_step(
            &tx,
            &run.id,
            step_id,
            StepStatus::Skipped,
            None,
            Some("Skipped after it failed."),
        )?;
    } else {
        tx.execute(
            "UPDATE pipeline_steps SET status = 'pending', run_id = NULL, reason = NULL,
               waiting_since = NULL, continued_at = NULL
             WHERE pipeline_run_id = ?1 AND step_id = ?2",
            params![run.id, step_id],
        )?;
    }
    for later in descendants(&run.def, step_id) {
        tx.execute(
            "UPDATE pipeline_steps SET status = 'pending', reason = NULL
             WHERE pipeline_run_id = ?1 AND step_id = ?2 AND status = 'notRun'",
            params![run.id, later],
        )?;
    }
    set_status(&tx, &run.id, PipelineStatus::Running)?;
    tx.commit()?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::types::{CommandPart, Param, ToolKind};

    pub fn param(name: &str, required: bool) -> Param {
        serde_json::from_value(serde_json::json!({
            "name": name, "type": "string", "required": required
        }))
        .unwrap()
    }

    pub fn tool(id: &str, params: Vec<Param>) -> Tool {
        Tool {
            id: id.into(),
            name: id.to_uppercase(),
            kind: ToolKind::Script,
            description: None,
            command: params
                .iter()
                .map(|p| CommandPart::Arg(format!("{{{}}}", p.name)))
                .collect(),
            cwd: None,
            params,
            env: vec![],
            set_env: BTreeMap::new(),
            interactive: false,
            confirm: None,
            publishes: false,
        }
    }

    pub fn step(id: &str, after: &[&str], inputs: &[(&str, &str)]) -> Step {
        Step {
            id: id.into(),
            project_id: "p".into(),
            tool_id: id.into(),
            after: after.iter().map(|s| s.to_string()).collect(),
            inputs: inputs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            gate: Gate::default(),
        }
    }

    pub fn def(steps: Vec<Step>) -> PipelineDef {
        PipelineDef {
            name: "Bug to draft PR".into(),
            description: None,
            inputs: vec![PipelineInput {
                name: "ticket".into(),
                label: "Ticket".into(),
                required: true,
            }],
            steps,
        }
    }

    #[test]
    fn checks_steps_wiring_and_tools() {
        let tools = |_: &str, id: &str| match id {
            "triage" => Some(tool("triage", vec![param("target", true)])),
            "pickup" => Some(tool("pickup", vec![param("tickets", false)])),
            _ => None,
        };
        let good = def(vec![
            step("triage", &[], &[("target", "{inputs.ticket}")]),
            step("pickup", &["triage"], &[("tickets", "{triage.ticket}")]),
        ]);
        assert_eq!(validate(&good, &tools), Vec::<String>::new());

        let bad = def(vec![
            step("triage", &["pickup"], &[("target", "{inputs.nope}")]),
            step(
                "pickup",
                &["triage"],
                &[("tickets", "{review.size}"), ("x", "1")],
            ),
            step("Review", &["gone"], &[]),
        ]);
        let p = validate(&bad, &tools);
        let has = |s: &str| p.iter().any(|x| x.contains(s));
        assert!(
            has("steps.triage.inputs.target: the pipeline has no input nope."),
            "{p:?}"
        );
        assert!(has("wait for each other"), "{p:?}");
        assert!(
            has("steps.pickup.inputs.tickets: {review…} needs review"),
            "{p:?}"
        );
        assert!(
            has("steps.pickup.inputs.x: PICKUP has no input x."),
            "{p:?}"
        );
        assert!(has("steps.Review: name it"), "{p:?}");
        assert!(has("there's no tool Review"), "{p:?}");

        let missing = def(vec![step("triage", &[], &[])]);
        assert!(
            validate(&missing, &tools)[0]
                .contains("steps.triage.inputs.target: TRIAGE needs this.")
        );
    }

    #[test]
    fn fills_in_inputs_and_earlier_fields() {
        let inputs = BTreeMap::from([("ticket".to_string(), "DE-1".to_string())]);
        let fields = BTreeMap::from([(
            "triage".to_string(),
            Fields::from([("size".to_string(), "S".to_string())]),
        )]);
        assert_eq!(
            render(
                "{inputs.ticket} is {triage.size} {not a placeholder}",
                &inputs,
                &fields
            )
            .unwrap(),
            "DE-1 is S {not a placeholder}"
        );
        assert_eq!(
            render("{triage.cause}", &inputs, &fields).unwrap_err(),
            "{triage.cause}: triage gave no cause."
        );
        assert_eq!(placeholders("a {x.y} {z}"), vec![("x".into(), "y".into())]);
        assert_eq!(
            lane_values("DE-1, DE-2 DE-1\nDE-3"),
            ["DE-1", "DE-2", "DE-3"]
        );
    }

    #[test]
    fn conditions_compare_ignoring_case() {
        let c = |op, v: &str| Condition {
            step: "t".into(),
            field: "size".into(),
            op,
            value: v.into(),
        };
        assert!(c(ConditionOp::Is, "s").passes(Some(" S ")));
        assert!(!c(ConditionOp::Is, "s").passes(None));
        assert!(c(ConditionOp::IsNot, "L").passes(Some("S")));
        assert!(c(ConditionOp::Contains, "round").passes(Some("Rounding error")));
    }

    #[test]
    fn knows_what_comes_before_and_after() {
        let d = def(vec![
            step("a", &[], &[]),
            step("b", &["a"], &[]),
            step("c", &["a"], &[]),
            step("d", &["b", "c"], &[]),
        ]);
        let ids: Vec<&str> = order(&d).unwrap().iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["a", "b", "c", "d"]);
        assert_eq!(ancestors(&d, "d"), BTreeSet::from(["a", "b", "c"]));
        assert_eq!(descendants(&d, "b"), BTreeSet::from(["d"]));
    }
}
