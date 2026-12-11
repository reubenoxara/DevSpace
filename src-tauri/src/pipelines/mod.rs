//! Pipelines: tools chained into one run. Each step is a whole run of a tool
//! (a script, a hand-written agent or a runner agent); a step starts once the
//! steps it comes after have finished, so steps that don't wait for each
//! other run together. A step's inputs are text with `{inputs.<name>}` (what
//! the pipeline was started with), `{<step>.<field>}` (an earlier step's
//! output: `status`, `exitCode`, or a field of its report) and
//! `{folder.<project>}` (a project's folder, its manifest's `root`, so a
//! step can name a path in another project wherever its folders are)
//! placeholders.
//!
//! A step can wait on a gate: a condition on an earlier step's field, and a
//! manual Continue. A step whose tool publishes (`publishes` in its manifest)
//! always waits for Continue, whatever the pipeline says, and Continue is
//! only offered on the pipeline run's page.
//!
//! A **for each** box runs the steps inside it once for each item of a list
//! (an earlier step's report field, or an input). The steps in a box are
//! templates: when the box starts, the coordinator adds a copy of each for
//! every item to the pipeline run's definition (`triage#1`, `triage#2`…, see
//! `expand_box`), so gates, reviews, Retry and Skip work on each copy as on
//! any step. Steps wired after the box wait for every item.
//!
//! Inside a box a step comes after steps in the same box only; outside,
//! steps and boxes wire after the box, never after a step in it. The box has
//! a `pipeline_steps` row of its own: running until every item's steps are
//! done, then succeeded or failed (see `box_outcomes`). Items all start at
//! once by default, within the queue's limits; `one_at_a_time` starts an
//! item's first steps after every step of the item before, so a failure
//! stops the rest until it's retried, unless `carry_on` (they then wait only
//! for the item before to have ended, `copy.after_ended`). A file can't hold
//! `copy`, and a step in a box can't run on its own.
//!
//! A step's gate can ask for review (runner agents only, `can_resume`):
//! once it succeeds it waits for Approve, or Request changes with feedback,
//! which resumes the agent's own session with it and the same inputs. Each
//! decision is kept in `pipeline_decisions` with its feedback and how long
//! it waited. A pipeline's `for` is checked against the inputs its steps
//! take whole as a client when it starts (`client_inputs`), and by the
//! coordinator for each step's client (`pipeline_refusal`).
//!
//! Definitions are files in the repo, `<id>.json` in the folder a manifest's
//! `pipelines` names (`files`), so they can be shared like agents; pipeline
//! runs live in SQLite (`pipeline_runs`, `pipeline_steps`) with the definition
//! they ran. The `pipelines` table from migration 7 is no longer used. Each
//! pipeline run is driven
//! by `DevSpace __pipeline <id> --db <path>` (`coordinator`), detached like
//! runs, so quitting DevSpace doesn't stop it.

pub mod coordinator;
pub mod files;
pub mod query;
pub mod start;

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{Connection, OptionalExtension, params};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::manifest::command::{InputValue, RunInputs};
use crate::manifest::types::{ParamType, Tool};

/// A pipeline as the user builds it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PipelineDef {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    /// What the pipeline asks for when it starts, e.g. the client and ticket.
    #[serde(default)]
    pub inputs: Vec<PipelineInput>,
    /// Boxes whose steps run once for each item of a list.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub for_each: Vec<ForEach>,
    /// The clients (every repo in each) and repos it's for, e.g.
    /// `{ "clients": ["Chill"] }`; every client when absent. Its start form
    /// lists only those, and a step on any other repo is refused.
    #[serde(rename = "for", default, skip_serializing_if = "Option::is_none")]
    pub only: Option<crate::manifest::types::ClientScope>,
    #[serde(default)]
    pub steps: Vec<Step>,
}

/// The most items a for-each box runs, as for lanes.
pub const MAX_ITEMS: u32 = 20;

fn default_max() -> u32 {
    MAX_ITEMS
}

/// A box of steps run once for each item of a list. Its steps name it with
/// `in`; inside, `{<box>.item}` is the item. Steps after it get its `count`,
/// `succeeded`, `failed`, `skipped`, `items` and `status`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ForEach {
    /// Lowercase letters, digits and `-`, like a step's.
    pub id: String,
    /// The steps (or boxes) that finish before the box starts.
    #[serde(default)]
    pub after: Vec<String>,
    /// The list, as text with placeholders (`{find.prs}`), split at commas,
    /// spaces and new lines.
    pub items: String,
    /// Starts the next item only once the last one is done, for work on the
    /// same files. Otherwise every item starts at once (within the queue's
    /// limits).
    #[serde(default)]
    pub one_at_a_time: bool,
    /// One at a time, a failed item doesn't stop the items after it.
    #[serde(default)]
    pub carry_on: bool,
    /// The most items it runs; more fails the box. 20 at most.
    #[serde(default = "default_max")]
    pub max: u32,
}

/// The fields a for-each box gives the steps after it.
/// `{folder.<project>}`: a project's folder, filled in from the scanned
/// projects (`add_folders`). No step or box may take the name.
pub const FOLDER: &str = "folder";

/// `fields` with `{folder.<project>}` for each project that loaded.
pub fn add_folders(fields: &mut BTreeMap<String, Fields>, projects: &[crate::manifest::Project]) {
    let folders = projects
        .iter()
        .filter(|p| p.manifest.is_some())
        .map(|p| (p.id.clone(), p.dir.clone()))
        .collect();
    fields.insert(FOLDER.to_string(), folders);
}

