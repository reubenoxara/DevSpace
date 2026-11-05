//! Commands for the Outputs tab. Files and worktrees are named by the ids the
//! list commands gave, and checked against the manifest again each time.

use std::path::PathBuf;

use serde::Deserialize;
use specta::Type;
use tauri::{AppHandle, Manager};

use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::manifest::Registry;
use crate::manifest::scan::Project;
use crate::manifest::types::Manifest;
use crate::outputs::{self, OutputContent, Outputs, worktrees};
use crate::shell_env::ShellEnv;

fn project(app: &AppHandle, project_id: &str) -> AppResult<(Project, Manifest)> {
    app.state::<Registry>()
        .find_project(&app.state::<Db>(), project_id)
}

#[tauri::command]
#[specta::specta]
pub async fn list_outputs(app: AppHandle, project_id: String) -> AppResult<Outputs> {
    let (project, manifest) = project(&app, &project_id)?;
    Ok(outputs::list(&project, &manifest))
}

#[tauri::command]
#[specta::specta]
pub async fn read_output(
    app: AppHandle,
    project_id: String,
    id: String,
) -> AppResult<OutputContent> {
    let (project, manifest) = project(&app, &project_id)?;
    Ok(outputs::read(&project, &manifest, &id)?)
}

/// What a publishing tool would publish, from the file its dry run wrote;
/// `None` until one has been written.
#[tauri::command]
#[specta::specta]
pub async fn read_tool_preview(
    app: AppHandle,
    project_id: String,
    tool_id: String,
) -> AppResult<Option<outputs::preview::Preview>> {
    let (project, manifest) = project(&app, &project_id)?;
    Ok(outputs::preview::read(&project, &manifest, &tool_id)?)
}

/// An image one of the preview's items names.
#[tauri::command]
#[specta::specta]
pub async fn read_tool_preview_image(
    app: AppHandle,
    project_id: String,
    tool_id: String,
    image: String,
) -> AppResult<OutputContent> {
    let (project, manifest) = project(&app, &project_id)?;
    Ok(outputs::preview::image(
        &project, &manifest, &tool_id, &image,
    )?)
}

#[tauri::command]
#[specta::specta]
pub async fn list_worktrees(
    app: AppHandle,
    project_id: String,
) -> AppResult<Vec<worktrees::Worktree>> {
    let (project, manifest) = project(&app, &project_id)?;
    let env = app.state::<ShellEnv>().get();
    Ok(worktrees::list(&project, &manifest, &env))
}

#[tauri::command]
#[specta::specta]
pub async fn worktree_diff(
    app: AppHandle,
    project_id: String,
    id: String,
) -> AppResult<worktrees::WorktreeDiff> {
    let (project, manifest) = project(&app, &project_id)?;
    let env = app.state::<ShellEnv>().get();
    Ok(worktrees::diff(&project, &manifest, &id, &env)?)
}

#[derive(Debug, Clone, Copy, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ShowIn {
    /// Select it in a Finder window.
    Finder,
    /// Open it in the app macOS uses for its type.
    DefaultApp,
}

#[derive(Debug, Clone, Copy, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum OutputTarget {
    File,
    Worktree,
}

/// Shows an output file or a worktree folder in Finder or its default app.
#[tauri::command]
#[specta::specta]
pub async fn show_output(
    app: AppHandle,
    project_id: String,
    target: OutputTarget,
    id: String,
    show_in: ShowIn,
) -> AppResult<()> {
    let (project, manifest) = project(&app, &project_id)?;
    let path: PathBuf = match target {
        OutputTarget::File => outputs::find(&project, &manifest, &id)?.1,
        OutputTarget::Worktree => {
            let env = app.state::<ShellEnv>().get();
            let tree = worktrees::list(&project, &manifest, &env)
                .into_iter()
                .find(|t| t.id == id)
                .ok_or_else(|| AppError::NotFound(format!("worktree {id}")))?;
            PathBuf::from(&project.dir).join(tree.id)
        }
    };
    let mut open = std::process::Command::new("/usr/bin/open");
    if matches!(show_in, ShowIn::Finder) {
        open.arg("-R");
    }
    open.arg(&path).spawn()?;
    Ok(())
}

/// Opens a link from a report in the default browser. Web links only.
#[tauri::command]
#[specta::specta]
pub fn open_url(url: String) -> AppResult<()> {
    open_in_browser(&url)
}

/// Opens an http(s) link in the default browser; anything else is refused.
pub fn open_in_browser(url: &str) -> AppResult<()> {
    if !(url.starts_with("https://") || url.starts_with("http://"))
        || url.contains(char::is_whitespace)
    {
        return Err(AppError::Invalid("Only web links can be opened.".into()));
    }
    std::process::Command::new("/usr/bin/open")
        .arg(url)
        .spawn()?;
    Ok(())
}
