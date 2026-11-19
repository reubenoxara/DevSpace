//! Tool manifests: the `devspace.json` format, validation, scanning workspace
//! folders, and the in-memory registry the commands read from.
//!
//! A manifest describes one project: a folder of related tools that share
//! clients, config files and outputs. The user's manifests are kept together
//! in this repo's `manifests/` folder as `<id>.devspace.json`, each with a
//! `root` naming its tool folder, so the tool repos stay untouched; every
//! other path in a manifest is relative to that root.
//!
//! The scan lives in memory ([`Registry`]), never in SQLite. A project with
//! any error is listed with its errors, and none of its tools can be opened
//! or run. The Rust types in `types.rs` are the format's source of truth.

pub mod command;
pub mod scan;
pub mod types;
pub mod validate;
pub mod watch;

use std::sync::RwLock;

pub use scan::Project;
use types::{Manifest, Tool};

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

    /// One tool by its project and tool id, from a manifest without errors.
    /// A project whose manifest is valid, with its manifest.
    pub fn find_project(&self, db: &Db, project_id: &str) -> AppResult<(Project, Manifest)> {
        let project = self
            .get_or_scan(db)?
            .into_iter()
            .find(|p| p.id == project_id)
            .ok_or_else(|| AppError::NotFound(format!("project {project_id}")))?;
        let manifest = project
            .manifest
            .clone()
            .filter(|_| project.errors.is_empty())
            .ok_or_else(|| AppError::Invalid(format!("{} has manifest errors.", project.name)))?;
        Ok((project, manifest))
    }

    pub fn find_tool(
        &self,
        db: &Db,
        project_id: &str,
        tool_id: &str,
    ) -> AppResult<(Project, Tool)> {
        let projects = self.get_or_scan(db)?;
        let project = projects
            .into_iter()
            .find(|p| p.id == project_id)
            .ok_or_else(|| AppError::NotFound(format!("project {project_id}")))?;
        let tool = project
            .manifest
            .as_ref()
            .and_then(|m| m.tools.iter().find(|t| t.id == tool_id))
            .cloned()
            .ok_or_else(|| AppError::NotFound(format!("tool {project_id}/{tool_id}")))?;
        Ok((project, tool))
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
