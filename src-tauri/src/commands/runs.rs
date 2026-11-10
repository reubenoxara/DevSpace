//! Commands for running tools: the Run form, the run view and the Runs page.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::Serialize;
use specta::Type;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager};

use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::manifest::Registry;
use crate::manifest::command::{self, RunInputs};
use crate::manifest::types::ParamType;
use crate::paths::AppPaths;
use crate::runs::history::{self, CleanupReport, HistoryStats, Retention};
use crate::runs::launch::{self, InputPipes, RunEvent, Streams};
use crate::runs::pipe::Frame;
use crate::runs::{self, Run, RunFacets, RunFilter, Trigger};
use crate::shell_env::{ShellEnv, ShellEnvStatus};

/// The resolved login-shell `PATH`, or why it couldn't be read. `refresh` runs the shell again.
#[tauri::command]
#[specta::specta]
pub async fn shell_env_status(app: AppHandle, refresh: bool) -> ShellEnvStatus {
    app.state::<ShellEnv>().status(refresh)
}

#[derive(Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CommandPreview {
    /// The command that would run, or `None` while some inputs aren't valid.
    pub argv: Option<Vec<String>>,
    pub env: BTreeMap<String, String>,
    /// Variables the run would take from DevSpace's clients (`envFromClients`),
    /// by name only: their values are read when the run starts.
    pub from_clients: Vec<String>,
    /// Problems keyed by input name.
    pub errors: BTreeMap<String, String>,
}

/// What the Run form's inputs would run, checked the same way as a real run.
#[tauri::command]
#[specta::specta]
pub async fn preview_command(
    app: AppHandle,
    project_id: String,
    tool_id: String,
    inputs: RunInputs,
) -> AppResult<CommandPreview> {
    let (project, tool) =
        app.state::<Registry>()
            .find_tool(&app.state::<Db>(), &project_id, &tool_id)?;
    Ok(
        match command::build(&tool, &project.client_options, &inputs) {
            Ok(built) => {
                let client = tool
                    .params
                    .iter()
                    .find(|p| p.kind == crate::manifest::types::ParamType::Client)
                    .and_then(|p| match inputs.params.get(&p.name) {
                        Some(command::InputValue::Text(t)) if !t.trim().is_empty() => {
                            Some(t.trim().to_string())
                        }
                        _ => None,
                    });
                let store = crate::clients::Store::in_data_dir(&app.state::<AppPaths>().data_dir);
                CommandPreview {
                    argv: Some(built.argv),
                    from_clients: crate::clients::keys_for_run(
                        &store,
                        &tool.env_from_clients,
                        client.as_deref(),
                    ),
                    env: built.env,
                    errors: BTreeMap::new(),
                }
            }
            Err(errors) => CommandPreview {
                argv: None,
                env: BTreeMap::new(),
                from_clients: Vec::new(),
                errors,
            },
        },
    )
}

/// The inputs this tool was last run with from the app.
#[tauri::command]
#[specta::specta]
pub fn last_inputs(
    app: AppHandle,
    project_id: String,
    tool_id: String,
) -> AppResult<Option<RunInputs>> {
    Ok(runs::last_inputs(
        &*app.state::<Db>().lock()?,
        &project_id,
        &tool_id,
    )?)
}

/// Suggestions for a `file` param: files matching its glob, relative to the tool's folder.
#[tauri::command]
#[specta::specta]
pub async fn list_param_files(
    app: AppHandle,
    project_id: String,
    tool_id: String,
    param: String,
) -> AppResult<Vec<String>> {
    let (project, tool) =
        app.state::<Registry>()
            .find_tool(&app.state::<Db>(), &project_id, &tool_id)?;
    let Some(glob) = tool
        .params
        .iter()
        .find(|p| p.name == param && p.kind == ParamType::File)
        .and_then(|p| p.glob.clone())
    else {
        return Ok(Vec::new());
    };
    let cwd = PathBuf::from(&project.dir).join(tool.cwd.as_deref().unwrap_or("."));
    let pattern = cwd.join(&glob);
    let mut files: Vec<String> = glob::glob(&pattern.to_string_lossy())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|p| p.is_file())
        .filter_map(|p| p.strip_prefix(&cwd).ok().map(|r| r.display().to_string()))
        .collect();
    files.sort();
    Ok(files)
}

