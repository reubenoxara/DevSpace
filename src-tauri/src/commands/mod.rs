//! Tauri command handlers. Keep these thin: validate input, call into a
//! module, convert errors to `AppError`.

use serde::Serialize;
use specta::Type;
use tauri::State;

use crate::db::{self, Db};
use crate::error::AppResult;
use crate::paths::AppPaths;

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
