//! Commands for Settings › Clients and Settings › Connectors: DevSpace's own
//! clients' settings (`clients`). Secret values never leave the backend; a
//! client and a repo are named by their names, the logins by their own
//! commands.

use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::agents::Service;
use crate::agents::connectors::ConnectorSettings;
use crate::agents::run::Client;
use crate::clients::grouping::{GroupChoice, GroupingPlan, GroupingResult};
use crate::clients::import::{self, ImportChoice, ImportPlan, ImportResult};
use crate::clients::{ClientList, ClientView, Store};
use crate::config::EnvChange;
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::events::ProjectsChanged;
use crate::manifest::Registry;
use crate::paths::AppPaths;

fn store(app: &AppHandle) -> Store {
    Store::in_data_dir(&app.state::<AppPaths>().data_dir)
}

/// Rescans, so the client pickers (and Claude account choices) of runner
/// agents list the change at once.
pub(super) fn rescan(app: &AppHandle) {
    if app.state::<Registry>().rescan(&app.state::<Db>()).is_ok() {
        let _ = ProjectsChanged.emit(app);
    }
}

/// Every client with its repos, the flat repos left to group, and whether
/// each service's login is set; nothing secret.
#[tauri::command]
#[specta::specta]
pub fn list_clients(app: AppHandle) -> AppResult<ClientList> {
    Ok(store(&app).list()?)
}

/// Your logins (`logins.env`), secrets as hints only.
#[tauri::command]
#[specta::specta]
pub fn read_logins(app: AppHandle) -> AppResult<ClientView> {
    Ok(store(&app).read_logins()?)
}

/// Applies changes to `logins.env` opened at `version`.
#[tauri::command]
#[specta::specta]
pub fn save_logins(
    app: AppHandle,
    version: String,
    changes: Vec<EnvChange>,
) -> AppResult<ClientView> {
    Ok(store(&app).save_logins(&version, &changes)?)
}

/// A client's `client.env`, what it gets from the logins, and its repos.
#[tauri::command]
#[specta::specta]
pub fn read_client(app: AppHandle, name: String) -> AppResult<ClientView> {
    Ok(store(&app).read_client(&name)?)
}

/// Applies changes to a client's `client.env` opened at `version`.
#[tauri::command]
#[specta::specta]
pub fn save_client(
    app: AppHandle,
    name: String,
    version: String,
    changes: Vec<EnvChange>,
) -> AppResult<ClientView> {
    Ok(store(&app).save_client(&name, &version, &changes)?)
}

/// A new client, with the client-level settings empty.
#[tauri::command]
#[specta::specta]
pub fn new_client(app: AppHandle, name: String) -> AppResult<ClientView> {
    Ok(store(&app).create_client(name.trim())?)
}

/// Renames a client (its folder). Its repos keep their names.
#[tauri::command]
#[specta::specta]
pub fn rename_client(app: AppHandle, name: String, to: String) -> AppResult<ClientView> {
    let view = store(&app).rename_client(&name, to.trim())?;
    rescan(&app);
    Ok(view)
}

/// Moves a client with no repos to the Trash.
#[tauri::command]
#[specta::specta]
pub fn delete_client(app: AppHandle, name: String) -> AppResult<()> {
    store(&app).delete_client(&name, crate::trash::move_to_trash)?;
    rescan(&app);
    Ok(())
}

/// A repo's settings, with what it gets from its client and the logins and
/// where from; secrets as hints only.
#[tauri::command]
#[specta::specta]
pub fn read_repo(app: AppHandle, name: String) -> AppResult<ClientView> {
    Ok(store(&app).read_repo(&name)?)
}

/// Applies changes to a repo's file opened at `version`.
#[tauri::command]
#[specta::specta]
pub fn save_repo(
    app: AppHandle,
    name: String,
    version: String,
    changes: Vec<EnvChange>,
) -> AppResult<ClientView> {
    Ok(store(&app).save_repo(&name, &version, &changes)?)
}

/// Connects a service to a repo with its settings: `repo` on the repo,
/// `client` on its client; `also` connects more of the client's repos, for
/// a service with no settings of a repo's own.
#[tauri::command]
#[specta::specta]
pub fn connect_repo(
    app: AppHandle,
    name: String,
    service: Service,
    repo: Vec<EnvChange>,
    client: Vec<EnvChange>,
    also: Vec<String>,
) -> AppResult<ClientView> {
    let view = store(&app).connect(&name, service, &repo, &client, &also)?;
    rescan(&app);
    Ok(view)
}

