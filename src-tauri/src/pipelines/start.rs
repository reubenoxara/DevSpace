//! Starting a pipeline: checking it and its inputs, and recording one
//! pipeline run, or one per lane. Shared by the Pipelines page and by
//! schedules (`schedule::fire`), which then start each run's coordinator.

use std::collections::BTreeMap;

use rusqlite::{Connection, params};

use super::files::{self, Pipeline};
use super::{PipelineDef, PipelineStatus};
use crate::error::AppError;
use crate::manifest::Project;
use crate::manifest::types::Tool;

/// The most lanes one start may make.
pub const MAX_LANES: usize = 20;

/// A project's tool, when its manifest is valid.
pub fn find_tool(projects: &[Project], project_id: &str, tool_id: &str) -> Option<Tool> {
    let p = projects.iter().find(|p| p.id == project_id)?;
    if !p.errors.is_empty() {
        return None;
    }
    p.manifest
        .as_ref()?
        .tools
        .iter()
        .find(|t| t.id == tool_id)
        .cloned()
}

/// A runner agent's `orchestrates`, when it's an orchestrator in a valid
/// project.
pub fn find_orchestrates(
    projects: &[Project],
    project_id: &str,
    agent_id: &str,
) -> Option<crate::agents::Orchestrates> {
    let p = projects
        .iter()
        .find(|p| p.id == project_id && p.errors.is_empty())?;
    let pattern = p.manifest.as_ref()?.agents.as_deref()?;
    let (found, _) = crate::agents::find(std::path::Path::new(&p.dir), pattern);
    found
        .into_iter()
        .find(|a| a.id == agent_id)
        .and_then(|a| a.def.orchestrates)
}

/// A pipeline's file problems, then its definition's.
pub fn problems(projects: &[Project], p: &Pipeline) -> Vec<String> {
    let mut problems = p.file_problems.clone();
    problems.extend(super::validate(
        &p.def,
        &|project, tool| find_tool(projects, project, tool),
        &|project, agent| find_orchestrates(projects, project, agent),
    ));
    problems
}

/// The pipeline file with this id.
pub fn pipeline(projects: &[Project], id: &str) -> Result<Pipeline, AppError> {
    files::get(&files::folders(projects), id)
        .ok_or_else(|| AppError::NotFound(format!("pipeline {id}")))
}

/// Checks the pipeline and its inputs and records its runs: one, or one per
/// value of the `lanes` input (split at commas and spaces), sharing a batch.
/// Returns their ids; the caller starts their coordinators.
pub fn start(
    conn: &Connection,
    projects: &[Project],
    id: &str,
    inputs: &BTreeMap<String, String>,
    lanes: Option<&str>,
    schedule_id: Option<&str>,
) -> Result<Vec<String>, AppError> {
    let p = pipeline(projects, id)?;
    if let Some(first) = problems(projects, &p).first() {
        return Err(AppError::Invalid(format!("Fix this first: {first}")));
    }
    let def = &p.def;
    let mut errors = BTreeMap::new();
    for i in &def.inputs {
        if i.required && inputs.get(&i.name).is_none_or(|v| v.trim().is_empty()) {
            errors.insert(i.name.clone(), format!("{} is needed.", i.label));
        }
    }
    if !errors.is_empty() {
        return Err(AppError::InvalidInputs(errors));
    }
    let inputs: BTreeMap<String, String> = inputs
        .iter()
        .filter(|(k, _)| def.inputs.iter().any(|i| &i.name == *k))
        .map(|(k, v)| (k.clone(), v.trim().to_string()))
        .collect();
    let values = match lanes {
        Some(name) => {
            if !def.inputs.iter().any(|i| i.name == name) {
                return Err(AppError::Invalid(format!(
                    "The pipeline has no input {name}."
                )));
            }
            super::lane_values(inputs.get(name).map_or("", String::as_str))
        }
        None => vec![],
    };
    if values.len() > MAX_LANES {
        return Err(AppError::Invalid(format!(
            "At most {MAX_LANES} lanes at once."
        )));
    }
    let mut ids = Vec::new();
    match (lanes, values.len()) {
        (Some(name), n) if n > 1 => {
            let batch = crate::runs::new_id();
            for value in values {
                let mut lane = inputs.clone();
                lane.insert(name.to_string(), value);
                ids.push(super::create_run(conn, id, def, &lane, Some(&batch))?);
            }
        }
        _ => ids.push(super::create_run(conn, id, def, &inputs, None)?),
    }
    if let Some(schedule) = schedule_id {
        for run in &ids {
            conn.execute(
                "UPDATE pipeline_runs SET schedule_id = ?2 WHERE id = ?1",
                params![run, schedule],
            )?;
        }
    }
    Ok(ids)
}