pub const BOX_FIELDS: [&str; 6] = ["count", "succeeded", "failed", "skipped", "items", "status"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PipelineInput {
    pub name: String,
    pub label: String,
    #[serde(default)]
    pub required: bool,
}

/// One step: a run of one tool.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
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
    /// The for-each box it's in, if any.
    #[serde(default, rename = "in", skip_serializing_if = "Option::is_none")]
    pub in_box: Option<String>,
    /// Set by DevSpace on the copies of a box's steps it adds when the box
    /// starts; never in a pipeline file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub copy: Option<StepCopy>,
}

/// Which item a copy of a box's step runs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StepCopy {
    /// 1 for the first item.
    pub item: u32,
    pub value: String,
    /// The step in the box it's a copy of.
    pub of: String,
    /// Steps that must have ended, however they ended, before it starts: the
    /// item before's, when one at a time carries on after a failure.
    #[serde(default)]
    pub after_ended: Vec<String>,
}

impl Step {
    /// A step in a box that hasn't been copied for an item: it never runs
    /// itself.
    pub fn is_template(&self) -> bool {
        self.in_box.is_some() && self.copy.is_none()
    }
}

/// A step or a for-each box: what the coordinator moves along.
#[derive(Debug, Clone, Copy)]
pub enum Node<'a> {
    Step(&'a Step),
    Box(&'a ForEach),
}

impl<'a> Node<'a> {
    pub fn id(&self) -> &'a str {
        match self {
            Node::Step(s) => &s.id,
            Node::Box(b) => &b.id,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Gate {
    /// Waits for Continue on the pipeline run's page.
    #[serde(default)]
    pub manual: bool,
    /// After the step succeeds, waits for the user to approve what it did
    /// or ask for changes, which resumes the agent's own session with their
    /// feedback (runner agents only). Later steps start once it's approved.
    #[serde(default)]
    pub review: bool,
    /// Runs only when an earlier step's field matches.
    #[serde(default)]
    pub condition: Option<Condition>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Condition {
    pub step: String,
    pub field: String,
    pub op: ConditionOp,
    pub value: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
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

/// What a node waits for: a step's `after` (and a copy's `after_ended`), or
/// a box's `after` and the copies of its steps.
fn deps<'a>(def: &'a PipelineDef, id: &str) -> Vec<&'a str> {
    if let Some(b) = def.for_each.iter().find(|b| b.id == id) {
        let copies = def
            .steps
            .iter()
            .filter(|s| s.copy.is_some() && s.in_box.as_deref() == Some(id))
            .map(|s| s.id.as_str());
        return b.after.iter().map(String::as_str).chain(copies).collect();
    }
    def.steps
        .iter()
        .find(|s| s.id == id)
        .map(|s| {
            s.after
                .iter()
                .chain(s.copy.iter().flat_map(|c| &c.after_ended))
                .map(String::as_str)
                .collect()
        })
        .unwrap_or_default()
}

/// The steps that run and the boxes, in an order where each comes after
/// what it waits for, or the ids on a cycle. A box's own steps (templates)
/// aren't in it: their copies are, once the box has started.
pub fn order(def: &PipelineDef) -> Result<Vec<Node<'_>>, Vec<String>> {
    let nodes: Vec<Node> = def
        .steps
        .iter()
        .filter(|s| !s.is_template())
        .map(Node::Step)
        .chain(def.for_each.iter().map(Node::Box))
        .collect();
    let known: BTreeSet<&str> = nodes.iter().map(Node::id).collect();
    let mut done: BTreeSet<&str> = BTreeSet::new();
    let mut out = Vec::new();
    while out.len() < nodes.len() {
        let before = out.len();
        for n in &nodes {
            if !done.contains(n.id())
                && deps(def, n.id())
                    .iter()
                    .all(|a| done.contains(a) || !known.contains(a))
            {
                done.insert(n.id());
                out.push(*n);
            }
        }
        if out.len() == before {
            return Err(nodes
                .iter()
                .filter(|n| !done.contains(n.id()))
                .map(|n| n.id().to_string())
                .collect());
        }
    }
    Ok(out)
}

/// Every step or box `id` waits for, directly or not.
pub fn ancestors<'a>(def: &'a PipelineDef, id: &str) -> BTreeSet<&'a str> {
    let mut seen = BTreeSet::new();
    let mut todo = deps(def, id);
    while let Some(next) = todo.pop() {
        let node = def
            .steps
            .iter()
            .map(|s| s.id.as_str())
            .chain(def.for_each.iter().map(|b| b.id.as_str()))
            .find(|n| *n == next);
        if let Some(n) = node
            && seen.insert(n)
        {
            todo.extend(deps(def, n));
        }
    }
    seen
}

/// Every step or box that waits for `id`, directly or not.
pub fn descendants<'a>(def: &'a PipelineDef, id: &str) -> BTreeSet<&'a str> {
    def.steps
        .iter()
        .map(|s| s.id.as_str())
        .chain(def.for_each.iter().map(|b| b.id.as_str()))
        .filter(|n| ancestors(def, n).contains(id))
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

