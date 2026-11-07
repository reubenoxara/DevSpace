//! Commands for the plugin library beside a project's runner agents
//! (`agents::plugins`). Adding, updating and downloading go online, to GitHub
//! only, with git; nothing in a plugin is run.

use std::path::PathBuf;

use serde::Serialize;
use specta::Type;
use tauri::{AppHandle, Manager};

use crate::agents::plugins::{
    self, Git, ItemFile, PluginCandidate, PluginInfo, PluginItem, PluginScript, PluginUpdate,
    repo_from_input,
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

/// One skill, sub-agent or command of a plugin, to read how it works.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PluginItemView {
    pub plugin: String,
    pub item: PluginItem,
    /// `skills`, `agents` or `commands`.
    pub kind: String,
    /// Its files, the main one first.
    pub files: Vec<ItemFile>,
    /// A skill's scripts, with the agents that tick each.
    pub scripts: Vec<PluginScript>,
    /// The project's agents that load it.
    pub used_by: Vec<String>,
}

/// A downloaded plugin's skill, sub-agent or command, with its files.
#[tauri::command]
#[specta::specta]
pub async fn plugin_item(
    app: AppHandle,
    project_id: String,
    name: String,
    id: String,
) -> AppResult<PluginItemView> {
    let root = root(&app, &project_id)?;
    let lib = library(&app, &project_id, &root)?;
    let plugin = lib
        .plugins
        .into_iter()
        .find(|p| p.pin.name == name)
        .ok_or_else(|| AppError::NotFound(format!("No plugin {name} in the library.")))?;
    let contents = plugin
        .contents
        .ok_or_else(|| AppError::Invalid(format!("{name} isn't downloaded: download it first.")))?;
    let (kind, _) = id
        .split_once('/')
        .ok_or_else(|| AppError::NotFound(format!("{name} has no {id}.")))?;
    let list = match kind {
        "skills" => &contents.skills,
        "agents" => &contents.agents,
        "commands" => &contents.commands,
        _ => return Err(AppError::NotFound(format!("{name} has no {id}."))),
    };
    let item = list
        .iter()
        .find(|i| i.id == id)
        .cloned()
        .ok_or_else(|| AppError::NotFound(format!("{name} has no {id}.")))?;
    let files = plugins::item_files(&root, &store(&app), &name, &id)?;
    let scripts = contents
        .scripts
        .into_iter()
        .filter(|s| kind == "skills" && s.skill == item.name)
        .collect();
    let (_, manifest) = app
        .state::<Registry>()
        .find_project(&app.state::<Db>(), &project_id)?;
    let used_by = match manifest.agents.as_deref() {
        Some(pattern) => crate::agents::find(&root, pattern)
            .0
            .into_iter()
            .filter(|a| {
                a.def
                    .plugins
                    .iter()
                    .any(|u| u.name == name && u.only.as_ref().is_none_or(|o| o.contains(&id)))
            })
            .map(|a| a.id)
            .collect(),
        None => Vec::new(),
    };
    Ok(PluginItemView {
        plugin: name,
        kind: kind.to_string(),
        item,
        files,
        scripts,
        used_by,
    })
}
