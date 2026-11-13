//! Commands for the plugin library beside a project's runner agents
//! (`agents::plugins`), and its switches for the user's own Claude Code
//! (`agents::claude_code`). Adding, updating and downloading go online, to
//! GitHub only, with git; switching runs Claude Code's own `claude plugin`
//! CLI; nothing in a plugin is run.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Serialize;
use specta::Type;
use tauri::{AppHandle, Manager};

use crate::agents::chat_skills::{self, CHAT_KEY, ClaudeChatPlugin};
use crate::agents::claude_code::{
    self, ClaudeCodeState, ClaudeCodeStatus, Cli, LET_IN_KEY, Marketplace,
};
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

/// Moves the pin, and gives Claude Code the new commit when the plugin is on
/// there (a failure there is kept for the plugin's page; the pin still moves).
#[tauri::command]
#[specta::specta]
pub async fn update_plugin(
    app: AppHandle,
    project_id: String,
    name: String,
    commit: String,
) -> AppResult<PluginLibrary> {
    let root = root(&app, &project_id)?;
    let pin = plugins::update(&root, &git(&app), &name, &commit)?;
    let state = app.state::<ClaudeCodeState>();
    let _busy = state.busy.lock();
    let cli = cli(&app);
    if cli.list().is_ok_and(|l| {
        l.iter()
            .any(|i| i.id == format!("{name}@{}", claude_code::MARKETPLACE))
    }) {
        let let_in = claude_code::is_let_in(&let_in_map(&app)?, &pin);
        let result = claude_code::switch_on(&cli, &market(&app), &store(&app), &pin, let_in);
        state.record(&name, &result);
    }
    if chat_map(&app)?.contains_key(&name) {
        let result = export_for_chat(&app, &pin);
        state.record(&chat_error_key(&name), &result);
    }
    library(&app, &project_id, &root)
}

/// Takes a plugin out of the library, uninstalling it from Claude Code first
/// when it's on there (the page asks before).
#[tauri::command]
#[specta::specta]
pub async fn remove_plugin(
    app: AppHandle,
    project_id: String,
    name: String,
) -> AppResult<PluginLibrary> {
    let root = root(&app, &project_id)?;
    {
        let state = app.state::<ClaudeCodeState>();
        let _busy = state.busy.lock();
        claude_code::switch_off(&cli(&app), &market(&app), &name).map_err(|e| {
            AppError::Invalid(format!(
                "Couldn't uninstall it from Claude Code, so it stays in the library: {e}"
            ))
        })?;
        state.record(&name, &Ok::<(), String>(()));
    }
    set_chat_entry(&app, &name, None)?;
    chat_skills::remove(&chat_root(&app), &name)?;
    plugins::remove(&root, &name)?;
    library(&app, &project_id, &root)
}

fn cli(app: &AppHandle) -> Cli {
    Cli::new(
        app.state::<ShellEnv>().get(),
        &app.state::<AppPaths>().data_dir,
    )
}

fn market(app: &AppHandle) -> Marketplace {
    Marketplace::in_data_dir(&app.state::<AppPaths>().data_dir)
}

/// The plugins whose hooks and servers are let in, with the commit each was.
fn let_in_map(app: &AppHandle) -> AppResult<BTreeMap<String, String>> {
    let db = app.state::<Db>();
    let conn = db.lock()?;
    Ok(crate::settings::get(&conn, LET_IN_KEY)?.unwrap_or_default())
}

fn claude_status(app: &AppHandle, root: &Path) -> AppResult<ClaudeCodeStatus> {
    let pins = plugins::read_pins(root)?;
    let (installed, problem) = match cli(app).list() {
        Ok(list) => (list, None),
        Err(e) => (Vec::new(), Some(e)),
    };
    Ok(ClaudeCodeStatus {
        problem,
        marketplace: crate::paths::tilde(&market(app).dir),
        plugins: claude_code::states(
            &pins,
            &installed,
            &let_in_map(app)?,
            &app.state::<ClaudeCodeState>().errors(),
        ),
    })
}

