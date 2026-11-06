//! Commands for the plugin library beside a project's runner agents
//! (`agents::plugins`). Adding, updating and downloading go online, to GitHub
//! only, with git; nothing in a plugin is run.

use std::path::PathBuf;

use serde::Serialize;
use specta::Type;
use tauri::{AppHandle, Manager};

use crate::agents::plugins::{
    self, Git, PluginCandidate, PluginInfo, PluginUpdate, repo_from_input,
};
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::manifest::Registry;
use crate::paths::AppPaths;
use crate::shell_env::ShellEnv;

/// A project's plugin library.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PluginLibrary {
    /// Where the library file is, e.g. `~/Workspace/oxara/DevSpace/agents/plugins.json`.
    pub display_file: String,
    pub plugins: Vec<PluginInfo>,
}

/// The plugins a repository offers.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FoundPlugins {
    pub repo: String,
    pub plugins: Vec<PluginCandidate>,
}

/// The folder holding the project's agents, where `plugins.json` lives.
fn root(app: &AppHandle, project_id: &str) -> AppResult<PathBuf> {
    let (project, manifest) = app
        .state::<Registry>()
        .find_project(&app.state::<Db>(), project_id)?;
    if manifest.agents.is_none() {
        return Err(AppError::Invalid(
            "Plugins are for projects with runner agents.".into(),
        ));
    }
    Ok(PathBuf::from(project.dir))
}

fn store(app: &AppHandle) -> PathBuf {
    app.state::<AppPaths>().data_dir.join("plugins")
}

fn git(app: &AppHandle) -> Git {
    Git {
        git: "git".into(),
        store: store(app),
        env: app.state::<ShellEnv>().get().into_iter().collect(),
    }
}

/// The library, with the agents that tick each plugin script.
fn library(app: &AppHandle, project_id: &str, root: &std::path::Path) -> AppResult<PluginLibrary> {
    let mut list = plugins::library(root, &store(app))?;
    let (_, manifest) = app
        .state::<Registry>()
        .find_project(&app.state::<Db>(), project_id)?;
    if let Some(pattern) = manifest.agents.as_deref() {
        let (agents, _) = crate::agents::find(root, pattern);
        plugins::mark_ticked(&mut list, &agents);
    }
    Ok(PluginLibrary {
        display_file: crate::paths::tilde(&root.join(plugins::PINS_FILE)),
        plugins: list,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn plugin_library(app: AppHandle, project_id: String) -> AppResult<PluginLibrary> {
    let root = root(&app, &project_id)?;
    library(&app, &project_id, &root)
}

/// Downloads `repo` and lists the plugins it offers, without adding any.
#[tauri::command]
#[specta::specta]
pub async fn find_plugins(app: AppHandle, repo: String) -> AppResult<FoundPlugins> {
    let repo = repo_from_input(&repo)?;
    let plugins = git(&app).candidates(&repo)?;
    Ok(FoundPlugins { repo, plugins })
}

#[tauri::command]
#[specta::specta]
pub async fn add_plugin(
    app: AppHandle,
    project_id: String,
    repo: String,
    name: String,
) -> AppResult<PluginLibrary> {
    let root = root(&app, &project_id)?;
    plugins::add(&root, &git(&app), &repo_from_input(&repo)?, &name)?;
    library(&app, &project_id, &root)
}

#[tauri::command]
#[specta::specta]
pub async fn download_plugin(
    app: AppHandle,
    project_id: String,
    name: String,
) -> AppResult<PluginLibrary> {
    let root = root(&app, &project_id)?;
    plugins::download(&root, &git(&app), &name)?;
    library(&app, &project_id, &root)
}

/// What changed since the pin, to review before updating.
#[tauri::command]
#[specta::specta]
pub async fn check_plugin_update(
    app: AppHandle,
    project_id: String,
    name: String,
) -> AppResult<PluginUpdate> {
    let root = root(&app, &project_id)?;
    Ok(plugins::check_update(&root, &git(&app), &name)?)
}

#[tauri::command]
#[specta::specta]
pub async fn update_plugin(
    app: AppHandle,
    project_id: String,
    name: String,
    commit: String,
) -> AppResult<PluginLibrary> {
    let root = root(&app, &project_id)?;
    plugins::update(&root, &git(&app), &name, &commit)?;
    library(&app, &project_id, &root)
}

#[tauri::command]
#[specta::specta]
pub async fn remove_plugin(
    app: AppHandle,
    project_id: String,
    name: String,
) -> AppResult<PluginLibrary> {
    let root = root(&app, &project_id)?;
    plugins::remove(&root, &name)?;
    library(&app, &project_id, &root)
}
