//! Commands for orchestrator steps: the agents that can orchestrate (for the
//! pipeline editor), and the user's part in an orchestrator step on a
//! pipeline run's page (Approve, answers, Allow more).

use std::path::PathBuf;

use serde::Serialize;
use specta::Type;
use tauri::{AppHandle, Manager};

use crate::agents::{self, Orchestrates};
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::manifest::Registry;
use crate::orchestrations::{self, Orchestration};
use crate::pipelines::{self, PipelineStatus, StepStatus};

/// A runner agent that can be an orchestrator step.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Orchestrator {
    pub project_id: String,
    pub agent_id: String,
    pub name: String,
    pub orchestrates: Orchestrates,
}

fn orchestrators_in(app: &AppHandle) -> AppResult<Vec<Orchestrator>> {
    let projects = app.state::<Registry>().get_or_scan(&app.state::<Db>())?;
    let mut out = Vec::new();
    for p in projects.iter().filter(|p| p.errors.is_empty()) {
        let Some(pattern) = p.manifest.as_ref().and_then(|m| m.agents.as_deref()) else {
            continue;
        };
        let (found, _) = agents::find(&PathBuf::from(&p.dir), pattern);
        for a in found {
            if let Some(o) = a.def.orchestrates {
                out.push(Orchestrator {
                    project_id: p.id.clone(),
                    agent_id: a.id,
                    name: a.def.name,
                    orchestrates: o,
                });
            }
        }
    }
    Ok(out)
}

#[tauri::command]
#[specta::specta]
pub fn list_orchestrators(app: AppHandle) -> AppResult<Vec<Orchestrator>> {
    orchestrators_in(&app)
}

/// The orchestration of a pipeline run's step, while it's under way.
fn step_orchestration(app: &AppHandle, run_id: &str, step_id: &str) -> AppResult<Orchestration> {
    let run = pipelines::get_run(&*app.state::<Db>().lock()?, run_id)?
        .ok_or_else(|| AppError::NotFound(format!("pipeline run {run_id}")))?;
    if run.status == PipelineStatus::Stopped {
        return Err(AppError::Invalid("The pipeline was stopped.".into()));
    }
    let step = run
        .steps
        .into_iter()
        .find(|s| s.step_id == step_id)
        .ok_or_else(|| AppError::NotFound(format!("step {step_id}")))?;
    if !matches!(step.status, StepStatus::Running | StepStatus::Asking) {
        return Err(AppError::Invalid("That step isn't under way.".into()));
    }
    step.orchestration
        .ok_or_else(|| AppError::Invalid(format!("{step_id} isn't an orchestrator step.")))
}

/// The step goes on: it's running again and its coordinator starts.
fn carry_on(app: &AppHandle, run_id: &str, step_id: &str, o: &Orchestration) -> AppResult<()> {
    {
        let conn = app.state::<Db>();
        let conn = conn.lock()?;
        pipelines::set_step(
            &conn,
            run_id,
            step_id,
            StepStatus::Running,
            o.latest_run(),
            None,
        )?;
        pipelines::set_status(&conn, run_id, PipelineStatus::Running)?;
    }
    super::pipelines::spawn(app, run_id)
}

/// Approve or Decline a request that publishes, or answer or decline a
/// question, in an orchestrator step. Only from the pipeline run's page.
#[tauri::command]
#[specta::specta]
pub fn decide_step_request(
    app: AppHandle,
    run_id: String,
    step_id: String,
    position: u32,
    approve: bool,
    answer: Option<String>,
) -> AppResult<()> {
    let o = step_orchestration(&app, &run_id, &step_id)?;
    let ok = orchestrations::decide(
        &*app.state::<Db>().lock()?,
        &o.id,
        position,
        approve,
        answer.as_deref(),
    )?;
    if !ok {
        return Err(AppError::Invalid("That isn't waiting for you.".into()));
    }
    carry_on(&app, &run_id, &step_id, &o)
}

/// Raises an orchestrator step's caps by as much again as they started at.
#[tauri::command]
#[specta::specta]
pub fn allow_more_step(app: AppHandle, run_id: String, step_id: String) -> AppResult<()> {
    let o = step_orchestration(&app, &run_id, &step_id)?;
    if !o.capped() {
        return Err(AppError::Invalid("It isn't at its caps.".into()));
    }
    let start = orchestrators_in(&app)?
        .into_iter()
        .find(|x| x.project_id == o.project_id && x.agent_id == o.agent_id)
        .map(|x| x.orchestrates);
    let (spawns, cost) = start.map_or((5, 5.0), |s| (s.max_spawns.max(1), s.max_cost_usd.max(1.0)));
    orchestrations::allow_more(&*app.state::<Db>().lock()?, &o.id, spawns, cost)?;
    carry_on(&app, &run_id, &step_id, &o)
}