/// A pipeline run that couldn't start, recorded as failed with the reason
/// so a schedule's problem shows in history rather than only in its log.
pub fn record_failure(
    conn: &Connection,
    pipeline_id: &str,
    name: &str,
    inputs: &BTreeMap<String, String>,
    schedule_id: Option<&str>,
    reason: &str,
) -> rusqlite::Result<String> {
    let def = PipelineDef {
        name: name.to_string(),
        description: None,
        inputs: vec![],
        steps: vec![],
    };
    let id = super::create_run(conn, pipeline_id, &def, inputs, None)?;
    conn.execute(
        "UPDATE pipeline_runs SET schedule_id = ?2, reason = ?3 WHERE id = ?1",
        params![id, schedule_id, reason],
    )?;
    super::set_status(conn, &id, PipelineStatus::Failed)?;
    Ok(id)
}

/// Whether a pipeline run this schedule started hasn't ended.
pub fn schedule_has_unfinished(conn: &Connection, schedule_id: &str) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM pipeline_runs WHERE schedule_id = ?1 AND status IN ('running', 'waiting'))",
        [schedule_id],
        |r| r.get(0),
    )
}

/// The newest pipeline run this schedule started.
pub fn schedule_last_run(
    conn: &Connection,
    schedule_id: &str,
) -> rusqlite::Result<Option<super::PipelineRun>> {
    use rusqlite::OptionalExtension;
    let id: Option<String> = conn
        .query_row(
            "SELECT id FROM pipeline_runs WHERE schedule_id = ?1 ORDER BY created_at DESC, id DESC LIMIT 1",
            [schedule_id],
            |r| r.get(0),
        )
        .optional()?;
    match id {
        Some(id) => super::get_run(conn, &id),
        None => Ok(None),
    }
}

/// The fields of the step's latest successful run in this pipeline whose
/// pipeline run had the same values for every input given here, so one
/// lane's output never fills in another's (DE-2's worktree for DE-1).
fn last_fields(
    conn: &Connection,
    pipeline_id: &str,
    step_id: &str,
    inputs: &BTreeMap<String, String>,
) -> rusqlite::Result<Option<super::Fields>> {
    let mut stmt = conn.prepare(
        "SELECT s.run_id, r.inputs FROM pipeline_steps s JOIN pipeline_runs r ON r.id = s.pipeline_run_id
         WHERE r.pipeline_id = ?1 AND s.step_id = ?2 AND s.status = 'succeeded' AND s.run_id IS NOT NULL
         ORDER BY r.created_at DESC, r.id DESC",
    )?;
    let rows = stmt.query_map(params![pipeline_id, step_id], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })?;
    for row in rows {
        let (run_id, ran_with) = row?;
        let ran_with: BTreeMap<String, String> =
            serde_json::from_str(&ran_with).unwrap_or_default();
        let same = inputs
            .iter()
            .filter(|(_, v)| !v.trim().is_empty())
            .all(|(k, v)| {
                ran_with
                    .get(k)
                    .is_some_and(|r| r.trim().eq_ignore_ascii_case(v.trim()))
            });
        if same {
            return Ok(crate::runs::get(conn, &run_id)?.map(|run| super::fields_of(&run)));
        }
    }
    Ok(None)
}

