//! App-level commands: notification and menu-bar settings, launch at login,
//! and pages a notification or the menu bar asked the window to show.

use std::sync::Mutex;

use tauri::{AppHandle, Manager};
use tauri_plugin_autostart::ManagerExt;
use tauri_specta::Event;

use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::events::Navigate;
use crate::notify::{self, NotificationSettings};

/// A page asked for before the window's page was ready to hear it.
#[derive(Default)]
pub struct PendingNavigation(Mutex<Option<String>>);

/// Brings the window forward on `path`: now through `Navigate`, and kept for
/// `take_navigation` in case the page hasn't loaded yet (a notification click
/// that launched the app).
pub fn navigate(app: &AppHandle, path: String) {
    crate::show_main_window(app);
    if let Ok(mut slot) = app.state::<PendingNavigation>().0.lock() {
        *slot = Some(path.clone());
    }
    let _ = Navigate { path }.emit(app);
}

/// The page a notification or the menu bar asked for, once.
#[tauri::command]
#[specta::specta]
pub fn take_navigation(app: AppHandle) -> Option<String> {
    app.state::<PendingNavigation>()
        .0
        .lock()
        .ok()
        .and_then(|mut s| s.take())
}

#[tauri::command]
#[specta::specta]
pub fn notification_settings(app: AppHandle) -> AppResult<NotificationSettings> {
    Ok(notify::load(&*app.state::<Db>().lock()?)?)
}

#[tauri::command]
#[specta::specta]
pub fn set_notification_settings(app: AppHandle, settings: NotificationSettings) -> AppResult<()> {
    let mut settings = settings;
    settings.success_tools.sort();
    settings.success_tools.dedup();
    Ok(notify::save(&*app.state::<Db>().lock()?, &settings)?)
}

/// Whether notifications come from DevSpace (a bundled app) or, in the dev
/// build, from Script Editor through `osascript`.
#[tauri::command]
#[specta::specta]
pub fn notifications_from_app() -> bool {
    notify::un::is_bundled()
}

#[tauri::command]
#[specta::specta]
pub fn launch_at_login(app: AppHandle) -> AppResult<bool> {
    app.autolaunch()
        .is_enabled()
        .map_err(|e| AppError::Io(e.to_string()))
}

/// Starts DevSpace in the menu bar, without its window, when you log in.
#[tauri::command]
#[specta::specta]
pub fn set_launch_at_login(app: AppHandle, on: bool) -> AppResult<()> {
    let launcher = app.autolaunch();
    if on {
        launcher.enable()
    } else {
        launcher.disable()
    }
    .map_err(|e| AppError::Io(e.to_string()))
}

#[tauri::command]
#[specta::specta]
pub fn favourites(app: AppHandle) -> AppResult<Vec<String>> {
    Ok(crate::tray::favourites(&*app.state::<Db>().lock()?)?)
}

/// Adds a tool to the menu bar's favourites, or takes it off.
#[tauri::command]
#[specta::specta]
pub fn set_favourite(
    app: AppHandle,
    project_id: String,
    tool_id: String,
    on: bool,
) -> AppResult<()> {
    crate::tray::set_favourite(&*app.state::<Db>().lock()?, &project_id, &tool_id, on)?;
    crate::tray::refresh(&app);
    Ok(())
}
