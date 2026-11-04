//! Commands for the Agent view: a project's agent sessions, from the logs its
//! manifest's `agentLogs` names. Logs are read from disk only; nothing about
//! them is stored.

use tauri::{AppHandle, Manager};

use crate::agentlogs::sessions::{self, AgentLogs, AgentSession};
use crate::db::Db;
use crate::error::AppResult;
use crate::manifest::Registry;

/// A project's agent sessions, newest first, each matched to the run that
/// wrote it. With `run_id`, only that run's sessions.
#[tauri::command]
#[specta::specta]
pub async fn list_agent_sessions(
    app: AppHandle,
    project_id: String,
    run_id: Option<String>,
) -> AppResult<Vec<AgentSession>> {
    let db = app.state::<Db>();
    let (project, manifest) = app.state::<Registry>().find_project(&db, &project_id)?;
    let runs = crate::runs::windows(&*db.lock()?, &project_id)?;
    let mut list = sessions::list(&app.state::<AgentLogs>(), &project, &manifest, &runs);
    if let Some(run_id) = run_id {
        list.retain(|s| s.run_id.as_deref() == Some(run_id.as_str()));
    }
    Ok(list)
}
