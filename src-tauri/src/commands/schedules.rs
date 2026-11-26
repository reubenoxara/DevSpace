//! Commands for schedules: the editor on the tool page and the Schedules page.

use serde::Serialize;
use specta::Type;
use tauri::{AppHandle, Manager};

use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::manifest::Registry;
use crate::manifest::command;
use crate::paths::home_dir;
use crate::pipelines::{self, PipelineStatus};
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
    /// A pipeline's schedule: the pipeline's name now, or `None` if its
    /// file is gone.
    pub pipeline_name: Option<String>,
    /// A pipeline's schedule: the newest pipeline run it started.
    pub last_pipeline_run: Option<PipelineRunBrief>,
    /// Whether its LaunchAgent is in place: `needsRepair` means it won't fire as shown.
    pub agent: AgentState,
}

/// A pipeline run in a schedule's row.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PipelineRunBrief {
    pub id: String,
    pub status: PipelineStatus,
    pub created_at: String,
    pub reason: Option<String>,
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
    let (last_run, last_pipeline_run) = {
        let db = app.state::<Db>();
        let conn = db.lock()?;
        (
            schedule::last_run(&conn, &schedule.id)?,
            pipelines::start::schedule_last_run(&conn, &schedule.id)?.map(|r| PipelineRunBrief {
                id: r.id,
                status: r.status,
                created_at: r.created_at,
                reason: r.reason,
            }),
        )
    };
    let pipeline_name = schedule.pipeline.as_ref().and_then(|t| {
        pipelines::start::pipeline(&projects, &t.id)
            .ok()
            .map(|p| p.def.name)
    });
    let agent = app.state::<Agents>().state(&schedule, env);
    Ok(ScheduleView {
        tool_name,
        project_name: project.map(|p| p.name.clone()),
        last_run,
        pipeline_name,
        last_pipeline_run,
        agent,
        schedule,
    })
}

fn get_view(app: &AppHandle, id: &str) -> AppResult<ScheduleView> {
    let schedule = schedule::get(&*app.state::<Db>().lock()?, id)?
        .ok_or_else(|| AppError::NotFound(format!("schedule {id}")))?;
    view(app, schedule, &plist_env(app))
}

/// Every schedule, one tool's when both ids are given, or one pipeline's.
#[tauri::command]
#[specta::specta]
pub async fn list_schedules(
    app: AppHandle,
    project_id: Option<String>,
    tool_id: Option<String>,
    pipeline_id: Option<String>,
) -> AppResult<Vec<ScheduleView>> {
    let list = {
        let db = app.state::<Db>();
        let conn = db.lock()?;
        runs::reconcile(&conn)?;
        match &pipeline_id {
            Some(p) => schedule::list_for_pipeline(&conn, p)?,
            None => schedule::list(&conn, project_id.as_deref().zip(tool_id.as_deref()))?,
        }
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
    match &input.pipeline {
        Some(target) => check_pipeline(&app, target)?,
        None => {
            let (project, tool) = app.state::<Registry>().find_tool(
                &app.state::<Db>(),
                &input.project_id,
                &input.tool_id,
            )?;
            if tool.interactive {
                return Err(AppError::Invalid(
                    "This tool asks questions while it runs, so it can't run on a schedule.".into(),
                ));
            }
            if tool.confirm.is_some() && !input.confirmed {
                return Err(AppError::Invalid("This tool asks before it runs.".into()));
            }
            command::build(&tool, &project.client_options, &input.inputs)
                .map_err(AppError::InvalidInputs)?;
        }
    }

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

/// A pipeline's schedule must name a pipeline that can start, with its
/// required inputs and a lanes input it has. Steps that publish still wait
/// for Continue on the pipeline run's page, so nothing extra is accepted.
fn check_pipeline(app: &AppHandle, target: &schedule::PipelineTarget) -> AppResult<()> {
    let projects = app.state::<Registry>().get_or_scan(&app.state::<Db>())?;
    let p = pipelines::start::pipeline(&projects, &target.id)?;
    if let Some(first) = pipelines::start::problems(&projects, &p).first() {
        return Err(AppError::Invalid(format!(
            "Fix the pipeline first: {first}"
        )));
    }
    let mut errors = std::collections::BTreeMap::new();
    // A ticket query fills its input when the schedule fires.
    let from_query = target.query.as_ref().map(|q| q.input.as_str());
    for i in &p.def.inputs {
        if i.required
            && Some(i.name.as_str()) != from_query
            && target
                .inputs
                .get(&i.name)
                .is_none_or(|v| v.trim().is_empty())
        {
            errors.insert(i.name.clone(), format!("{} is needed.", i.label));
        }
    }
    if let Some(q) = &target.query {
        if !p.def.inputs.iter().any(|i| i.name == q.input) {
            return Err(AppError::Invalid(format!(
                "The pipeline has no input {} for the tickets.",
                q.input
            )));
        }
        if target
            .inputs
            .get("client")
            .is_none_or(|c| c.trim().is_empty())
        {
            errors.insert(
                "client".into(),
                "A ticket query needs the client whose Jira it reads.".into(),
            );
        }
        if !(1..=crate::pipelines::query::MAX_TICKETS).contains(&q.max) {
            return Err(AppError::Invalid(format!(
                "Pick 1 to {} tickets at a time.",
                crate::pipelines::query::MAX_TICKETS
            )));
        }
    }
    if !errors.is_empty() {
        return Err(AppError::InvalidInputs(errors));
    }
    if let Some(lanes) = &target.lanes
        && !p.def.inputs.iter().any(|i| &i.name == lanes)
    {
        return Err(AppError::Invalid(format!(
            "The pipeline has no input {lanes}."
        )));
    }
    Ok(())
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

/// Moves a schedule to just before or after `target` in the order schedules
/// are listed in. Its LaunchAgent is unchanged.
#[tauri::command]
#[specta::specta]
pub fn move_schedule(app: AppHandle, id: String, target: String, after: bool) -> AppResult<()> {
    if !schedule::move_to(&*app.state::<Db>().lock()?, &id, &target, after)? {
        return Err(AppError::NotFound(format!("schedule {id} or {target}")));
    }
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