/// Starts a run. A tool with `confirm` needs `confirmed`, so a run can't skip
/// its warning by calling the command directly.
#[tauri::command]
#[specta::specta]
pub async fn start_run(
    app: AppHandle,
    project_id: String,
    tool_id: String,
    inputs: RunInputs,
    confirmed: bool,
) -> AppResult<Run> {
    let (project, tool) =
        app.state::<Registry>()
            .find_tool(&app.state::<Db>(), &project_id, &tool_id)?;
    if tool.confirm.is_some() && !confirmed {
        return Err(AppError::Invalid("This tool asks before it runs.".into()));
    }
    let env = app.state::<ShellEnv>().get();
    let exe = std::env::current_exe()?;
    let paths = app.state::<AppPaths>();
    let setup = launch::RunnerSetup {
        exe: &exe,
        db_path: &paths.db_path(),
        runs_dir: &paths.runs_dir(),
        shell_env: &env,
    };
    let db = app.state::<Db>();
    let conn = db.lock()?;
    launch::start(
        &conn,
        &setup,
        &project,
        &tool,
        inputs,
        Trigger::Manual,
        None,
    )
}

#[tauri::command]
#[specta::specta]
pub fn stop_run(app: AppHandle, id: String) -> AppResult<()> {
    app.state::<InputPipes>().forget(&id);
    launch::stop(&*app.state::<Db>().lock()?, &id)
}

#[tauri::command]
#[specta::specta]
pub fn get_run(app: AppHandle, id: String) -> AppResult<Run> {
    let db = app.state::<Db>();
    let conn = db.lock()?;
    runs::reconcile(&conn)?;
    runs::get(&conn, &id)?.ok_or_else(|| AppError::NotFound(format!("run {id}")))
}

/// Newest first, `limit` at a time; pass the last run as `filter.before` for the next page.
#[tauri::command]
#[specta::specta]
pub fn list_runs(app: AppHandle, filter: RunFilter, limit: u32) -> AppResult<Vec<Run>> {
    let db = app.state::<Db>();
    let conn = db.lock()?;
    runs::reconcile(&conn)?;
    Ok(runs::list(&conn, &filter, limit.clamp(1, 500))?)
}

/// The tools and clients that have runs, for the run filters. `project_id`
/// narrows the clients to one project.
#[tauri::command]
#[specta::specta]
pub fn run_facets(app: AppHandle, project_id: Option<String>) -> AppResult<RunFacets> {
    Ok(runs::facets(
        &*app.state::<Db>().lock()?,
        project_id.as_deref(),
    )?)
}

/// Deletes a finished run and its log folder.
#[tauri::command]
#[specta::specta]
pub fn delete_run(app: AppHandle, id: String) -> AppResult<()> {
    let runs_dir = app.state::<AppPaths>().runs_dir();
    match history::delete(&*app.state::<Db>().lock()?, &runs_dir, &id)? {
        history::Deleted::Yes => Ok(()),
        history::Deleted::NotFound => Err(AppError::NotFound(format!("run {id}"))),
        history::Deleted::StillRunning => Err(AppError::Invalid(
            "This run is still going. Stop it before deleting it.".into(),
        )),
    }
}

#[derive(Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct HistorySettings {
    pub retention: Retention,
    pub stats: HistoryStats,
}

#[tauri::command]
#[specta::specta]
pub fn history_settings(app: AppHandle) -> AppResult<HistorySettings> {
    let runs_dir = app.state::<AppPaths>().runs_dir();
    let db = app.state::<Db>();
    let conn = db.lock()?;
    Ok(HistorySettings {
        retention: history::retention(&conn)?,
        stats: history::stats(&conn, &runs_dir)?,
    })
}

/// Saves how much history to keep and cleans up straight away.
#[tauri::command]
#[specta::specta]
pub fn set_retention(app: AppHandle, retention: Retention) -> AppResult<CleanupReport> {
    retention.validate().map_err(AppError::Invalid)?;
    let runs_dir = app.state::<AppPaths>().runs_dir();
    let db = app.state::<Db>();
    let conn = db.lock()?;
    history::set_retention(&conn, &retention)?;
    Ok(history::cleanup(
        &conn,
        &runs_dir,
        &retention,
        history::ORPHAN_AGE,
    )?)
}

