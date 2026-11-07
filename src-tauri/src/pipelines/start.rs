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

/// A pipeline's file problems, then its definition's.
pub fn problems(projects: &[Project], p: &Pipeline) -> Vec<String> {
    let mut problems = p.file_problems.clone();
    problems.extend(super::validate(&p.def, &|project, tool| {
        find_tool(projects, project, tool)
    }));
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
