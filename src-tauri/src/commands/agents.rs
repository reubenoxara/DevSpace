//! Commands for the Agent tab and New agent: runner agents' own files only,
//! checked against the project's `agents` glob each time (`agents::edit`).

use std::path::PathBuf;

use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::agents::allow::{self, RunRefusals};
use crate::agents::edit::{self, AgentChange, AgentFiles, AgentTemplate};
use crate::agents::tools::{self, ToolLibrary};
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::events::ProjectsChanged;
use crate::manifest::Registry;
use crate::paths::AppPaths;
use crate::runs;
use crate::schedule::{self, launchd::Agents};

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
    // Every saved change is a version.
    snapshot(&app, &project_id, &agent_id);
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

/// What deleting an agent did.
#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DeletedAgent {
    /// Where its folder went in the Trash, `~`-shortened.
    pub trashed_to: String,
    /// How many of its schedules were removed.
    pub schedules: u32,
}

/// Moves an agent's folder (with its `out/`: reports, logs, inputs) to the
/// Trash and removes its schedules, so nothing fires for it again. Refused
/// while a run of it is queued or going. Its runs stay in history.
#[tauri::command]
#[specta::specta]
pub async fn delete_agent(
    app: AppHandle,
    project_id: String,
    agent_id: String,
) -> AppResult<DeletedAgent> {
    let (project, manifest) = app
        .state::<Registry>()
        .find_project(&app.state::<Db>(), &project_id)?;
    let dir = edit::folder(&project, &manifest, &agent_id)?;
    let db = app.state::<Db>();
    let schedules = {
        let conn = db.lock()?;
        let going = runs::list(
            &conn,
            &runs::RunFilter {
                project_id: Some(project_id.clone()),
                tool_id: Some(agent_id.clone()),
                statuses: vec![runs::RunStatus::Queued, runs::RunStatus::Running],
                ..Default::default()
            },
            1,
        )?;
        if !going.is_empty() {
            return Err(AppError::Invalid(
                "A run of this agent is going: stop it or let it finish first.".into(),
            ));
        }
        schedule::list(&conn, Some((&project_id, &agent_id)))?
    };
    for s in &schedules {
        app.state::<Agents>().remove(&s.id).map_err(AppError::Io)?;
        schedule::delete(&*db.lock()?, &s.id)?;
    }
    let trashed = crate::trash::move_to_trash(&dir).map_err(AppError::Invalid)?;
    rescan(&app);
    Ok(DeletedAgent {
        trashed_to: crate::paths::tilde(&trashed),
        schedules: schedules.len() as u32,
    })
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

/// A runner agent's run's refused calls, with what Allow offers for each;
/// `None` for other runs.
#[tauri::command]
#[specta::specta]
pub async fn run_refusals(app: AppHandle, id: String) -> AppResult<Option<RunRefusals>> {
    let run = runs::get(&*app.state::<Db>().lock()?, &id)?
        .ok_or_else(|| AppError::NotFound(format!("run {id}")))?;
    if run.argv.get(1).map(String::as_str) != Some(crate::agents::AGENT_ARG) {
        return Ok(None);
    }
    let log = PathBuf::from(&run.log_path);
    let runs_dir = app.state::<AppPaths>().runs_dir();
    let Some(dir) = log.parent().filter(|d| d.starts_with(&runs_dir)) else {
        return Ok(None);
    };
    let kept = allow::read_kept(dir)?;
    let (project, manifest) = app
        .state::<Registry>()
        .find_project(&app.state::<Db>(), &run.project_id)?;
    let root = PathBuf::from(&project.dir);
    let Some(pattern) = manifest.agents.as_deref() else {
        return Ok(None);
    };
    let (found, _) = crate::agents::find(&root, pattern);
    let Some(agent) = found.into_iter().find(|a| a.id == run.tool_id) else {
        return Ok(None);
    };
    let deny = crate::agents::run::deny_paths(&manifest, &root);
    Ok(Some(RunRefusals {
        refused: allow::offers(&agent.def, &kept, &deny),
        project_id: run.project_id,
        agent_id: agent.id,
        agent_name: agent.def.name,
    }))
}

/// What each service a runner agent uses would read from for this repo:
/// for the Run form, under the client picker. Empty for a tool that isn't
/// a runner agent, or a repo DevSpace can't find.
#[tauri::command]
#[specta::specta]
pub fn agent_connector_lines(
    app: AppHandle,
    project_id: String,
    agent_id: String,
    client: String,
) -> AppResult<Vec<crate::agents::connectors::ConnectorLine>> {
    let (project, manifest) = app
        .state::<Registry>()
        .find_project(&app.state::<Db>(), &project_id)?;
    let Some(pattern) = manifest.agents.as_deref() else {
        return Ok(Vec::new());
    };
    let root = PathBuf::from(&project.dir);
    let (found, _) = crate::agents::find(&root, pattern);
    let Some(agent) = found.into_iter().find(|a| a.id == agent_id) else {
        return Ok(Vec::new());
    };
    if agent.def.connectors.is_empty() || client.trim().is_empty() {
        return Ok(Vec::new());
    }
    let Ok(client) = crate::agents::run::Client::load(&manifest, &root, client.trim()) else {
        return Ok(Vec::new());
    };
    Ok(crate::agents::connectors::lines_for(&agent.def, &client))
}

/// The project's agents' folder, and its agents, for the tool library.
fn agents_root(
    app: &AppHandle,
    project_id: &str,
) -> AppResult<(PathBuf, Vec<crate::agents::Found>)> {
    let (project, manifest) = app
        .state::<Registry>()
        .find_project(&app.state::<Db>(), project_id)?;
    let pattern = manifest
        .agents
        .as_deref()
        .ok_or_else(|| AppError::Invalid("Tools are for projects with runner agents.".into()))?;
    let root = PathBuf::from(&project.dir);
    let (found, _) = crate::agents::find(&root, pattern);
    Ok((root, found))
}

/// The custom tools beside a project's agents, with who uses each.
#[tauri::command]
#[specta::specta]
pub fn tool_library(app: AppHandle, project_id: String) -> AppResult<ToolLibrary> {
    let (root, found) = agents_root(&app, &project_id)?;
    Ok(tools::library(&root, &found)?)
}

/// Creates, changes or (with no text) deletes a tool, checked against the
/// version it was opened at (`missing` for a new one).
#[tauri::command]
#[specta::specta]
pub fn save_tool(
    app: AppHandle,
    project_id: String,
    file: String,
    version: String,
    text: Option<String>,
) -> AppResult<ToolLibrary> {
    let (root, found) = agents_root(&app, &project_id)?;
    tools::save(&root, &file, &version, text.as_deref())?;
    Ok(tools::library(&root, &found)?)
}

/// The connectors runner agents can read with, each client's login (set or
/// missing, never the values) and which agents use them.
#[tauri::command]
#[specta::specta]
pub fn connector_library(
    app: AppHandle,
    project_id: String,
) -> AppResult<Vec<crate::agents::connectors::ConnectorInfo>> {
    let (project, manifest) = app
        .state::<Registry>()
        .find_project(&app.state::<Db>(), &project_id)?;
    let (root, found) = agents_root(&app, &project_id)?;
    Ok(crate::agents::connectors::library(
        &manifest,
        &root,
        &project.clients,
        &found,
    ))
}

/// One harmless read with a client's login, to check a connector works.
#[tauri::command]
#[specta::specta]
pub async fn test_connector(
    app: AppHandle,
    project_id: String,
    service: crate::agents::Service,
    client: String,
) -> AppResult<String> {
    let (_, manifest) = app
        .state::<Registry>()
        .find_project(&app.state::<Db>(), &project_id)?;
    let (root, _) = agents_root(&app, &project_id)?;
    crate::agents::connectors::test(&manifest, &root, service, &client).map_err(AppError::Invalid)
}

/// Duplicate as variant: a copy of an agent to try something else beside it.
#[tauri::command]
#[specta::specta]
pub fn duplicate_agent(
    app: AppHandle,
    project_id: String,
    agent_id: String,
    new_id: String,
    name: String,
) -> AppResult<AgentFiles> {
    let (project, manifest) = app
        .state::<Registry>()
        .find_project(&app.state::<Db>(), &project_id)?;
    let files = edit::duplicate(&project, &manifest, &agent_id, &new_id, &name)?;
    snapshot(&app, &project_id, &new_id);
    rescan(&app);
    Ok(files)
}

/// Keeps the agent as it is now as a version (nothing when it's unchanged).
fn snapshot(app: &AppHandle, project_id: &str, agent_id: &str) {
    if let Ok((root, found)) = agents_root(app, project_id)
        && let Some(agent) = found.iter().find(|a| a.id == agent_id)
    {
        let store = app.state::<AppPaths>().data_dir.join("agent-versions");
        let _ = crate::agents::versions::snapshot(&store, agent, &root);
    }
}

/// One version with the runs that ran it, newest first.
#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct VersionRuns {
    #[serde(flatten)]
    pub version: crate::agents::versions::Version,
    pub runs: Vec<String>,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AgentVersions {
    /// The version the agent's files are now.
    pub current: String,
    pub versions: Vec<VersionRuns>,
}

/// An agent's versions, with the runs of each.
#[tauri::command]
#[specta::specta]
pub fn agent_versions(
    app: AppHandle,
    project_id: String,
    agent_id: String,
) -> AppResult<AgentVersions> {
    let (root, found) = agents_root(&app, &project_id)?;
    let agent = found
        .iter()
        .find(|a| a.id == agent_id)
        .ok_or_else(|| AppError::NotFound(format!("agent {agent_id}")))?;
    let current = crate::agents::versions::hash(&crate::agents::versions::contents(agent, &root));
    let store = app.state::<AppPaths>().data_dir.join("agent-versions");
    let _ = crate::agents::versions::snapshot(&store, agent, &root);
    let runs_dir = app.state::<AppPaths>().runs_dir();
    let mut by_version: std::collections::HashMap<String, Vec<String>> = Default::default();
    for (id, log) in runs::log_paths_for_tool(&*app.state::<Db>().lock()?, &project_id, &agent_id)?
    {
        let log = PathBuf::from(log);
        if let Some(dir) = log.parent().filter(|d| d.starts_with(&runs_dir))
            && let Some(v) = crate::agents::versions::of_run(dir)
        {
            by_version.entry(v).or_default().push(id);
        }
    }
    Ok(AgentVersions {
        current,
        versions: crate::agents::versions::list(&store, &agent_id)
            .into_iter()
            .map(|version| VersionRuns {
                runs: by_version.remove(&version.hash).unwrap_or_default(),
                version,
            })
            .collect(),
    })
}

/// One version's files, to compare or restore.
#[tauri::command]
#[specta::specta]
pub fn agent_version_files(
    app: AppHandle,
    agent_id: String,
    hash: String,
) -> AppResult<Vec<crate::agents::versions::VersionFile>> {
    let store = app.state::<AppPaths>().data_dir.join("agent-versions");
    crate::agents::versions::files(&store, &agent_id, &hash).map_err(AppError::NotFound)
}