/// Disconnects a service from a repo; with `clear`, removes its settings on
/// the repo too (never the client's).
#[tauri::command]
#[specta::specta]
pub fn disconnect_repo(
    app: AppHandle,
    name: String,
    service: Service,
    clear: bool,
) -> AppResult<ClientView> {
    let view = store(&app).disconnect(&name, service, clear)?;
    rescan(&app);
    Ok(view)
}

/// A new repo under a client, with the repo-level settings empty.
#[tauri::command]
#[specta::specta]
pub fn new_repo(app: AppHandle, client: String, name: String) -> AppResult<ClientView> {
    let view = store(&app).create_repo(&client, name.trim())?;
    rescan(&app);
    Ok(view)
}

/// Renames a repo. Saved runs and schedules name it by its old name.
#[tauri::command]
#[specta::specta]
pub fn rename_repo(app: AppHandle, name: String, to: String) -> AppResult<ClientView> {
    let view = store(&app).rename_repo(&name, to.trim())?;
    rescan(&app);
    Ok(view)
}

/// Moves a repo into another client.
#[tauri::command]
#[specta::specta]
pub fn move_repo(app: AppHandle, name: String, client: String) -> AppResult<ClientView> {
    let view = store(&app).move_repo(&name, &client)?;
    rescan(&app);
    Ok(view)
}

/// Moves a repo's file to the Trash.
#[tauri::command]
#[specta::specta]
pub fn delete_repo(app: AppHandle, name: String) -> AppResult<()> {
    store(&app).delete_repo(&name, crate::trash::move_to_trash)?;
    rescan(&app);
    Ok(())
}

/// What grouping Phase 16's flat files into clients would do, with the
/// clients chosen so far (`None`: the ones the names suggest). Changes nothing.
#[tauri::command]
#[specta::specta]
pub fn grouping_plan(app: AppHandle, choices: Option<Vec<GroupChoice>>) -> AppResult<GroupingPlan> {
    Ok(store(&app).grouping_plan(choices.as_deref())?)
}

/// Groups the flat files into the chosen clients, if nothing changed since
/// the plan, and moves Phase 16's files to the Trash.
#[tauri::command]
#[specta::specta]
pub fn group_clients(
    app: AppHandle,
    fingerprint: String,
    choices: Vec<GroupChoice>,
) -> AppResult<GroupingResult> {
    let result = store(&app).apply_grouping(&choices, &fingerprint, crate::trash::move_to_trash)?;
    rescan(&app);
    Ok(result)
}

/// What importing from the tools' files would do. Reads them, changes nothing.
#[tauri::command]
#[specta::specta]
pub fn client_import_plan(app: AppHandle) -> AppResult<ImportPlan> {
    let projects = app.state::<Registry>().get_or_scan(&app.state::<Db>())?;
    Ok(import::plan(&store(&app), &import::find_files(&projects))?)
}

/// Imports the chosen repos, with the sides picked where files disagree.
#[tauri::command]
#[specta::specta]
pub fn import_clients(
    app: AppHandle,
    version: String,
    choices: Vec<ImportChoice>,
) -> AppResult<ImportResult> {
    let projects = app.state::<Registry>().get_or_scan(&app.state::<Db>())?;
    let result = import::apply(
        &store(&app),
        &import::find_files(&projects),
        &version,
        &choices,
    )?;
    rescan(&app);
    Ok(result)
}

/// Settings › Connectors: each service with your login (set or missing,
/// hints only), its reads, and every repo with where its settings come from.
#[tauri::command]
#[specta::specta]
pub fn connector_settings(app: AppHandle) -> AppResult<Vec<ConnectorSettings>> {
    Ok(crate::agents::connectors::settings(&store(&app))?)
}

/// A connector's test read with a repo's settings in DevSpace's clients.
#[tauri::command]
#[specta::specta]
pub async fn test_client_connector(
    app: AppHandle,
    name: String,
    service: Service,
) -> AppResult<String> {
    let client = Client::from_store(&store(&app), &name).map_err(AppError::Invalid)?;
    crate::agents::connectors::test_client(&client, service).map_err(AppError::Invalid)
}
