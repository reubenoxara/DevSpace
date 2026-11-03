//! Commands for schedules: the editor on the tool page and the Schedules page.

use serde::Serialize;
use specta::Type;
use tauri::{AppHandle, Manager};

use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::manifest::Registry;
use crate::manifest::command;
use crate::paths::home_dir;
use crate::runs::{self, Run};
use crate::schedule::launchd::{AgentState, Agents, PlistEnv, RepairReport};
use crate::schedule::{self, Schedule, ScheduleInput};
use crate::shell_env::ShellEnv;

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleView {
    pub schedule: Schedule,
    /// The tool's name now, or `None` if no manifest has it any more.
    pub tool_name: Option<String>,
    pub project_name: Option<String>,
    pub last_run: Option<Run>,
    /// Whether its LaunchAgent is in place: `needsRepair` means it won't fire as shown.
    pub agent: AgentState,
}

fn plist_env(app: &AppHandle) -> PlistEnv {
    let env = app.state::<ShellEnv>().get();
    PlistEnv {
        path: env
            .get("PATH")
            .cloned()
            .unwrap_or_else(|| "/usr/bin:/bin:/usr/sbin:/sbin".into()),
        shell: std::env::var("SHELL")
            .ok()
            .or_else(|| env.get("SHELL").cloned())
            .unwrap_or_else(|| "/bin/zsh".into()),
        home: home_dir().to_string_lossy().into_owned(),
    }
}

fn view(app: &AppHandle, schedule: Schedule, env: &PlistEnv) -> AppResult<ScheduleView> {
    let projects = app.state::<Registry>().get_or_scan(&app.state::<Db>())?;
    let project = projects.iter().find(|p| p.id == schedule.project_id);
    let tool_name = project
        .and_then(|p| p.manifest.as_ref())
        .and_then(|m| m.tools.iter().find(|t| t.id == schedule.tool_id))
        .map(|t| t.name.clone());
    let last_run = schedule::last_run(&*app.state::<Db>().lock()?, &schedule.id)?;
    let agent = app.state::<Agents>().state(&schedule, env);
    Ok(ScheduleView {
        tool_name,
        project_name: project.map(|p| p.name.clone()),
        last_run,
        agent,
        schedule,
    })
}

fn get_view(app: &AppHandle, id: &str) -> AppResult<ScheduleView> {
    let schedule = schedule::get(&*app.state::<Db>().lock()?, id)?
        .ok_or_else(|| AppError::NotFound(format!("schedule {id}")))?;
    view(app, schedule, &plist_env(app))
}

/// Every schedule, or one tool's when both ids are given.
#[tauri::command]
#[specta::specta]
pub async fn list_schedules(
    app: AppHandle,
    project_id: Option<String>,
    tool_id: Option<String>,
) -> AppResult<Vec<ScheduleView>> {
    let list = {
        let db = app.state::<Db>();
        let conn = db.lock()?;
        runs::reconcile(&conn)?;
        schedule::list(&conn, project_id.as_deref().zip(tool_id.as_deref()))?
    };
    let env = plist_env(&app);
    list.into_iter().map(|s| view(&app, s, &env)).collect()
}

/// Creates or updates a schedule and writes its LaunchAgent. The inputs are
/// checked like a run's; a tool with `confirm` needs `confirmed`, and tools
/// that ask questions can't be scheduled.
#[tauri::command]
#[specta::specta]
pub async fn save_schedule(app: AppHandle, input: ScheduleInput) -> AppResult<ScheduleView> {
    input.shape.validate().map_err(AppError::Invalid)?;
    let (project, tool) =
        app.state::<Registry>()
            .find_tool(&app.state::<Db>(), &input.project_id, &input.tool_id)?;
    if tool.interactive {
        return Err(AppError::Invalid(
            "This tool asks questions while it runs, so it can't run on a schedule.".into(),
        ));
    }
    if tool.confirm.is_some() && !input.confirmed {
        return Err(AppError::Invalid("This tool asks before it runs.".into()));
    }
    command::build(&tool, &project.clients, &input.inputs).map_err(AppError::InvalidInputs)?;

    let (id, saved) = {
        let db = app.state::<Db>();
        let conn = db.lock()?;
        let id = schedule::save(&conn, &input)?;
        let saved = schedule::get(&conn, &id)?.ok_or_else(|| AppError::NotFound(id.clone()))?;
        (id, saved)
    };
    let env = plist_env(&app);
    if let Err(e) = app.state::<Agents>().apply(&saved, &env) {
        // A new schedule that launchd won't take isn't kept.
        if input.id.is_none() {
            schedule::delete(&*app.state::<Db>().lock()?, &id)?;
        }
        return Err(AppError::Io(format!(
            "launchd didn't accept the schedule: {e}"
        )));
    }
    view(&app, saved, &env)
}

#[tauri::command]
#[specta::specta]
pub async fn set_schedule_enabled(
    app: AppHandle,
    id: String,
    enabled: bool,
) -> AppResult<ScheduleView> {
    let saved = {
        let db = app.state::<Db>();
        let conn = db.lock()?;
        if !schedule::set_enabled(&conn, &id, enabled)? {
            return Err(AppError::NotFound(format!("schedule {id}")));
        }
        schedule::get(&conn, &id)?.ok_or_else(|| AppError::NotFound(id.clone()))?
    };
    let env = plist_env(&app);
    app.state::<Agents>()
        .apply(&saved, &env)
        .map_err(AppError::Io)?;
    view(&app, saved, &env)
}

/// Removes its LaunchAgent, then the schedule. Its runs stay in history.
#[tauri::command]
#[specta::specta]
pub async fn delete_schedule(app: AppHandle, id: String) -> AppResult<()> {
    app.state::<Agents>().remove(&id).map_err(AppError::Io)?;
    schedule::delete(&*app.state::<Db>().lock()?, &id)?;
    Ok(())
}

/// Fires the schedule's LaunchAgent now, the way launchd would at its time.
#[tauri::command]
#[specta::specta]
pub async fn run_schedule_now(app: AppHandle, id: String) -> AppResult<()> {
    let view = get_view(&app, &id)?;
    if !view.schedule.enabled {
        return Err(AppError::Invalid("Turn the schedule on to run it.".into()));
    }
    let agents = app.state::<Agents>();
    if view.agent == AgentState::NeedsRepair {
        agents
            .apply(&view.schedule, &plist_env(&app))
            .map_err(AppError::Io)?;
    }
    agents.run_now(&id).map_err(AppError::Io)
}

/// The end of what the schedule printed when it fired (one line each time).
#[tauri::command]
#[specta::specta]
pub fn schedule_log(app: AppHandle, id: String) -> AppResult<String> {
    if !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(AppError::NotFound(format!("schedule {id}")));
    }
    let text = std::fs::read_to_string(app.state::<Agents>().log_path(&id)).unwrap_or_default();
    let start = text.len().saturating_sub(16 * 1024);
    let start = (start..text.len())
        .find(|&i| text.is_char_boundary(i))
        .unwrap_or(text.len());
    Ok(text[start..].to_string())
}

/// Makes the LaunchAgents match the schedules; run at start-up.
pub fn repair_agents(app: &AppHandle) -> AppResult<RepairReport> {
    let schedules = schedule::list(&*app.state::<Db>().lock()?, None)?;
    Ok(app.state::<Agents>().repair(&schedules, &plist_env(app)))
}
