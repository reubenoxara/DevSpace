//! Commands for the Config tab. Every one names a file by the id `list_config_files`
//! gave it; `config` checks it against the manifest each time.

use tauri::{AppHandle, Manager};

use crate::config::{self, ConfigFileInfo, ConfigFiles, DotenvView, EnvChange, JsonView};
use crate::db::Db;
use crate::error::AppResult;
use crate::manifest::Registry;
use crate::manifest::scan::Project;
use crate::manifest::types::Manifest;

fn project(app: &AppHandle, project_id: &str) -> AppResult<(Project, Manifest)> {
    app.state::<Registry>()
        .find_project(&app.state::<Db>(), project_id)
}

#[tauri::command]
#[specta::specta]
pub fn list_config_files(app: AppHandle, project_id: String) -> AppResult<ConfigFiles> {
    let (project, manifest) = project(&app, &project_id)?;
    Ok(config::list(&project, &manifest))
}

/// A dotenv file's variables. Secret values are never included.
#[tauri::command]
#[specta::specta]
pub fn read_dotenv(app: AppHandle, project_id: String, file_id: String) -> AppResult<DotenvView> {
    let (project, manifest) = project(&app, &project_id)?;
    Ok(config::read_dotenv(&project, &manifest, &file_id)?)
}

/// Applies changes to a dotenv file opened at `version`, and makes it private.
#[tauri::command]
#[specta::specta]
pub fn save_dotenv(
    app: AppHandle,
    project_id: String,
    file_id: String,
    version: String,
    changes: Vec<EnvChange>,
) -> AppResult<DotenvView> {
    let (project, manifest) = project(&app, &project_id)?;
    Ok(config::save_dotenv(
        &project, &manifest, &file_id, &version, &changes,
    )?)
}

/// `chmod 600` a config file.
#[tauri::command]
#[specta::specta]
pub fn make_config_private(
    app: AppHandle,
    project_id: String,
    file_id: String,
) -> AppResult<ConfigFileInfo> {
    let (project, manifest) = project(&app, &project_id)?;
    Ok(config::make_private(&project, &manifest, &file_id)?)
}

/// Makes a file for a new client from the `configFiles` entry at `entry`.
#[tauri::command]
#[specta::specta]
pub fn new_client_file(
    app: AppHandle,
    project_id: String,
    entry: u32,
    name: String,
) -> AppResult<ConfigFileInfo> {
    let (project, manifest) = project(&app, &project_id)?;
    let file = config::new_client(&project, &manifest, entry, &name)?;
    // The client pickers list clients from these files.
    let _ = app.state::<Registry>().rescan(&app.state::<Db>());
    Ok(file)
}

/// A JSON config file's text, unless it holds secret-looking keys.
#[tauri::command]
#[specta::specta]
pub fn read_json_config(
    app: AppHandle,
    project_id: String,
    file_id: String,
) -> AppResult<JsonView> {
    let (project, manifest) = project(&app, &project_id)?;
    Ok(config::read_json(&project, &manifest, &file_id)?)
}

#[tauri::command]
#[specta::specta]
pub fn save_json_config(
    app: AppHandle,
    project_id: String,
    file_id: String,
    version: String,
    text: String,
) -> AppResult<JsonView> {
    let (project, manifest) = project(&app, &project_id)?;
    Ok(config::save_json(
        &project, &manifest, &file_id, &version, &text,
    )?)
}
