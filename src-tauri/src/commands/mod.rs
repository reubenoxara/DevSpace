//! Tauri command handlers. Keep these thin: validate input, call into a
//! module, convert errors to `AppError`.

pub mod accounts;
pub mod agentlogs;
pub mod agents;
pub mod app;
pub mod apps;
pub mod clients;
pub mod config;
pub mod evaluate;
pub mod home;
pub mod orchestrations;
pub mod outputs;
pub mod pipelines;
pub mod plugins;
pub mod runs;
pub mod schedules;
pub mod services;

use std::path::PathBuf;

use serde::Serialize;
use specta::Type;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_specta::Event;

use crate::db::{self, Db};
use crate::error::{AppError, AppResult};
use crate::events::ProjectsChanged;
use crate::manifest::watch::Watcher;
use crate::manifest::{Project, Registry};
use crate::paths::{AppPaths, home_dir};
use crate::workspaces::{self, Workspace};

#[derive(Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    pub data_dir: String,
    pub db_path: String,
    pub schema_version: u32,
}

#[tauri::command]
#[specta::specta]
pub fn app_info(
    app: tauri::AppHandle,
    paths: State<'_, AppPaths>,
    db: State<'_, Db>,
) -> AppResult<AppInfo> {
    let conn = db.lock()?;
    Ok(AppInfo {
        version: app.package_info().version.to_string(),
        data_dir: paths.data_dir.display().to_string(),
        db_path: paths.db_path().display().to_string(),
        schema_version: db::schema_version(&conn)?,
    })
}

#[tauri::command]
#[specta::specta]
pub fn list_workspaces(db: State<'_, Db>) -> AppResult<Vec<Workspace>> {
    Ok(workspaces::list(&*db.lock()?)?)
}

/// Opens the native folder picker and adds the chosen folder. `None` when cancelled.
/// A file the user picks on this Mac, e.g. for an agent's file input.
#[tauri::command]
#[specta::specta]
pub async fn pick_file(app: AppHandle, title: String) -> AppResult<Option<String>> {
    let picked = app
        .dialog()
        .file()
        .set_title(&title)
        .set_directory(home_dir())
        .blocking_pick_file();
    let Some(picked) = picked else {
        return Ok(None);
    };
    let path = picked
        .into_path()
        .map_err(|e| AppError::Invalid(e.to_string()))?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

#[tauri::command]
#[specta::specta]
pub async fn pick_workspace(app: AppHandle) -> AppResult<Option<Workspace>> {
    let picked = app
        .dialog()
        .file()
        .set_title("Add a workspace folder")
        .set_directory(home_dir())
        .blocking_pick_folder();
    let Some(picked) = picked else {
        return Ok(None);
    };
    let path = picked
        .into_path()
        .map_err(|e| AppError::Invalid(e.to_string()))?;

    let workspace = workspaces::add(&*app.state::<Db>().lock()?, &path, &home_dir())?;
    workspaces_changed(&app)?;
    Ok(Some(workspace))
}

#[tauri::command]
#[specta::specta]
pub async fn remove_workspace(app: AppHandle, id: u32) -> AppResult<()> {
    workspaces::remove(&*app.state::<Db>().lock()?, id)?;
    workspaces_changed(&app)
}

#[tauri::command]
#[specta::specta]
pub async fn list_projects(app: AppHandle) -> AppResult<Vec<Project>> {
    app.state::<Registry>().get_or_scan(&app.state::<Db>())
}

#[tauri::command]
#[specta::specta]
pub async fn rescan_projects(app: AppHandle) -> AppResult<Vec<Project>> {
    let projects = app.state::<Registry>().rescan(&app.state::<Db>())?;
    let _ = ProjectsChanged.emit(&app);
    Ok(projects)
}

/// After adding or removing a workspace: rescan, watch the new set of folders
/// and tell the frontend.
fn workspaces_changed(app: &AppHandle) -> AppResult<()> {
    app.state::<Registry>().rescan(&app.state::<Db>())?;
    watch_workspaces(app)?;
    let _ = ProjectsChanged.emit(app);
    Ok(())
}

pub fn watch_workspaces(app: &AppHandle) -> AppResult<()> {
    let paths: Vec<PathBuf> = workspaces::list(&*app.state::<Db>().lock()?)?
        .into_iter()
        .map(|w| PathBuf::from(w.path))
        .collect();
    app.state::<Watcher>().restart(app, &paths);
    Ok(())
}
