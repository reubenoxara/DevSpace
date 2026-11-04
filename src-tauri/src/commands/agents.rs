//! Commands for the Agent tab and New agent: runner agents' own files only,
//! checked against the project's `agents` glob each time (`agents::edit`).

use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::agents::edit::{self, AgentChange, AgentFiles, AgentTemplate};
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::events::ProjectsChanged;
use crate::manifest::Registry;

/// Rescans so the tool list shows the change at once, as the watcher would.
fn rescan(app: &AppHandle) {
    if app.state::<Registry>().rescan(&app.state::<Db>()).is_ok() {
        let _ = ProjectsChanged.emit(app);
    }
}

/// An agent's files, its form and the guardrails every run of it gets.
#[tauri::command]
#[specta::specta]
pub fn agent_files(app: AppHandle, project_id: String, agent_id: String) -> AppResult<AgentFiles> {
    let (project, manifest) = app
        .state::<Registry>()
        .find_project(&app.state::<Db>(), &project_id)?;
    Ok(edit::read(&project, &manifest, &agent_id)?)
}

/// Writes or removes an agent's files, each opened at the version given.
#[tauri::command]
#[specta::specta]
pub fn save_agent_files(
    app: AppHandle,
    project_id: String,
    agent_id: String,
    changes: Vec<AgentChange>,
) -> AppResult<AgentFiles> {
    let (project, manifest) = app
        .state::<Registry>()
        .find_project(&app.state::<Db>(), &project_id)?;
    let files = edit::save(&project, &manifest, &agent_id, &changes)?;
    if changes.iter().any(|c| c.path == "agent.json") {
        rescan(&app);
    }
    Ok(files)
}

/// Makes a new agent folder from a template.
#[tauri::command]
#[specta::specta]
pub fn create_agent(
    app: AppHandle,
    project_id: String,
    agent_id: String,
    name: String,
    template: AgentTemplate,
) -> AppResult<AgentFiles> {
    let (project, manifest) = app
        .state::<Registry>()
        .find_project(&app.state::<Db>(), &project_id)?;
    let files = edit::create(&project, &manifest, &agent_id, &name, template)?;
    rescan(&app);
    Ok(files)
}

/// Opens one of an agent's files in its default app, or shows it in Finder.
#[tauri::command]
#[specta::specta]
pub fn open_agent_file(
    app: AppHandle,
    project_id: String,
    agent_id: String,
    path: String,
    reveal: bool,
) -> AppResult<()> {
    let (project, manifest) = app
        .state::<Registry>()
        .find_project(&app.state::<Db>(), &project_id)?;
    let file = edit::file_path(&project, &manifest, &agent_id, &path)?;
    let mut cmd = std::process::Command::new("/usr/bin/open");
    if reveal {
        cmd.arg("-R");
    }
    cmd.arg(&file).spawn().map_err(AppError::from)?;
    Ok(())
}