/// What's wrong with a pipeline, as `steps.<id>: message` (and
/// `forEach.<id>: message`) lines. `tool` finds a step's tool among the
/// scanned projects.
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
    if let Some(p) = def.only.as_ref().and_then(|s| s.problem("")) {
        problems.push(p);
    }
    if def.steps.is_empty() {
        problems.push("steps: add a step.".to_string());
    }
    let mut ids = BTreeSet::new();
    for (what, id) in def
        .steps
        .iter()
        .map(|s| ("steps", &s.id))
        .chain(def.for_each.iter().map(|b| ("forEach", &b.id)))
    {
        if !valid_step_id(id) || id == "inputs" || id == FOLDER {
            problems.push(format!(
                "{what}.{id}: name it with lowercase letters, digits and -, not \"inputs\" or \"folder\"."
            ));
        } else if !ids.insert(id.as_str()) {
            problems.push(format!(
                "{what}.{id}: there's another step or box with this name."
            ));
        }
    }
    // The box each step is in.
    let box_of = |id: &str| -> Option<&str> {
        def.steps
            .iter()
            .find(|s| s.id == id)
            .and_then(|s| s.in_box.as_deref())
    };
    if let Err(cycle) = order(def) {
        problems.push(format!(
            "steps: {} wait for each other, so none of them could start.",
            cycle.join(", ")
        ));
    }
    for b in &def.for_each {
        let at = format!("forEach.{}", b.id);
        if !def.steps.iter().any(|s| s.in_box.as_deref() == Some(&b.id)) {
            problems.push(format!("{at}: put a step in the box."));
        }
        if b.items.trim().is_empty() {
            problems.push(format!(
                "{at}.items: say what the list is, e.g. {{find.prs}}."
            ));
        }
        if b.max == 0 || b.max > MAX_ITEMS {
            problems.push(format!("{at}.max: between 1 and {MAX_ITEMS}."));
        }
        if b.carry_on && !b.one_at_a_time {
            problems.push(format!(
                "{at}.carryOn: only items run one at a time stop after a failure."
            ));
        }
        for a in &b.after {
            if a == &b.id {
                problems.push(format!("{at}.after: a box can't wait for itself."));
            } else if !ids.contains(a.as_str()) {
                problems.push(format!("{at}.after: there's no step {a}."));
            } else if let Some(inner) = box_of(a) {
                problems.push(format!(
                    "{at}.after: {a} is in the box {inner}; wire this after {inner} instead."
                ));
            }
        }
        let before = ancestors(def, &b.id);
        for (a, f) in placeholders(&b.items) {
            if a == "inputs" {
                if !names.contains(f.as_str()) {
                    problems.push(format!("{at}.items: the pipeline has no input {f}."));
                }
            } else if a != FOLDER && !before.contains(a.as_str()) {
                problems.push(format!(
                    "{at}.items: {{{a}…}} needs {a} to be among the steps this box comes after."
                ));
            }
        }
        // Its steps, in an order where each comes after the ones it waits for.
        let inner: Vec<&Step> = def
            .steps
            .iter()
            .filter(|s| s.in_box.as_deref() == Some(&b.id))
            .collect();
        let mut done: BTreeSet<&str> = BTreeSet::new();
        loop {
            let before = done.len();
            for s in &inner {
                if s.after
                    .iter()
                    .all(|a| done.contains(a.as_str()) || box_of(a) != Some(&b.id))
                {
                    done.insert(&s.id);
                }
            }
            if done.len() == inner.len() {
                break;
            }
            if done.len() == before {
                let cycle: Vec<&str> = inner
                    .iter()
                    .map(|s| s.id.as_str())
                    .filter(|s| !done.contains(s))
                    .collect();
                problems.push(format!(
                    "{at}: {} wait for each other, so none of them could start.",
                    cycle.join(", ")
                ));
                break;
            }
        }
    }
    for s in &def.steps {
        let at = format!("steps.{}", s.id);
        if s.copy.is_some() {
            problems.push(format!(
                "{at}: copy is written by DevSpace while a box runs, never in a pipeline file."
            ));
        }
        let in_box = s.in_box.as_deref();
        if let Some(b) = in_box
            && !def.for_each.iter().any(|x| x.id == b)
        {
            problems.push(format!("{at}.in: there's no for-each box {b}."));
        }
        for a in &s.after {
            if a == &s.id {
                problems.push(format!("{at}.after: a step can't wait for itself."));
            } else if !ids.contains(a.as_str()) {
                problems.push(format!("{at}.after: there's no step {a}."));
            } else if in_box.is_some() && box_of(a) != in_box {
                problems.push(format!(
                    "{at}.after: a step in a box comes after steps in the same box only; wire the box after {a} instead."
                ));
            } else if in_box.is_none()
                && let Some(inner) = box_of(a)
            {
                problems.push(format!(
                    "{at}.after: {a} is in the box {inner}; wire this after {inner} instead."
                ));
            }
        }
        // What it may name: what it comes after, and inside a box, what the
        // box comes after and the box's item.
        let mut before = ancestors(def, &s.id);
        if let Some(b) = in_box {
            before.extend(ancestors(def, b));
        }
        let check_ref = |what: &str, step: &str, field: &str| -> Option<String> {
            if step == "inputs" || step == FOLDER {
                return None;
            }
            if Some(step) == in_box {
                return (field != "item").then(|| {
                    format!("{at}.{what}: inside the box, {{{step}.item}} is the item; its other fields are for the steps after it.")
                });
            }
            if def.for_each.iter().any(|b| b.id == step) && before.contains(step) {
                return (!BOX_FIELDS.contains(&field)).then(|| {
                    format!(
                        "{at}.{what}: the box {step} gives {}, not {field}.",
                        BOX_FIELDS.join(", ")
                    )
                });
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
                problems.extend(check_ref(&format!("inputs.{name}"), &a, &b));
            }
        }
        if let Some(c) = &s.gate.condition {
            problems.extend(check_ref("gate", &c.step, &c.field));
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
        if s.gate.review && !can_resume(&t) {
            problems.push(format!(
                "{at}.gate.review: only a runner agent can be asked for changes, and {} isn't one.",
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

/// Whether a tool's runs can be resumed with feedback: a runner agent,
/// which takes the session to resume as a hidden env input.
pub fn can_resume(tool: &Tool) -> bool {
    tool.env
        .iter()
        .any(|p| p.name == crate::agents::RESUME_SESSION_ENV)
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

/// `text` with each `{a.b}` placeholder that `swap` returns text for replaced
/// by it, and the rest left as they are.
fn swap_placeholders(text: &str, swap: impl Fn(&str, &str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            out.push_str(&rest[open..]);
            return out;
        };
        let inner = &after[..close];
        match inner.split_once('.') {
            Some((a, b)) if !inner.contains(char::is_whitespace) => match swap(a, b) {
                Some(r) => out.push_str(&r),
                None => {
                    out.push('{');
                    out.push_str(inner);
                    out.push('}');
                }
            },
            _ => {
                out.push('{');
                out.push_str(inner);
                out.push('}');
            }
        }
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    out
}

/// Why a step can't run on the repo its client params name, when the
/// pipeline is marked `for` some clients: `client_of` gives a repo's client
/// (`None` outside DevSpace's clients).
pub fn pipeline_refusal(
    def: &PipelineDef,
    tool: &Tool,
    inputs: &RunInputs,
    client_of: &mut dyn FnMut(&str) -> Option<String>,
) -> Option<String> {
    let only = def.only.as_ref()?;
    let repos = tool
        .params
        .iter()
        .filter(|p| p.kind == ParamType::Client)
        .filter_map(|p| inputs.params.get(&p.name))
        .chain(
            tool.env
                .iter()
                .filter(|p| p.kind == ParamType::Client)
                .filter_map(|p| inputs.env.get(&p.name)),
        )
        .flat_map(|v| match v {
            InputValue::Text(t) => vec![t.trim().to_string()],
            InputValue::List(l) => l.iter().map(|s| s.trim().to_string()).collect(),
            _ => vec![],
        })
        .filter(|r| !r.is_empty());
    for repo in repos.collect::<Vec<_>>() {
        let client = client_of(&repo);
        if let Some(why) = only.refusal("This pipeline", &repo, client.as_deref()) {
            return Some(why);
        }
    }
    None
}

/// The pipeline inputs its steps take whole as a client, e.g. `client` for
/// `"client": "{inputs.client}"`, each with a step's project, so a start can
/// check them against the pipeline's `for` before anything runs.
pub fn client_inputs<'a>(
    def: &'a PipelineDef,
    tool: &dyn Fn(&str, &str) -> Option<Tool>,
) -> Vec<(String, &'a str)> {
    let mut out: Vec<(String, &str)> = Vec::new();
    for step in &def.steps {
        let Some(t) = tool(&step.project_id, &step.tool_id) else {
            continue;
        };
        for p in t.params.iter().chain(&t.env) {
            if p.kind != ParamType::Client {
                continue;
            }
            let Some(name) = step
                .inputs
                .get(&p.name)
                .map(|v| v.trim())
                .and_then(|v| v.strip_prefix("{inputs."))
                .and_then(|v| v.strip_suffix('}'))
            else {
                continue;
            };
            if !out.iter().any(|(n, _)| n == name) {
                out.push((name.to_string(), step.project_id.as_str()));
            }
        }
    }
    out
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
    // The runner's own fields (a runner agent's worktree, branch, repo and
    // ticket link) come before the report's, which can't change them. Only
    // agent mode writes them: a script's run folder isn't trusted for them.
    let own = std::path::Path::new(&run.log_path).with_file_name(crate::agents::run::RUN_FIELDS);
    let agent = run.argv.get(1).map(String::as_str) == Some(crate::agents::AGENT_ARG);
    if agent
        && let Ok(text) = std::fs::read_to_string(own)
        && let Ok(serde_json::Value::Object(map)) = serde_json::from_str(&text)
    {
        for (k, v) in map {
            if let Some(v) = v.as_str() {
                f.entry(k).or_insert_with(|| v.to_string());
            }
        }
    }
    let report = std::path::Path::new(&run.log_path).with_file_name("report.md");
    if let Ok(text) = std::fs::read_to_string(report) {
        for (k, v) in crate::agents::run::report_fields(&text) {
            f.entry(k).or_insert(v);
        }
    }
    f
}

// ---- Pipeline runs ----

fn parse_def(text: &str) -> PipelineDef {
    serde_json::from_str(text).unwrap_or(PipelineDef {
        name: "Unreadable pipeline".into(),
        description: None,
        inputs: vec![],
        for_each: vec![],
        only: None,
        steps: vec![],
    })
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
    /// It succeeded and waits for Approve or Request changes.
    Review,
    /// The user asked for changes; its session is resumed with them next.
    Revise,
}

impl StepStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Waiting => "waiting",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Skipped => "skipped",
            Self::NotRun => "notRun",
            Self::Review => "review",
            Self::Revise => "revise",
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
            "review" => Self::Review,
            "revise" => Self::Revise,
            _ => Self::Failed,
        }
    }
    /// Done, as far as later steps are concerned.
    pub fn lets_others_go(self) -> bool {
        matches!(self, Self::Succeeded | Self::Skipped)
    }
    /// Not done yet: it may still run, or waits for the user.
    pub fn is_active(self) -> bool {
        matches!(
            self,
            Self::Pending | Self::Waiting | Self::Running | Self::Review | Self::Revise
        )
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
    /// The schedule that started it, if one did.
    pub schedule_id: Option<String>,
    /// Why it couldn't start (a schedule's pipeline that's gone or invalid).
    pub reason: Option<String>,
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
    // A row for each step that runs and each box; a box's steps get theirs
    // when it starts (`expand_box`).
    let nodes = def
        .steps
        .iter()
        .filter(|s| !s.is_template())
        .map(|s| &s.id)
        .chain(def.for_each.iter().map(|b| &b.id));
    for (i, node) in nodes.enumerate() {
        tx.execute(
            "INSERT INTO pipeline_steps (pipeline_run_id, step_id, position, status) VALUES (?1, ?2, ?3, 'pending')",
            params![id, node, i as i64],
        )?;
    }
    tx.commit()?;
    Ok(id)
}

/// The id of item `n`'s copy of a box's step `of`: `triage#2`. `#` is never
/// in a step's own id, so copies can't clash with steps.
pub fn copy_id(of: &str, n: u32) -> String {
    format!("{of}#{n}")
}

/// The copies of a box's steps for each item, as they'd be added to the
/// definition: their `after`, inputs and condition point at the same item's
/// copies, and `{<box>.item}` is the item. One at a time, an item's first
/// steps come after every step of the item before (or only after it has
/// ended, with `carry_on`).
pub fn box_copies(def: &PipelineDef, b: &ForEach, items: &[String]) -> Vec<Step> {
    let inner: Vec<&Step> = def
        .steps
        .iter()
        .filter(|s| s.is_template() && s.in_box.as_deref() == Some(&b.id))
        .collect();
    let is_inner = |id: &str| inner.iter().any(|s| s.id == id);
    let mut out = Vec::new();
    for (i, value) in items.iter().enumerate() {
        let n = i as u32 + 1;
        let earlier: Vec<String> = if n > 1 && b.one_at_a_time {
            inner.iter().map(|s| copy_id(&s.id, n - 1)).collect()
        } else {
            Vec::new()
        };
        for t in &inner {
            let swap = |a: &str, f: &str| -> Option<String> {
                if a == b.id && f == "item" {
                    Some(value.clone())
                } else if is_inner(a) {
                    Some(format!("{{{}.{f}}}", copy_id(a, n)))
                } else {
                    None
                }
            };
            let mut after: Vec<String> = t.after.iter().map(|a| copy_id(a, n)).collect();
            let mut after_ended = Vec::new();
            if t.after.is_empty() {
                if b.carry_on {
                    after_ended = earlier.clone();
                } else {
                    after.extend(earlier.iter().cloned());
                }
            }
            let mut gate = t.gate.clone();
            if let Some(c) = &mut gate.condition
                && is_inner(&c.step)
            {
                c.step = copy_id(&c.step, n);
            }
            out.push(Step {
                id: copy_id(&t.id, n),
                project_id: t.project_id.clone(),
                tool_id: t.tool_id.clone(),
                after,
                inputs: t
                    .inputs
                    .iter()
                    .map(|(k, v)| (k.clone(), swap_placeholders(v, swap)))
                    .collect(),
                gate,
                in_box: Some(b.id.clone()),
                copy: Some(StepCopy {
                    item: n,
                    value: value.clone(),
                    of: t.id.clone(),
                    after_ended,
                }),
            });
        }
    }
    out
}

/// Starts a box: its steps' copies for each item go into the pipeline run's
/// definition, each with a pending row, and the box is running.
pub fn expand_box(
    conn: &Connection,
    run: &PipelineRun,
    box_id: &str,
    items: &[String],
) -> rusqlite::Result<PipelineDef> {
    let mut def = run.def.clone();
    let Some(b) = def.for_each.iter().find(|b| b.id == box_id).cloned() else {
        return Ok(def);
    };
    let copies = box_copies(&def, &b, items);
    let tx = conn.unchecked_transaction()?;
    let mut position: i64 = tx.query_row(
        "SELECT COALESCE(MAX(position), 0) FROM pipeline_steps WHERE pipeline_run_id = ?1",
        [&run.id],
        |r| r.get(0),
    )?;
    for c in &copies {
        position += 1;
        tx.execute(
            "INSERT OR IGNORE INTO pipeline_steps (pipeline_run_id, step_id, position, status) VALUES (?1, ?2, ?3, 'pending')",
            params![run.id, c.id, position],
        )?;
    }
    def.steps.extend(copies);
    tx.execute(
        "UPDATE pipeline_runs SET definition = ?2 WHERE id = ?1",
        params![run.id, serde_json::to_string(&def).unwrap_or_default()],
    )?;
    set_step(&tx, &run.id, box_id, StepStatus::Running, None, None)?;
    tx.commit()?;
    Ok(def)
}

/// The list a box runs over: its `items` filled in and split, or why it
/// can't run.
pub fn box_items(
    b: &ForEach,
    inputs: &BTreeMap<String, String>,
    fields: &BTreeMap<String, Fields>,
) -> Result<Vec<String>, String> {
    let items = lane_values(&render(&b.items, inputs, fields)?);
    if let Some(bad) = items.iter().find(|i| i.contains(['{', '}'])) {
        return Err(format!("The item {bad} has {{ or }} in it."));
    }
    if items.len() as u32 > b.max {
        return Err(format!(
            "The list has {} items, more than the box's most of {}.",
            items.len(),
            b.max
        ));
    }
    Ok(items)
}

/// How each item of a started box went: `(value, outcome)` in item order,
/// with `None` while it's still going. An item failed if one of its steps
/// failed, was skipped if one was skipped or didn't run, and succeeded if
/// every one did.
pub fn box_outcomes(run: &PipelineRun, box_id: &str) -> Vec<(String, Option<StepStatus>)> {
    let mut items: BTreeMap<u32, (String, Vec<StepStatus>)> = BTreeMap::new();
    for s in &run.def.steps {
        let Some(c) = &s.copy else { continue };
        if s.in_box.as_deref() != Some(box_id) {
            continue;
        }
        let status = run
            .steps
            .iter()
            .find(|r| r.step_id == s.id)
            .map_or(StepStatus::Pending, |r| r.status);
        items
            .entry(c.item)
            .or_insert_with(|| (c.value.clone(), Vec::new()))
            .1
            .push(status);
    }
    items
        .into_values()
        .map(|(value, statuses)| {
            let outcome = if statuses.iter().any(|s| s.is_active()) {
                None
            } else if statuses.contains(&StepStatus::Failed) {
                Some(StepStatus::Failed)
            } else if statuses
                .iter()
                .any(|s| matches!(s, StepStatus::Skipped | StepStatus::NotRun))
            {
                Some(StepStatus::Skipped)
            } else {
                Some(StepStatus::Succeeded)
            };
            (value, outcome)
        })
        .collect()
}

/// The fields a finished box gives the steps after it.
pub fn box_fields(run: &PipelineRun, box_id: &str) -> Fields {
    let outcomes = box_outcomes(run, box_id);
    let count = |want: StepStatus| outcomes.iter().filter(|(_, o)| *o == Some(want)).count();
    let status = run
        .steps
        .iter()
        .find(|s| s.step_id == box_id)
        .map_or("pending", |s| s.status.as_str());
    Fields::from([
        ("count".into(), outcomes.len().to_string()),
        ("succeeded".into(), count(StepStatus::Succeeded).to_string()),
        ("failed".into(), count(StepStatus::Failed).to_string()),
        ("skipped".into(), count(StepStatus::Skipped).to_string()),
        (
            "items".into(),
            outcomes
                .iter()
                .map(|(v, _)| v.as_str())
                .collect::<Vec<_>>()
                .join(" "),
        ),
        ("status".into(), status.to_string()),
    ])
}

/// What every succeeded step and box of a pipeline run offers later steps.
pub fn run_fields(
    run: &PipelineRun,
    get: &mut dyn FnMut(&str) -> Option<crate::runs::Run>,
) -> BTreeMap<String, Fields> {
    let mut fields = BTreeMap::new();
    for s in &run.steps {
        if s.status != StepStatus::Succeeded {
            continue;
        }
        if run.def.for_each.iter().any(|b| b.id == s.step_id) {
            fields.insert(s.step_id.clone(), box_fields(run, &s.step_id));
        } else if let Some(r) = s.run_id.as_deref().and_then(&mut *get) {
            fields.insert(s.step_id.clone(), fields_of(&r));
        }
    }
    fields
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
            "SELECT id, pipeline_id, definition, inputs, status, created_at, ended_at, batch_id,
                    schedule_id, reason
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
                    r.get::<_, Option<String>>(8)?,
                    r.get::<_, Option<String>>(9)?,
                ))
            },
        )
        .optional()?;
    let Some((
        id,
        pipeline_id,
        def,
        inputs,
        status,
        created_at,
        ended_at,
        batch_id,
        schedule_id,
        reason,
    )) = row
    else {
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
        schedule_id,
        reason,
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
           waiting_since = CASE WHEN ?3 = 'waiting' THEN COALESCE(waiting_since, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
                                WHEN ?3 = 'review' THEN strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
                                ELSE waiting_since END
         WHERE pipeline_run_id = ?1 AND step_id = ?2",
        params![run_id, step_id, status.as_str(), step_run, reason],
    )?;
    Ok(())
}

