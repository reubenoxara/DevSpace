//! Commands for Settings › Clients: DevSpace's own clients' settings
//! (`clients`). Secret values never leave the backend; a client is named by
//! its name, the shared settings by `None`.

use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::agents::Service;
use crate::agents::run::Client;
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

/// Rescans, so the client pickers of runner agents list the change at once.
fn rescan(app: &AppHandle) {
    if app.state::<Registry>().rescan(&app.state::<Db>()).is_ok() {
        let _ = ProjectsChanged.emit(app);
    }
}

/// Every client with what isn't secret about it, and the shared settings.
#[tauri::command]
#[specta::specta]
pub fn list_clients(app: AppHandle) -> AppResult<ClientList> {
    Ok(store(&app).list()?)
}

/// A client's settings (`None`: the shared ones), secrets as hints only.
#[tauri::command]
#[specta::specta]
pub fn read_client(app: AppHandle, name: Option<String>) -> AppResult<ClientView> {
    Ok(store(&app).read(name.as_deref())?)
}

/// Applies changes to a client's file opened at `version`.
#[tauri::command]
#[specta::specta]
pub fn save_client(
    app: AppHandle,
    name: Option<String>,
    version: String,
    changes: Vec<EnvChange>,
) -> AppResult<ClientView> {
    Ok(store(&app).save(name.as_deref(), &version, &changes)?)
}

/// A new client from the template.
#[tauri::command]
#[specta::specta]
pub fn new_client(app: AppHandle, name: String) -> AppResult<ClientView> {
    let view = store(&app).create(name.trim())?;
    rescan(&app);
    Ok(view)
}

#[tauri::command]
#[specta::specta]
pub fn rename_client(app: AppHandle, name: String, to: String) -> AppResult<ClientView> {
    let view = store(&app).rename(&name, to.trim())?;
    rescan(&app);
    Ok(view)
}

/// Moves a client's file to the Trash.
#[tauri::command]
#[specta::specta]
pub fn delete_client(app: AppHandle, name: String) -> AppResult<()> {
    store(&app).delete(&name, crate::trash::move_to_trash)?;
    rescan(&app);
    Ok(())
}

/// What importing from the tools' files would do. Reads them, changes nothing.
#[tauri::command]
#[specta::specta]
pub fn client_import_plan(app: AppHandle) -> AppResult<ImportPlan> {
    let projects = app.state::<Registry>().get_or_scan(&app.state::<Db>())?;
    Ok(import::plan(&store(&app), &import::find_files(&projects))?)
}

/// Imports the chosen clients, with the sides picked where files disagree.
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

/// The connector library's test read, with a client's settings in DevSpace's
/// clients.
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