/// `text` with every earlier step's `{<step>.<field>}` filled in from
/// `fields`, leaving `{inputs.<name>}` for the run.
fn fill_earlier(text: &str, fields: &BTreeMap<String, super::Fields>) -> Result<String, String> {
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
            Some((step, field)) if step != "inputs" && !inner.contains(char::is_whitespace) => {
                let value = fields.get(step).and_then(|f| f.get(field)).ok_or_else(|| {
                    format!("{{{inner}}} has no earlier value for these inputs: run the whole pipeline with them first.")
                })?;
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

/// Starts one step on its own, as a pipeline run of just that step: its
/// earlier steps' fields come from their latest successful runs in this
/// pipeline, and a condition on them is checked against those. A step that
/// publishes still waits for Continue on the pipeline run's page.
pub fn start_step_only(
    conn: &Connection,
    projects: &[Project],
    id: &str,
    step_id: &str,
    inputs: &BTreeMap<String, String>,
) -> Result<String, AppError> {
    let p = pipeline(projects, id)?;
    if let Some(first) = problems(projects, &p).first() {
        return Err(AppError::Invalid(format!("Fix this first: {first}")));
    }
    let step = p
        .def
        .steps
        .iter()
        .find(|s| s.id == step_id)
        .ok_or_else(|| AppError::NotFound(format!("step {step_id}")))?;
    let mut fields = BTreeMap::new();
    for earlier in super::ancestors(&p.def, step_id) {
        if let Some(f) = last_fields(conn, id, earlier, inputs)? {
            fields.insert(earlier.to_string(), f);
        }
    }
    let mut only = step.clone();
    only.after = Vec::new();
    for v in only.inputs.values_mut() {
        *v = fill_earlier(v, &fields).map_err(AppError::Invalid)?;
    }
    if let Some(c) = only.gate.condition.take() {
        let got = fields.get(&c.step).and_then(|f| f.get(&c.field));
        if !c.passes(got.map(String::as_str)) {
            return Err(AppError::Invalid(format!(
                "Its condition doesn't pass on {}'s last run ({} is {}).",
                c.step,
                c.field,
                got.map_or("missing".into(), |g| format!("\"{g}\""))
            )));
        }
    }
    let mut errors = BTreeMap::new();
    for i in &p.def.inputs {
        let used = only
            .inputs
            .values()
            .any(|v| v.contains(&format!("{{inputs.{}}}", i.name)));
        if used && i.required && inputs.get(&i.name).is_none_or(|v| v.trim().is_empty()) {
            errors.insert(i.name.clone(), format!("{} is needed.", i.label));
        }
    }
    if !errors.is_empty() {
        return Err(AppError::InvalidInputs(errors));
    }
    let def = PipelineDef {
        name: format!("{} · {step_id} only", p.def.name),
        description: p.def.description.clone(),
        inputs: p.def.inputs.clone(),
        steps: vec![only],
    };
    let inputs: BTreeMap<String, String> = inputs
        .iter()
        .map(|(k, v)| (k.clone(), v.trim().to_string()))
        .collect();
    Ok(super::create_run(conn, id, &def, &inputs, None)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_earlier_fields_only_from_a_run_with_the_same_inputs() {
        let dir = tempfile::tempdir().unwrap();
        let conn = crate::db::open(&dir.path().join("t.db")).unwrap();
        let def = PipelineDef {
            name: "P".into(),
            description: None,
            inputs: vec![],
            steps: vec![super::super::tests::step("pickup", &[], &[])],
        };
        for (ticket, wt) in [("DE-1", "/wt/one"), ("DE-2", "/wt/two")] {
            let run_dir = dir.path().join(ticket);
            std::fs::create_dir_all(&run_dir).unwrap();
            std::fs::write(
                run_dir.join(crate::agents::run::RUN_FIELDS),
                format!(r#"{{"worktree":"{wt}"}}"#),
            )
            .unwrap();
            conn.execute(
                "INSERT INTO runs (id, tool_id, trigger, status, inputs_json, log_path)
                 VALUES (?1, 't', 'manual', 'succeeded', '{}', ?2)",
                params![
                    format!("run-{ticket}"),
                    run_dir.join("output.log").to_string_lossy()
                ],
            )
            .unwrap();
            let id = super::super::create_run(
                &conn,
                "pick",
                &def,
                &BTreeMap::from([("ticket".to_string(), ticket.to_string())]),
                None,
            )
            .unwrap();
            super::super::set_step(
                &conn,
                &id,
                "pickup",
                super::super::StepStatus::Succeeded,
                Some(&format!("run-{ticket}")),
                None,
            )
            .unwrap();
        }
        let for_ticket = |t: &str| {
            last_fields(
                &conn,
                "pick",
                "pickup",
                &BTreeMap::from([("ticket".to_string(), t.to_string())]),
            )
            .unwrap()
            .and_then(|f| f.get("worktree").cloned())
        };
        // DE-2 ran last, but DE-1 gets its own worktree.
        assert_eq!(for_ticket("de-1").as_deref(), Some("/wt/one"));
        assert_eq!(for_ticket("DE-2").as_deref(), Some("/wt/two"));
        assert_eq!(for_ticket("DE-3"), None);
    }

    #[test]
    fn fills_in_earlier_steps_and_keeps_the_runs_inputs() {
        let fields = BTreeMap::from([(
            "triage".to_string(),
            BTreeMap::from([("size".to_string(), "S".to_string())]),
        )]);
        assert_eq!(
            fill_earlier("{inputs.ticket} is {triage.size}", &fields).unwrap(),
            "{inputs.ticket} is S"
        );
        assert!(
            fill_earlier("{review.verdict}", &fields)
                .unwrap_err()
                .contains("run the whole pipeline with them first")
        );
    }
}
