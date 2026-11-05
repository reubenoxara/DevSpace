//! Commands for pipelines: saving them, starting them, and a pipeline run's
//! page (Continue, Stop, Retry and Skip).

use std::collections::BTreeMap;

use serde::Serialize;
use specta::Type;
use tauri::{AppHandle, Manager};

use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::manifest::types::Tool;
use crate::manifest::{Project, Registry};
use crate::paths::AppPaths;
use crate::pipelines::files::{self, Pipeline};
use crate::pipelines::{self, Fields, PipelineDef, PipelineRun, StepStatus, coordinator};
use crate::shell_env::ShellEnv;

/// A pipeline's file and what's wrong with it now.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PipelineView {
    pub id: String,
    pub project_id: String,
    /// The file, with the home folder as `~`.
    pub file: String,
    pub def: PipelineDef,
    /// The file's version, for saving.
    pub version: String,
    pub updated_at: String,
    /// The file's problems, then `steps.<id>: message` lines; a pipeline
    /// with any can't start.
    pub problems: Vec<String>,
}

fn find_tool(projects: &[Project], project_id: &str, tool_id: &str) -> Option<Tool> {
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

fn view(projects: &[Project], p: Pipeline) -> PipelineView {
    let mut problems = p.file_problems;
    problems.extend(pipelines::validate(&p.def, &|project, tool| {
        find_tool(projects, project, tool)
    }));
    PipelineView {
        id: p.id,
        project_id: p.project_id,
        file: p.file,
        def: p.def,
        version: p.version,
        updated_at: p.updated_at,
        problems,
    }
}

fn projects(app: &AppHandle) -> AppResult<Vec<Project>> {
    app.state::<Registry>().get_or_scan(&app.state::<Db>())
}

fn spawn(app: &AppHandle, run_id: &str) -> AppResult<()> {
    let exe = std::env::current_exe().map_err(|e| AppError::Io(e.to_string()))?;
    let env = app.state::<ShellEnv>().get();
    coordinator::spawn(&exe, &app.state::<AppPaths>().db_path(), run_id, &env)?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn list_pipelines(app: AppHandle) -> AppResult<Vec<PipelineView>> {
    let projects = projects(&app)?;
    let list = files::list(&files::folders(&projects));
    Ok(list.into_iter().map(|p| view(&projects, p)).collect())
}

fn pipeline(projects: &[Project], id: &str) -> AppResult<Pipeline> {
    files::get(&files::folders(projects), id)
        .ok_or_else(|| AppError::NotFound(format!("pipeline {id}")))
}

#[tauri::command]
#[specta::specta]
pub fn get_pipeline(app: AppHandle, id: String) -> AppResult<PipelineView> {
    let projects = projects(&app)?;
    let p = pipeline(&projects, &id)?;
    Ok(view(&projects, p))
}

/// Saves a pipeline's file, problems and all, so a half-built one isn't
/// lost; it can't start until they're fixed. `version` is the one the editor
/// opened (none for a new pipeline, which gets a file named after it).
#[tauri::command]
#[specta::specta]
pub fn save_pipeline(
    app: AppHandle,
    id: Option<String>,
    def: PipelineDef,
    version: Option<String>,
) -> AppResult<PipelineView> {
    let projects = projects(&app)?;
    let folders = files::folders(&projects);
    let id = files::save(&folders, id.as_deref(), &def, version.as_deref())?;
    let p = pipeline(&projects, &id)?;
    Ok(view(&projects, p))
}

/// Moves a pipeline's file to the Trash.
#[tauri::command]
#[specta::specta]
pub fn delete_pipeline(app: AppHandle, id: String) -> AppResult<()> {
    let projects = projects(&app)?;
    files::delete(&files::folders(&projects), &id)?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
/// Starts a pipeline. With `lanes` naming an input, one pipeline run starts
/// per value of that input (split at commas and spaces), each with its own
/// gates, sharing a batch; the first is returned.
pub fn start_pipeline(
    app: AppHandle,
    id: String,
    inputs: BTreeMap<String, String>,
    lanes: Option<String>,
) -> AppResult<PipelineRun> {
    let projects = projects(&app)?;
    let run_ids = {
        let conn = app.state::<Db>();
        let conn = conn.lock()?;
        let v = view(&projects, pipeline(&projects, &id)?);
        if let Some(first) = v.problems.first() {
            return Err(AppError::Invalid(format!("Fix this first: {first}")));
        }
        let mut errors = BTreeMap::new();
        for i in &v.def.inputs {
            if i.required && inputs.get(&i.name).is_none_or(|v| v.trim().is_empty()) {
                errors.insert(i.name.clone(), format!("{} is needed.", i.label));
            }
        }
        if !errors.is_empty() {
            return Err(AppError::InvalidInputs(errors));
        }
        let inputs: BTreeMap<String, String> = inputs
            .into_iter()
            .filter(|(k, _)| v.def.inputs.iter().any(|i| &i.name == k))
            .map(|(k, v)| (k, v.trim().to_string()))
            .collect();
        let values = match &lanes {
            Some(name) => {
                if !v.def.inputs.iter().any(|i| &i.name == name) {
                    return Err(AppError::Invalid(format!(
                        "The pipeline has no input {name}."
                    )));
                }
                pipelines::lane_values(inputs.get(name).map_or("", String::as_str))
            }
            None => vec![],
        };
        if values.len() > 20 {
            return Err(AppError::Invalid("At most 20 lanes at once.".into()));
        }
        match (&lanes, values.len()) {
            (Some(name), n) if n > 1 => {
                let batch = crate::runs::new_id();
                let mut ids = Vec::new();
                for value in values {
                    let mut lane = inputs.clone();
                    lane.insert(name.clone(), value);
                    ids.push(pipelines::create_run(
                        &conn,
                        &id,
                        &v.def,
                        &lane,
                        Some(&batch),
                    )?);
                }
                ids
            }
            _ => vec![pipelines::create_run(&conn, &id, &v.def, &inputs, None)?],
        }
    };
    for run_id in &run_ids {
        spawn(&app, run_id)?;
    }
    let first = &run_ids[0];
    pipelines::get_run(&*app.state::<Db>().lock()?, first)?
        .ok_or_else(|| AppError::NotFound(format!("pipeline run {first}")))
}

/// Continue on every waiting step of the lanes started with this one: the
/// lanes that passed their earlier steps. Returns how many continued.
#[tauri::command]
#[specta::specta]
pub fn continue_lanes(app: AppHandle, batch_id: String) -> AppResult<u32> {
    let lanes = pipelines::batch(&*app.state::<Db>().lock()?, &batch_id)?;
    let mut n = 0;
    for lane in lanes {
        let mut any = false;
        for s in lane
            .steps
            .iter()
            .filter(|s| s.status == StepStatus::Waiting)
        {
            if pipelines::continue_step(&*app.state::<Db>().lock()?, &lane.id, &s.step_id)? {
                n += 1;
                any = true;
            }
        }
        if any {
            spawn(&app, &lane.id)?;
        }
    }
    Ok(n)
}

/// The lanes started with a pipeline run, oldest first.
#[tauri::command]
#[specta::specta]
pub fn pipeline_lanes(app: AppHandle, batch_id: String) -> AppResult<Vec<PipelineRun>> {
    Ok(pipelines::batch(&*app.state::<Db>().lock()?, &batch_id)?)
}

#[tauri::command]
#[specta::specta]
pub fn list_pipeline_runs(
    app: AppHandle,
    pipeline_id: Option<String>,
) -> AppResult<Vec<PipelineRun>> {
    Ok(pipelines::list_runs(
        &*app.state::<Db>().lock()?,
        pipeline_id.as_deref(),
        50,
    )?)
}

/// One step on a pipeline run's page.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StepView {
    pub step_id: String,
    /// The tool's name, or its id if it's gone.
    pub tool_name: String,
    pub publishes: bool,
    /// The tool names a preview of what it would publish
    /// (`read_tool_preview`).
    pub preview: bool,
    /// What a finished step offers later steps.
    pub fields: Fields,
    /// For a waiting step: the command it will run.
    pub command: Option<Vec<String>>,
    /// Why the command can't be worked out yet.
    pub command_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PipelineRunView {
    pub run: PipelineRun,
    pub steps: Vec<StepView>,
}

#[tauri::command]
#[specta::specta]
pub fn pipeline_run_view(app: AppHandle, id: String) -> AppResult<PipelineRunView> {
    let projects = projects(&app)?;
    let conn = app.state::<Db>();
    let conn = conn.lock()?;
    let run = pipelines::get_run(&conn, &id)?
        .ok_or_else(|| AppError::NotFound(format!("pipeline run {id}")))?;
    let mut fields: BTreeMap<String, Fields> = BTreeMap::new();
    for s in &run.steps {
        if s.status == StepStatus::Succeeded
            && let Some(r) = s
                .run_id
                .as_deref()
                .and_then(|r| crate::runs::get(&conn, r).ok().flatten())
        {
            fields.insert(s.step_id.clone(), pipelines::fields_of(&r));
        }
    }
    let steps = run
        .def
        .steps
        .iter()
        .map(|step| {
            let tool = find_tool(&projects, &step.project_id, &step.tool_id);
            let waiting = run
                .steps
                .iter()
                .any(|s| s.step_id == step.id && s.status == StepStatus::Waiting);
            let (command, command_error) = match (&tool, waiting) {
                (Some(t), true) => {
                    let clients = projects
                        .iter()
                        .find(|p| p.id == step.project_id)
                        .map(|p| p.clients.clone())
                        .unwrap_or_default();
                    match pipelines::run_inputs(step, t, &run.inputs, &fields).and_then(|i| {
                        crate::manifest::command::build(t, &clients, &i).map_err(|e| {
                            e.into_iter()
                                .map(|(k, v)| format!("{k}: {v}"))
                                .collect::<Vec<_>>()
                                .join(" ")
                        })
                    }) {
                        Ok(b) => (Some(b.argv), None),
                        Err(e) => (None, Some(e)),
                    }
                }
                _ => (None, None),
            };
            StepView {
                step_id: step.id.clone(),
                tool_name: tool
                    .as_ref()
                    .map_or(step.tool_id.clone(), |t| t.name.clone()),
                publishes: tool.as_ref().is_some_and(|t| t.publishes),
                preview: tool.as_ref().is_some_and(|t| t.preview.is_some()),
                fields: fields.get(&step.id).cloned().unwrap_or_default(),
                command,
                command_error,
            }
        })
        .collect();
    Ok(PipelineRunView { run, steps })
}

fn run_of(app: &AppHandle, id: &str) -> AppResult<PipelineRun> {
    pipelines::get_run(&*app.state::<Db>().lock()?, id)?
        .ok_or_else(|| AppError::NotFound(format!("pipeline run {id}")))
}

/// Continue on a waiting step: the only way a gate opens, and only from the
/// pipeline run's page.
#[tauri::command]
#[specta::specta]
pub fn continue_pipeline_step(app: AppHandle, run_id: String, step_id: String) -> AppResult<()> {
    let ok = pipelines::continue_step(&*app.state::<Db>().lock()?, &run_id, &step_id)?;
    if !ok {
        return Err(AppError::Invalid("That step isn't waiting.".into()));
    }
    spawn(&app, &run_id)
}

#[tauri::command]
#[specta::specta]
pub fn stop_pipeline_run(app: AppHandle, run_id: String) -> AppResult<()> {
    let run = run_of(&app, &run_id)?;
    if run.status.is_over() {
        return Ok(());
    }
    coordinator::stop(&*app.state::<Db>().lock()?, &run).map_err(AppError::Invalid)
}

#[tauri::command]
#[specta::specta]
pub fn retry_pipeline_step(app: AppHandle, run_id: String, step_id: String) -> AppResult<()> {
    reopen(&app, &run_id, &step_id, false)
}

#[tauri::command]
#[specta::specta]
pub fn skip_pipeline_step(app: AppHandle, run_id: String, step_id: String) -> AppResult<()> {
    reopen(&app, &run_id, &step_id, true)
}

fn reopen(app: &AppHandle, run_id: &str, step_id: &str, skip: bool) -> AppResult<()> {
    let run = run_of(app, run_id)?;
    if !pipelines::reopen_step(&*app.state::<Db>().lock()?, &run, step_id, skip)? {
        return Err(AppError::Invalid(
            "Only a failed step of a pipeline that wasn't stopped can be retried or skipped."
                .into(),
        ));
    }
    spawn(app, run_id)
}