/// What the user decided about a step that asked for review.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum DecisionKind {
    Approved,
    Changes,
}

/// One Approve or Request changes on a step, with how long it waited.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Decision {
    pub step_id: String,
    /// 0 for the first decision on the step, then 1, 2…
    pub position: u32,
    /// The run it was about.
    pub run_id: Option<String>,
    pub decision: DecisionKind,
    pub feedback: Option<String>,
    pub waiting_since: Option<String>,
    pub decided_at: String,
}

/// A pipeline run's decisions, oldest first.
pub fn decisions(conn: &Connection, run_id: &str) -> rusqlite::Result<Vec<Decision>> {
    let mut stmt = conn.prepare(
        "SELECT step_id, position, run_id, decision, feedback, waiting_since, decided_at
         FROM pipeline_decisions WHERE pipeline_run_id = ?1 ORDER BY decided_at, step_id, position",
    )?;
    stmt.query_map([run_id], |r| {
        Ok(Decision {
            step_id: r.get(0)?,
            position: r.get(1)?,
            run_id: r.get(2)?,
            decision: if r.get::<_, String>(3)? == "approved" {
                DecisionKind::Approved
            } else {
                DecisionKind::Changes
            },
            feedback: r.get(4)?,
            waiting_since: r.get(5)?,
            decided_at: r.get(6)?,
        })
    })?
    .collect()
}

