//! Commands for the Agent view: a project's agent sessions, from the logs its
//! manifest's `agentLogs` names. Logs are read from disk only; nothing about
//! them is stored.

use tauri::{AppHandle, Manager};

use crate::agentlogs::sessions::{self, AgentLogs, AgentSession};
use crate::agentlogs::view::{self, SessionView};
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::manifest::Registry;
use crate::runs::redact::{self, Redactor};
use crate::shell_env::ShellEnv;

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

/// One session for the Agent view: its agents, handoffs, model calls and tool
/// calls. `id` must be one of the project's agent logs; their text has the
/// login-shell environment's and the project's dotenv secrets masked.
#[tauri::command]
#[specta::specta]
pub async fn agent_session(
    app: AppHandle,
    project_id: String,
    id: String,
) -> AppResult<SessionView> {
    let db = app.state::<Db>();
    let (project, manifest) = app.state::<Registry>().find_project(&db, &project_id)?;
    let runs = crate::runs::windows(&*db.lock()?, &project_id)?;
    let (summary, session) =
        sessions::find(&app.state::<AgentLogs>(), &project, &manifest, &runs, &id)
            .ok_or_else(|| AppError::NotFound(format!("agent log {id}")))?;
    let mut secrets = redact::secrets_from_env(app.state::<ShellEnv>().get());
    secrets.extend(redact::secrets_from_files(&crate::config::secret_files(
        &project, &manifest,
    )));
    Ok(view::build(summary, &session, &Redactor::new(secrets)))
}

/// What an agent's latest session used, part by part, for its canvas: counts
/// and names only, never the log's text.
#[tauri::command]
#[specta::specta]
pub async fn agent_last_run(
    app: AppHandle,
    project_id: String,
    agent_id: String,
) -> AppResult<Option<crate::agents::lastrun::LastRun>> {
    let db = app.state::<Db>();
    let (project, manifest) = app.state::<Registry>().find_project(&db, &project_id)?;
    let runs = crate::runs::windows(&*db.lock()?, &project_id)?;
    let logs = app.state::<AgentLogs>();
    let list = sessions::list(&logs, &project, &manifest, &runs);
    let root = std::path::PathBuf::from(&project.dir);
    Ok(crate::agents::lastrun::last_run(&agent_id, &list, |id| {
        logs.session(&root.join(id)).ok()
    }))
}