/// Runs `f` off the async runtime: Claude Code's CLI takes a second or more.
async fn blocking<T: Send + 'static>(
    app: AppHandle,
    f: impl FnOnce(&AppHandle) -> AppResult<T> + Send + 'static,
) -> AppResult<T> {
    tauri::async_runtime::spawn_blocking(move || f(&app))
        .await
        .map_err(|e| AppError::Io(format!("Couldn't ask Claude Code: {e}")))?
}

/// The library's plugins as the user's own Claude Code has them.
#[tauri::command]
#[specta::specta]
pub async fn claude_code_plugins(
    app: AppHandle,
    project_id: String,
) -> AppResult<ClaudeCodeStatus> {
    blocking(app, move |app| claude_status(app, &root(app, &project_id)?)).await
}

/// Switches a plugin on or off in the user's own Claude Code, through Claude
/// Code's CLI. On again when it's on gives Claude Code the pinned commit.
#[tauri::command]
#[specta::specta]
pub async fn set_claude_code_plugin(
    app: AppHandle,
    project_id: String,
    name: String,
    on: bool,
) -> AppResult<ClaudeCodeStatus> {
    blocking(app, move |app| {
        let root = root(app, &project_id)?;
        let pin = plugins::read_pins(&root)?
            .into_iter()
            .find(|p| p.name == name)
            .ok_or_else(|| AppError::NotFound(format!("No plugin {name} in the library.")))?;
        let state = app.state::<ClaudeCodeState>();
        let result = {
            let _busy = state.busy.lock();
            if on {
                let let_in = claude_code::is_let_in(&let_in_map(app)?, &pin);
                claude_code::switch_on(&cli(app), &market(app), &store(app), &pin, let_in)
            } else {
                claude_code::switch_off(&cli(app), &market(app), &name)
            }
        };
        state.record(&name, &result);
        result.map_err(AppError::Invalid)?;
        claude_status(app, &root)
    })
    .await
}

