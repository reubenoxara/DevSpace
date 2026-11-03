//! Tool manifests: the `devspace.json` format, validation, scanning workspace
//! folders, and the in-memory registry the commands read from.

pub mod scan;
pub mod types;
pub mod validate;
pub mod watch;

use std::sync::RwLock;

pub use scan::Project;

use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::workspaces;

/// The last scan of every workspace. Rebuilt on demand, when workspaces change
/// and when the watcher sees a manifest or client file change.
#[derive(Default)]
pub struct Registry(RwLock<Option<Vec<Project>>>);

impl Registry {
    /// Returns the last scan, scanning first if there hasn't been one.
    pub fn get_or_scan(&self, db: &Db) -> AppResult<Vec<Project>> {
        if let Some(projects) = self.0.read().map_err(poisoned)?.as_ref() {
            return Ok(projects.clone());
        }
        self.rescan(db)
    }

    pub fn rescan(&self, db: &Db) -> AppResult<Vec<Project>> {
        let list = workspaces::list(&*db.lock()?)?;
        let projects = scan::scan_all(&list);
        *self.0.write().map_err(poisoned)? = Some(projects.clone());
        Ok(projects)
    }
}

fn poisoned<T>(_: T) -> AppError {
    AppError::Io("tool registry lock poisoned".into())
}
