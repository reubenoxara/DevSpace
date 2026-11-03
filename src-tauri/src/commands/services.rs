//! Commands for the Services tab.

use std::path::Path;
use std::sync::Arc;

use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::events::ServicesChanged;
use crate::manifest::Registry;
use crate::manifest::scan::Project;
use crate::manifest::types::{Manifest, Service};
use crate::services::{Launch, ServiceInfo, Services};
use crate::shell_env::ShellEnv;

fn find(
    app: &AppHandle,
    project_id: &str,
    service_id: &str,
) -> AppResult<(Project, Manifest, Service)> {
    let (project, manifest) = app
        .state::<Registry>()
        .find_project(&app.state::<Db>(), project_id)?;
    let service = manifest
        .services
        .iter()
        .find(|s| s.id == service_id)
        .cloned()
        .ok_or_else(|| AppError::NotFound(format!("service {project_id}/{service_id}")))?;
    Ok((project, manifest, service))
}

/// The project's services and whether each is running.
#[tauri::command]
#[specta::specta]
pub fn list_services(app: AppHandle, project_id: String) -> AppResult<Vec<ServiceInfo>> {
    let (_, manifest) = app
        .state::<Registry>()
        .find_project(&app.state::<Db>(), &project_id)?;
    let services = app.state::<Services>();
    Ok(manifest
        .services
        .iter()
        .map(|s| services.info(&project_id, s))
        .collect())
}

fn start(app: &AppHandle, project_id: &str, service_id: &str) -> AppResult<ServiceInfo> {
    let (project, manifest, service) = find(app, project_id, service_id)?;
    let env = app.state::<ShellEnv>().get();
    let secret_files = crate::config::secret_files(&project, &manifest);
    let handle = app.clone();
    app.state::<Services>().start(
        Launch {
            project_id,
            root: Path::new(&project.dir),
            service: &service,
            env: &env,
            secret_files: &secret_files,
        },
        Arc::new(move || {
            let _ = ServicesChanged.emit(&handle);
        }),
    )?;
    Ok(app.state::<Services>().info(project_id, &service))
}

#[tauri::command]
#[specta::specta]
pub async fn start_service(
    app: AppHandle,
    project_id: String,
    service_id: String,
) -> AppResult<ServiceInfo> {
    start(&app, &project_id, &service_id)
}

#[tauri::command]
#[specta::specta]
pub fn stop_service(app: AppHandle, project_id: String, service_id: String) -> AppResult<()> {
    find(&app, &project_id, &service_id)?;
    app.state::<Services>().stop(&project_id, &service_id);
    Ok(())
}

/// Stops it, waits for it to end, and starts it again.
#[tauri::command]
#[specta::specta]
pub async fn restart_service(
    app: AppHandle,
    project_id: String,
    service_id: String,
) -> AppResult<ServiceInfo> {
    find(&app, &project_id, &service_id)?;
    app.state::<Services>()
        .stop_and_wait(&project_id, &service_id);
    start(&app, &project_id, &service_id)
}

/// What the service has printed, secrets masked.
#[tauri::command]
#[specta::specta]
pub fn service_log(app: AppHandle, project_id: String, service_id: String) -> String {
    app.state::<Services>().log(&project_id, &service_id)
}
