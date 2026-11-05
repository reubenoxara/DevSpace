//! Commands for orchestrations: the agents that can orchestrate, starting
//! one, its page, and the user's part (Approve, answers, Allow more, Stop).

use std::path::PathBuf;

use serde::Serialize;
use specta::Type;
use tauri::{AppHandle, Manager};

use crate::agents::{self, Orchestrates};
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::manifest::Registry;
use crate::manifest::command::RunInputs;
use crate::orchestrations::{self, Orchestration};
use crate::paths::AppPaths;
use crate::shell_env::ShellEnv;

/// A runner agent that can be started as an orchestration.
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

fn spawn(app: &AppHandle, id: &str) -> AppResult<()> {
    let exe = std::env::current_exe().map_err(|e| AppError::Io(e.to_string()))?;
    let env = app.state::<ShellEnv>().get();
    orchestrations::spawn(&exe, &app.state::<AppPaths>().db_path(), id, &env)?;
    Ok(())
}

/// Starts an orchestrator with the inputs a run of it takes (client, ticket,
/// its own inputs), checked as the Run form checks them.
#[tauri::command]
#[specta::specta]
pub fn start_orchestration(
    app: AppHandle,
    project_id: String,
    agent_id: String,
    mut inputs: RunInputs,
) -> AppResult<Orchestration> {
    let orchestrator = orchestrators_in(&app)?
        .into_iter()
        .find(|o| o.project_id == project_id && o.agent_id == agent_id)
        .ok_or_else(|| AppError::Invalid(format!("{agent_id} isn't an orchestrator.")))?;
    inputs.env.retain(|k, _| !k.starts_with("DEVSPACE_"));
    let db = app.state::<Db>();
    let (project, tool) = app
        .state::<Registry>()
        .find_tool(&db, &project_id, &agent_id)?;
    crate::manifest::command::build(&tool, &project.clients, &inputs)
        .map_err(AppError::InvalidInputs)?;
    let id = orchestrations::create(
        &*db.lock()?,
        &project_id,
        &agent_id,
        &inputs,
        &orchestrator.orchestrates,
    )?;
    spawn(&app, &id)?;
    orchestrations::get(&*db.lock()?, &id)?
        .ok_or_else(|| AppError::NotFound(format!("orchestration {id}")))
}

#[tauri::command]
#[specta::specta]
pub fn list_orchestrations(app: AppHandle) -> AppResult<Vec<Orchestration>> {
    Ok(orchestrations::list(&*app.state::<Db>().lock()?, 50)?)
}

#[tauri::command]
#[specta::specta]
pub fn get_orchestration(app: AppHandle, id: String) -> AppResult<Orchestration> {
    orchestrations::get(&*app.state::<Db>().lock()?, &id)?
        .ok_or_else(|| AppError::NotFound(format!("orchestration {id}")))
}

/// Approve or Decline a request that publishes, or answer or decline a
/// question. Only from the orchestration's page.
#[tauri::command]
#[specta::specta]
pub fn decide_orchestration_item(
    app: AppHandle,
    id: String,
    position: u32,
    approve: bool,
    answer: Option<String>,
) -> AppResult<()> {
    let ok = orchestrations::decide(
        &*app.state::<Db>().lock()?,
        &id,
        position,
        approve,
        answer.as_deref(),
    )?;
    if !ok {
        return Err(AppError::Invalid("That isn't waiting for you.".into()));
    }
    spawn(&app, &id)
}

/// Raises the caps by as much again as they started at.
#[tauri::command]
#[specta::specta]
pub fn allow_more_orchestration(app: AppHandle, id: String) -> AppResult<()> {
    let o = orchestrations::get(&*app.state::<Db>().lock()?, &id)?
        .ok_or_else(|| AppError::NotFound(format!("orchestration {id}")))?;
    let start = orchestrators_in(&app)?
        .into_iter()
        .find(|x| x.project_id == o.project_id && x.agent_id == o.agent_id)
        .map(|x| x.orchestrates);
    let (spawns, cost) = start.map_or((5, 5.0), |s| (s.max_spawns.max(1), s.max_cost_usd.max(1.0)));
    orchestrations::allow_more(&*app.state::<Db>().lock()?, &id, spawns, cost)?;
    spawn(&app, &id)
}

#[tauri::command]
#[specta::specta]
pub fn stop_orchestration(app: AppHandle, id: String) -> AppResult<()> {
    let conn = app.state::<Db>();
    let conn = conn.lock()?;
    let o = orchestrations::get(&conn, &id)?
        .ok_or_else(|| AppError::NotFound(format!("orchestration {id}")))?;
    if o.status.is_over() {
        return Ok(());
    }
    orchestrations::stop(&conn, &o).map_err(AppError::Invalid)
}
