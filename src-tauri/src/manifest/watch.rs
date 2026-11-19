//! Rescans when a manifest or client file changes in a workspace folder.
//!
//! What counts is a manifest, a `.env` file (client lists come from them) or a
//! runner agent's `agent.json`; a rescan sends `ProjectsChanged` to the
//! frontend. The folders watched are the workspace folders plus the folder of
//! any project with runner agents outside them (`commands::watch_paths`).

use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use notify::{RecommendedWatcher, RecursiveMode};
use notify_debouncer_mini::{DebounceEventResult, Debouncer, new_debouncer};
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use super::Registry;
use super::scan::is_manifest_name;
use crate::db::Db;
use crate::events::ProjectsChanged;

#[derive(Default)]
pub struct Watcher(Mutex<Option<Debouncer<RecommendedWatcher>>>);

impl Watcher {
    /// Replaces the current watch with one over `paths`. A folder that can't be
    /// watched (moved, deleted) is skipped; the Tools page still shows its scan.
    pub fn restart(&self, app: &AppHandle, paths: &[PathBuf]) {
        let handle = app.clone();
        let debouncer = new_debouncer(
            Duration::from_millis(500),
            move |result: DebounceEventResult| {
                let Ok(events) = result else { return };
                if events.iter().any(|e| is_relevant(&e.path)) {
                    let registry = handle.state::<Registry>();
                    let db = handle.state::<Db>();
                    if registry.rescan(&db).is_ok() {
                        let _ = ProjectsChanged.emit(&handle);
                    }
                }
            },
        );

        let Ok(mut debouncer) = debouncer else {
            return;
        };
        for path in paths {
            let _ = debouncer.watcher().watch(path, RecursiveMode::Recursive);
        }
        if let Ok(mut slot) = self.0.lock() {
            *slot = Some(debouncer);
        }
    }
}

/// Manifests, `.env` files (client lists come from them) and runner agents'
/// `agent.json` (each is a tool), outside folders the scanner skips anyway.
fn is_relevant(path: &Path) -> bool {
    let skipped = path.components().any(|c| match c {
        Component::Normal(name) => {
            let name = name.to_string_lossy();
            name == "node_modules" || name == "worktrees" || name == ".git"
        }
        _ => false,
    });
    if skipped {
        return false;
    }
    path.file_name()
        .is_some_and(|n| is_manifest_name(&n.to_string_lossy()))
        || path.extension().is_some_and(|e| e == "env")
        || path.file_name().is_some_and(|n| n == "agent.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reacts_to_manifests_and_env_files_only() {
        assert!(is_relevant(Path::new(
            "/w/Agents/jira-pickup/devspace.json"
        )));
        assert!(is_relevant(Path::new(
            "/w/DevSpace/manifests/jira-pickup.devspace.json"
        )));
        assert!(is_relevant(Path::new(
            "/w/Agents/jira-pickup/clients/fp.env"
        )));
        assert!(is_relevant(Path::new(
            "/w/DevSpace/agents/bug-triage/agent.json"
        )));
        assert!(!is_relevant(Path::new(
            "/w/Agents/jira-pickup/logs/run.log"
        )));
        assert!(!is_relevant(Path::new(
            "/w/app/node_modules/x/devspace.json"
        )));
        assert!(!is_relevant(Path::new(
            "/w/Agents/jira-pickup/worktrees/a/.env"
        )));
    }
}
