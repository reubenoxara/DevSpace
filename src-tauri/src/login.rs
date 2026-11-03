//! Open at login, through macOS's login items (`SMAppService.mainAppService`),
//! so DevSpace is listed under System Settings → General → Login Items →
//! Open at Login with its icon. macOS starts it like any other launch, with
//! its window; closing the window keeps it in the menu bar.
//!
//! Login items belong to an app bundle, so only an installed DevSpace.app can
//! have one; the dev build reports `Unavailable`.

use objc2_service_management::{SMAppService, SMAppServiceStatus};
use serde::Serialize;
use specta::Type;

use crate::notify::un::is_bundled;
use crate::schedule::launchd::is_installed_app;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum LoginStatus {
    Off,
    On,
    /// Registered, but turned off in System Settings → Login Items.
    NeedsApproval,
    /// Not an installed DevSpace.app, so it can't open at login.
    Unavailable,
}

fn available() -> bool {
    is_bundled() && std::env::current_exe().is_ok_and(|exe| is_installed_app(&exe))
}

pub fn status() -> LoginStatus {
    if !available() {
        return LoginStatus::Unavailable;
    }
    // SAFETY: mainAppService and status take no arguments and only read state.
    let status = unsafe { SMAppService::mainAppService().status() };
    match status {
        SMAppServiceStatus::Enabled => LoginStatus::On,
        SMAppServiceStatus::RequiresApproval => LoginStatus::NeedsApproval,
        _ => LoginStatus::Off,
    }
}

pub fn set(on: bool) -> Result<LoginStatus, String> {
    if !available() {
        return Err("Move DevSpace to Applications to open it at login.".into());
    }
    // SAFETY: register/unregister on the app's own login item.
    let result = unsafe {
        let service = SMAppService::mainAppService();
        if on {
            service.registerAndReturnError()
        } else {
            service.unregisterAndReturnError()
        }
    };
    result.map_err(|e| e.localizedDescription().to_string())?;
    Ok(status())
}

/// Opens System Settings → General → Login Items, to approve or remove it.
pub fn open_settings() {
    // SAFETY: a class method that only opens System Settings.
    unsafe { SMAppService::openSystemSettingsLoginItems() };
}