/// Lets a plugin's hooks and servers into the user's own Claude Code at its
/// pinned commit, or keeps them out; a plugin that's on there is rebuilt and
/// updated.
#[tauri::command]
#[specta::specta]
pub async fn let_in_plugin_extras(
    app: AppHandle,
    project_id: String,
    name: String,
    let_in: bool,
) -> AppResult<ClaudeCodeStatus> {
    blocking(app, move |app| {
        let root = root(app, &project_id)?;
        let pin = plugins::read_pins(&root)?
            .into_iter()
            .find(|p| p.name == name)
            .ok_or_else(|| AppError::NotFound(format!("No plugin {name} in the library.")))?;
        {
            let db = app.state::<Db>();
            let conn = db.lock()?;
            let mut map: BTreeMap<String, String> =
                crate::settings::get(&conn, LET_IN_KEY)?.unwrap_or_default();
            if let_in {
                map.insert(name.clone(), pin.commit.clone());
            } else {
                map.remove(&name);
            }
            crate::settings::set(&conn, LET_IN_KEY, &map)?;
        }
        let state = app.state::<ClaudeCodeState>();
        let _busy = state.busy.lock();
        let cli = cli(app);
        let on = cli
            .list()
            .map_err(AppError::Invalid)?
            .iter()
            .any(|i| i.id == format!("{name}@{}", claude_code::MARKETPLACE));
        if on {
            let result = claude_code::switch_on(&cli, &market(app), &store(app), &pin, let_in);
            state.record(&name, &result);
            result.map_err(AppError::Invalid)?;
        }
        claude_status(app, &root)
    })
    .await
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

fn chat_root(app: &AppHandle) -> PathBuf {
    app.state::<AppPaths>()
        .data_dir
        .join(chat_skills::EXPORT_DIR)
}

fn chat_error_key(name: &str) -> String {
    format!("chat:{name}")
}

/// The plugins switched on for Claude chat, with the commit each was exported at.
fn chat_map(app: &AppHandle) -> AppResult<BTreeMap<String, String>> {
    let db = app.state::<Db>();
    let conn = db.lock()?;
    Ok(crate::settings::get(&conn, CHAT_KEY)?.unwrap_or_default())
}

fn set_chat_entry(app: &AppHandle, name: &str, commit: Option<&str>) -> AppResult<()> {
    let db = app.state::<Db>();
    let conn = db.lock()?;
    let mut map: BTreeMap<String, String> =
        crate::settings::get(&conn, CHAT_KEY)?.unwrap_or_default();
    let changed = match commit {
        Some(c) => map.insert(name.to_string(), c.to_string()).as_deref() != Some(c),
        None => map.remove(name).is_some(),
    };
    if changed {
        crate::settings::set(&conn, CHAT_KEY, &map)?;
    }
    Ok(())
}

/// Exports a plugin's skills as zips and notes the commit.
fn export_for_chat(app: &AppHandle, pin: &plugins::Pin) -> Result<(), String> {
    chat_skills::export(&store(app), pin, &chat_root(app))?;
    set_chat_entry(app, &pin.name, Some(&pin.commit)).map_err(|e| e.to_string())
}

fn chat_status(app: &AppHandle, root: &Path) -> AppResult<Vec<ClaudeChatPlugin>> {
    let on = chat_map(app)?;
    let dir = chat_root(app);
    let errors = app.state::<ClaudeCodeState>().errors();
    Ok(plugins::read_pins(root)?
        .into_iter()
        .map(|pin| ClaudeChatPlugin {
            on: on.contains_key(&pin.name),
            folder: crate::paths::tilde(&chat_skills::folder(&dir, &pin.name)),
            export: on
                .contains_key(&pin.name)
                .then(|| chat_skills::read(&dir, &pin.name))
                .flatten(),
            error: errors.get(&chat_error_key(&pin.name)).cloned(),
            name: pin.name,
        })
        .collect())
}

/// The library's plugins as Claude chat gets them: exported skills to upload.
#[tauri::command]
#[specta::specta]
pub async fn claude_chat_plugins(
    app: AppHandle,
    project_id: String,
) -> AppResult<Vec<ClaudeChatPlugin>> {
    let root = root(&app, &project_id)?;
    chat_status(&app, &root)
}

/// Switches a plugin on for Claude chat, exporting its skills as zips to
/// upload to claude.ai, or off, deleting them. DevSpace never uploads.
#[tauri::command]
#[specta::specta]
pub async fn set_claude_chat_plugin(
    app: AppHandle,
    project_id: String,
    name: String,
    on: bool,
) -> AppResult<Vec<ClaudeChatPlugin>> {
    blocking(app, move |app| {
        let root = root(app, &project_id)?;
        let pin = plugins::read_pins(&root)?
            .into_iter()
            .find(|p| p.name == name)
            .ok_or_else(|| AppError::NotFound(format!("No plugin {name} in the library.")))?;
        let result = if on {
            export_for_chat(app, &pin)
        } else {
            chat_skills::remove(&chat_root(app), &name)
                .map_err(|e| e.to_string())
                .and_then(|()| set_chat_entry(app, &name, None).map_err(|e| e.to_string()))
        };
        app.state::<ClaudeCodeState>()
            .record(&chat_error_key(&name), &result);
        result.map_err(AppError::Invalid)?;
        chat_status(app, &root)
    })
    .await
}

/// Opens the folder of a plugin's exported skills in Finder.
#[tauri::command]
#[specta::specta]
pub async fn reveal_chat_skills(app: AppHandle, project_id: String, name: String) -> AppResult<()> {
    let root = root(&app, &project_id)?;
    if !chat_map(&app)?.contains_key(&name)
        || !plugins::read_pins(&root)?.iter().any(|p| p.name == name)
    {
        return Err(AppError::NotFound(format!(
            "{name} isn't exported for chat."
        )));
    }
    std::process::Command::new("/usr/bin/open")
        .arg(chat_skills::folder(&chat_root(&app), &name))
        .spawn()?;
    Ok(())
}