/// Records a decision on a step waiting for review and moves it on:
/// approved, it counts as succeeded; with changes, it's revised next.
/// False if it isn't waiting for review, or changes come without feedback.
pub fn decide_step(
    conn: &Connection,
    run_id: &str,
    step_id: &str,
    decision: DecisionKind,
    feedback: Option<&str>,
) -> rusqlite::Result<bool> {
    let feedback = feedback.map(str::trim).filter(|f| !f.is_empty());
    if decision == DecisionKind::Changes && feedback.is_none() {
        return Ok(false);
    }
    let tx = conn.unchecked_transaction()?;
    let state: Option<(String, Option<String>, Option<String>)> = tx
        .query_row(
            "SELECT status, run_id, waiting_since FROM pipeline_steps
             WHERE pipeline_run_id = ?1 AND step_id = ?2",
            params![run_id, step_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((status, step_run, since)) = state else {
        return Ok(false);
    };
    if status != StepStatus::Review.as_str() {
        return Ok(false);
    }
    let position: u32 = tx.query_row(
        "SELECT COUNT(*) FROM pipeline_decisions WHERE pipeline_run_id = ?1 AND step_id = ?2",
        params![run_id, step_id],
        |r| r.get(0),
    )?;
    tx.execute(
        "INSERT INTO pipeline_decisions (pipeline_run_id, step_id, position, run_id, decision, feedback, waiting_since)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            run_id,
            step_id,
            position,
            step_run,
            match decision {
                DecisionKind::Approved => "approved",
                DecisionKind::Changes => "changes",
            },
            feedback,
            since
        ],
    )?;
    let next = match decision {
        DecisionKind::Approved => StepStatus::Succeeded,
        DecisionKind::Changes => StepStatus::Revise,
    };
    set_step(&tx, run_id, step_id, next, step_run.as_deref(), None)?;
    set_status(&tx, run_id, PipelineStatus::Running)?;
    tx.commit()?;
    Ok(true)
}

/// The feedback of the step's latest Request changes, and how many
/// decisions it has had.
pub fn last_feedback(
    conn: &Connection,
    run_id: &str,
    step_id: &str,
) -> rusqlite::Result<Option<(String, u32)>> {
    conn.query_row(
        "SELECT feedback, position FROM pipeline_decisions
         WHERE pipeline_run_id = ?1 AND step_id = ?2 AND decision = 'changes'
         ORDER BY position DESC LIMIT 1",
        params![run_id, step_id],
        |r| {
            Ok((
                r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                r.get(1)?,
            ))
        },
    )
    .optional()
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
    // Steps only: a box moves on once its items' steps do.
    let is_step = run
        .def
        .steps
        .iter()
        .any(|s| s.id == step_id && !s.is_template());
    let failed = run
        .steps
        .iter()
        .any(|s| s.step_id == step_id && s.status == StepStatus::Failed);
    if !is_step || !failed || run.status == PipelineStatus::Stopped {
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
pub(crate) mod tests {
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
            env_from_clients: Vec::new(),
            interactive: false,
            confirm: None,
            publishes: false,
            preview: None,
            concurrency: None,
            only: None,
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
            in_box: None,
            copy: None,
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
            for_each: vec![],
            only: None,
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
    fn checks_for_each_boxes_and_their_steps() {
        let tools = |_: &str, id: &str| Some(tool(id, vec![param("target", false)]));
        let boxed = |mut d: PipelineDef, inner: &[usize]| {
            for i in inner {
                d.steps[*i].in_box = Some("each".into());
            }
            d.for_each = vec![ForEach {
                id: "each".into(),
                after: vec!["find".into()],
                items: "{find.prs}".into(),
                one_at_a_time: false,
                carry_on: false,
                max: 20,
            }];
            d
        };
        let good = boxed(
            def(vec![
                step("find", &[], &[]),
                step(
                    "review",
                    &[],
                    &[("target", "{each.item} {inputs.ticket} {find.repo}")],
                ),
                step("check", &["review"], &[("target", "{review.verdict}")]),
                step("summary", &["each"], &[("target", "{each.failed}")]),
            ]),
            &[1, 2],
        );
        assert_eq!(validate(&good, &tools), Vec::<String>::new());

        let mut bad = boxed(
            def(vec![
                step("find", &[], &[]),
                step("review", &["find"], &[("target", "{each.count}")]),
                step("check", &["review"], &[]),
                step(
                    "summary",
                    &["review"],
                    &[("target", "{each.item} {check.x}")],
                ),
            ]),
            &[1, 2],
        );
        bad.for_each[0].max = 30;
        bad.for_each[0].carry_on = true;
        bad.for_each[0].items = "{summary.prs}".into();
        bad.for_each.push(ForEach {
            id: "empty".into(),
            after: vec![],
            items: " ".into(),
            one_at_a_time: false,
            carry_on: false,
            max: 20,
        });
        let problems = validate(&bad, &tools);
        for want in [
            "forEach.each.max: between 1 and 20.",
            "forEach.each.carryOn: only items run one at a time stop after a failure.",
            "forEach.each.items: {summary…} needs summary to be among the steps this box comes after.",
            "forEach.empty: put a step in the box.",
            "forEach.empty.items: say what the list is, e.g. {find.prs}.",
            "steps.review.after: a step in a box comes after steps in the same box only; wire the box after find instead.",
            "steps.review.inputs.target: inside the box, {each.item} is the item; its other fields are for the steps after it.",
            "steps.summary.after: review is in the box each; wire this after each instead.",
            "steps.summary.inputs.target: {each…} needs each to be among the steps this one comes after.",
            "steps.summary.inputs.target: {check…} needs check to be among the steps this one comes after.",
        ] {
            assert!(problems.iter().any(|p| p == want), "{want}\n{problems:#?}");
        }

        // Copies are DevSpace's, never a file's; a box's fields are its own.
        let mut d = good.clone();
        d.steps[3]
            .inputs
            .insert("target".into(), "{each.verdict}".into());
        d.steps[1].copy = Some(StepCopy {
            item: 1,
            value: "41".into(),
            of: "review".into(),
            after_ended: vec![],
        });
        let problems = validate(&d, &tools);
        assert!(problems.contains(&"steps.review: copy is written by DevSpace while a box runs, never in a pipeline file.".to_string()));
        assert!(
            problems
                .iter()
                .any(|p| p.starts_with("steps.summary.inputs.target: the box each gives count"))
        );
    }

    #[test]
    fn copies_a_boxs_steps_for_each_item() {
        let mut d = def(vec![
            step("find", &[], &[]),
            step("review", &[], &[("target", "{each.item}/{find.repo}")]),
            step("check", &["review"], &[("target", "{review.verdict}")]),
        ]);
        d.steps[1].in_box = Some("each".into());
        d.steps[2].in_box = Some("each".into());
        d.steps[2].gate.condition = Some(Condition {
            step: "review".into(),
            field: "verdict".into(),
            op: ConditionOp::Is,
            value: "ok".into(),
        });
        let b = ForEach {
            id: "each".into(),
            after: vec!["find".into()],
            items: "{find.prs}".into(),
            one_at_a_time: true,
            carry_on: false,
            max: 20,
        };
        d.for_each = vec![b.clone()];
        let copies = box_copies(&d, &b, &["41".into(), "44".into()]);
        let second = &copies[2];
        assert_eq!(second.id, "review#2");
        assert_eq!(second.inputs["target"], "44/{find.repo}");
        // One at a time: after every step of the item before.
        assert_eq!(second.after, ["review#1", "check#1"]);
        assert_eq!(copies[3].after, ["review#2"]);
        assert_eq!(copies[3].inputs["target"], "{review#2.verdict}");
        assert_eq!(copies[3].gate.condition.as_ref().unwrap().step, "review#2");
        assert_eq!(copies[3].copy.as_ref().unwrap().of, "check");

        // Carrying on, it waits only for the item before to have ended.
        let carry = ForEach {
            carry_on: true,
            ..b
        };
        let copies = box_copies(&d, &carry, &["41".into(), "44".into()]);
        assert!(copies[2].after.is_empty());
        assert_eq!(
            copies[2].copy.as_ref().unwrap().after_ended,
            ["review#1", "check#1"]
        );
    }

    #[test]
    fn a_projects_folder_fills_in_wherever_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let manifest = dir.path().join("agents.devspace.json");
        std::fs::write(&manifest, r#"{"id":"agents","name":"Agents","tools":[]}"#).unwrap();
        let projects = [crate::manifest::scan::load_project(&manifest, 1)];
        let mut fields = BTreeMap::new();
        add_folders(&mut fields, &projects);
        let at = projects[0].dir.clone();
        assert_eq!(
            render("{folder.agents}/code-review/out", &BTreeMap::new(), &fields).unwrap(),
            format!("{at}/code-review/out")
        );
        assert_eq!(
            render("{folder.nope}", &BTreeMap::new(), &fields).unwrap_err(),
            "{folder.nope}: folder gave no nope."
        );

        // Any step may name a folder; no step may be called `folder`.
        let tools = |_: &str, id: &str| Some(tool(id, vec![param("target", false)]));
        let d = def(vec![step("sum", &[], &[("target", "{folder.agents}/r")])]);
        assert_eq!(validate(&d, &tools), Vec::<String>::new());
        let d = def(vec![step("folder", &[], &[])]);
        assert!(
            validate(&d, &tools)
                .iter()
                .any(|p| p.starts_with("steps.folder: name it")),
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
        let ids: Vec<&str> = order(&d).unwrap().iter().map(|s| s.id()).collect();
        assert_eq!(ids, ["a", "b", "c", "d"]);
        assert_eq!(ancestors(&d, "d"), BTreeSet::from(["a", "b", "c"]));
        assert_eq!(descendants(&d, "b"), BTreeSet::from(["d"]));
    }
}