/// Streams a run's output and status changes to the run view until it ends.
/// Returns a token for `cancel_stream`, called when the view closes.
#[tauri::command]
#[specta::specta]
pub fn stream_run(app: AppHandle, id: String, on_event: Channel<RunEvent>) -> AppResult<u32> {
    let db_path = app.state::<AppPaths>().db_path();
    Ok(launch::stream(
        &app.state::<Streams>(),
        db_path,
        id,
        move |event| on_event.send(event).is_ok(),
    ))
}

#[tauri::command]
#[specta::specta]
pub fn cancel_stream(app: AppHandle, token: u32) {
    app.state::<Streams>().cancel(token);
}

/// Keystrokes from the run view's terminal.
#[tauri::command]
#[specta::specta]
pub fn send_run_input(app: AppHandle, id: String, data: String) -> AppResult<()> {
    let log_path = run_log_path(&app, &id)?;
    app.state::<InputPipes>()
        .send(&id, &log_path, &Frame::Input(data.into_bytes()))
}

#[tauri::command]
#[specta::specta]
pub fn resize_run(app: AppHandle, id: String, cols: u16, rows: u16) -> AppResult<()> {
    let log_path = run_log_path(&app, &id)?;
    app.state::<InputPipes>().send(
        &id,
        &log_path,
        &Frame::Resize {
            cols: cols.max(20),
            rows: rows.max(5),
        },
    )
}

/// Shows the run's log file in Finder.
#[tauri::command]
#[specta::specta]
pub fn reveal_run_log(app: AppHandle, id: String) -> AppResult<()> {
    let log_path = run_log_path(&app, &id)?;
    std::process::Command::new("/usr/bin/open")
        .arg("-R")
        .arg(&log_path)
        .spawn()?;
    Ok(())
}

/// The report the run kept, for runs of DevSpace's own agents; `None` when it
/// has none (yet).
#[tauri::command]
#[specta::specta]
pub fn run_report(app: AppHandle, id: String) -> AppResult<Option<runs::RunReport>> {
    let log_path = run_log_path(&app, &id)?;
    let Some(dir) = log_path.parent() else {
        return Ok(None);
    };
    Ok(runs::report(dir)?)
}

/// What a runner agent's connectors did in this run (`reads.json`), if
/// it kept a record.
#[tauri::command]
#[specta::specta]
pub fn run_reads(app: AppHandle, id: String) -> AppResult<Option<crate::agents::reads::RunReads>> {
    let log_path = run_log_path(&app, &id)?;
    Ok(log_path.parent().and_then(crate::agents::reads::read))
}

fn run_log_path(app: &AppHandle, id: &str) -> AppResult<PathBuf> {
    let run = runs::get(&*app.state::<Db>().lock()?, id)?
        .ok_or_else(|| AppError::NotFound(format!("run {id}")))?;
    let path = PathBuf::from(run.log_path);
    // Only files DevSpace made: the log must be inside its runs folder.
    if !path.starts_with(app.state::<AppPaths>().runs_dir()) {
        return Err(AppError::Invalid(
            "That log isn't in DevSpace's runs folder.".into(),
        ));
    }
    Ok(path)
}

/// Agent runs going and waiting, with why each waits.
#[tauri::command]
#[specta::specta]
pub fn run_queue(app: AppHandle) -> AppResult<runs::slots::Queue> {
    let conn = app.state::<Db>();
    let conn = conn.lock()?;
    runs::reconcile(&conn)?;
    Ok(runs::slots::queue(&conn)?)
}

#[tauri::command]
#[specta::specta]
pub fn set_run_limits(app: AppHandle, limits: runs::slots::RunLimits) -> AppResult<()> {
    if limits.agents > 50 || limits.per_account > 50 {
        return Err(AppError::Invalid("Keep the limits to 50 or fewer.".into()));
    }
    Ok(runs::slots::set_limits(
        &*app.state::<Db>().lock()?,
        &limits,
    )?)
}

/// Lets an account's queued runs start before its rate limit resets.
#[tauri::command]
#[specta::specta]
pub fn resume_account(app: AppHandle, account: String) -> AppResult<()> {
    Ok(runs::slots::resume(&*app.state::<Db>().lock()?, &account)?)
}
