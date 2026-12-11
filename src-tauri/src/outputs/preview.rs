//! A publishing tool's preview: the JSON file named by its manifest's
//! `preview`, which its own dry run writes (an earlier pipeline step, say),
//! listing what it would publish. The pipeline run's page shows it before
//! Continue, beside the earlier steps' reports, and a finished run's page shows
//! it in a Preview tab (the file is the tool's latest, not a copy per run).
//! Like other outputs it holds client data: shown in the app, never sent
//! anywhere.
//!
//! The file is read only through a plain path inside the tool's folder: no
//! `..`, no symlinks on the way, no hidden, `node_modules` or `private`
//! folders. Its images are read only when an item names them.
//!
//! Layout (every field but `items[].title` may be left out):
//!
//! ```json
//! {
//!   "label": "Tickets",
//!   "title": "What push would write to Jira",
//!   "summary": "7 created, 51 updated, 1 left alone",
//!   "also": ["Create the page epic Reviews"],
//!   "items": [{
//!     "id": "figma-atom-1-2", "key": "CDC-12", "title": "Atom - Button",
//!     "action": "Update", "tags": ["Done → To Do"], "reason": "Why",
//!     "body": "Markdown", "comment": "Markdown", "image": "images/x.png",
//!     "skipped": false
//!   }]
//! }
//! ```

use std::fs;
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use specta::Type;

use super::{OutputContent, is_private, private_dirs};
use crate::manifest::scan::Project;
use crate::manifest::types::Manifest;

/// A preview bigger than this isn't read.
const MAX_PREVIEW: u64 = 10 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum PreviewError {
    #[error("{0} has no preview.")]
    NoPreview(String),
    #[error("The preview {0} isn't a plain file inside the tool's folder.")]
    Unsafe(String),
    #[error("The preview {0} is over 10 MB.")]
    TooBig(String),
    #[error("The preview {path} isn't readable: {error}")]
    Invalid { path: String, error: String },
    #[error("{0} isn't an image in the preview.")]
    NoImage(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

impl From<PreviewError> for crate::error::AppError {
    fn from(err: PreviewError) -> Self {
        use crate::error::AppError;
        match err {
            PreviewError::NoPreview(_) | PreviewError::NoImage(_) => {
                AppError::NotFound(err.to_string())
            }
            PreviewError::Io(e) => AppError::Io(e.to_string()),
            _ => AppError::Invalid(err.to_string()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    /// The tab's name, e.g. "Tickets". Defaults to "Preview".
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    /// One line on everything it would do.
    #[serde(default)]
    pub summary: Option<String>,
    /// What else it would do that needs no review, one line each.
    #[serde(default)]
    pub also: Vec<String>,
    #[serde(default)]
    pub items: Vec<PreviewItem>,
    /// When the file was last written, in seconds since 1970, from the file
    /// itself.
    #[serde(default, skip_deserializing)]
    pub modified: u32,
}

/// One thing it would publish, e.g. a ticket.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PreviewItem {
    #[serde(default)]
    pub id: String,
    /// Shown in mono, e.g. a ticket key; none for something new.
    #[serde(default)]
    pub key: Option<String>,
    pub title: String,
    /// What happens to it, e.g. "Create", "Update", "Left alone".
    #[serde(default)]
    pub action: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    /// Why, e.g. the reviewer's reason.
    #[serde(default)]
    pub reason: Option<String>,
    /// What it would write, in Markdown.
    #[serde(default)]
    pub body: Option<String>,
    /// A comment it would add, in Markdown.
    #[serde(default)]
    pub comment: Option<String>,
    /// An image, relative to the preview file's folder.
    #[serde(default)]
    pub image: Option<String>,
    /// Left alone: listed so it's clear why.
    #[serde(default)]
    pub skipped: bool,
}

/// A path a manifest may give as `preview`: plain folder names down to a
/// `.json` file, nothing hidden.
pub fn is_preview_path(path: &str) -> bool {
    path.ends_with(".json") && plain(Path::new(path))
}

fn plain(path: &Path) -> bool {
    path.components().count() > 0
        && path.components().all(|c| match c {
            Component::Normal(name) => {
                let name = name.to_string_lossy();
                !name.starts_with('.') && name != "node_modules"
            }
            _ => false,
        })
}

/// `rel` under the tool's folder, if it exists and nothing on the way is a
/// symlink or private. `Ok(None)` when it isn't there (yet).
fn resolve(root: &Path, rel: &str, private: &[PathBuf]) -> Result<Option<PathBuf>, PreviewError> {
    if !plain(Path::new(rel)) {
        return Err(PreviewError::Unsafe(rel.to_string()));
    }
    let mut path = root.to_path_buf();
    for part in Path::new(rel).components() {
        path.push(part);
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(PreviewError::Unsafe(rel.to_string()));
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        }
    }
    if is_private(&path, private) || !path.is_file() {
        return Err(PreviewError::Unsafe(rel.to_string()));
    }
    Ok(Some(path))
}

fn preview_path<'a>(manifest: &'a Manifest, tool_id: &str) -> Result<&'a str, PreviewError> {
    manifest
        .tools
        .iter()
        .find(|t| t.id == tool_id)
        .and_then(|t| t.preview.as_deref())
        .ok_or_else(|| PreviewError::NoPreview(tool_id.to_string()))
}

/// The tool's preview, or `None` when it hasn't been written.
pub fn read(
    project: &Project,
    manifest: &Manifest,
    tool_id: &str,
) -> Result<Option<Preview>, PreviewError> {
    let rel = preview_path(manifest, tool_id)?;
    let root = Path::new(&project.dir);
    let Some(path) = resolve(root, rel, &private_dirs(root, manifest))? else {
        return Ok(None);
    };
    let meta = fs::metadata(&path)?;
    if meta.len() > MAX_PREVIEW {
        return Err(PreviewError::TooBig(rel.to_string()));
    }
    let mut text = String::new();
    fs::File::open(&path)?
        .take(MAX_PREVIEW)
        .read_to_string(&mut text)?;
    let mut preview: Preview = serde_json::from_str(&text).map_err(|e| PreviewError::Invalid {
        path: rel.to_string(),
        error: e.to_string(),
    })?;
    preview.modified = u32::try_from(meta.mtime()).unwrap_or(0);
    Ok(Some(preview))
}

/// An image one of the preview's items names, as a `data:` URL.
pub fn image(
    project: &Project,
    manifest: &Manifest,
    tool_id: &str,
    image: &str,
) -> Result<OutputContent, PreviewError> {
    let preview = read(project, manifest, tool_id)?
        .ok_or_else(|| PreviewError::NoImage(image.to_string()))?;
    let is_image = matches!(super::kind_of(image), super::OutputKind::Image);
    if !is_image
        || !preview
            .items
            .iter()
            .any(|i| i.image.as_deref() == Some(image))
    {
        return Err(PreviewError::NoImage(image.to_string()));
    }
    let rel = Path::new(preview_path(manifest, tool_id)?)
        .parent()
        .unwrap_or(Path::new(""))
        .join(image);
    let root = Path::new(&project.dir);
    let path = resolve(root, &rel.to_string_lossy(), &private_dirs(root, manifest))?
        .ok_or_else(|| PreviewError::NoImage(image.to_string()))?;
    if fs::metadata(&path)?.len() > super::MAX_IMAGE {
        return Ok(OutputContent::External);
    }
    Ok(super::image(&path, image)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outputs::tests::project;

    fn write(root: &Path, rel: &str, text: &str) {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn manifest(preview: &str) -> serde_json::Value {
        serde_json::json!({
            "id": "p", "name": "P", "private": ["accounts"],
            "tools": [
                { "id": "push", "name": "Push", "kind": "script", "command": ["node", "push.js"],
                  "publishes": true, "preview": preview },
                { "id": "pull", "name": "Pull", "kind": "script", "command": ["node", "pull.js"] }
            ]
        })
    }

    #[test]
    fn paths_must_stay_plain() {
        assert!(is_preview_path("out/preview.json"));
        assert!(is_preview_path("preview.json"));
        for bad in [
            "../x/preview.json",
            "/tmp/preview.json",
            ".hidden/preview.json",
            "node_modules/x.json",
            "out/preview.txt",
            "",
        ] {
            assert!(!is_preview_path(bad), "{bad}");
        }
    }

    #[test]
    fn reads_the_preview_and_only_its_own_images() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let (p, m) = project(root, manifest("out/preview.json"));
        assert!(read(&p, &m, "push").unwrap().is_none(), "not written yet");
        assert!(matches!(
            read(&p, &m, "pull"),
            Err(PreviewError::NoPreview(_))
        ));

        write(
            root,
            "out/preview.json",
            r#"{ "label": "Tickets", "unknown": 1, "items": [
                { "id": "a", "key": "CDC-1", "title": "Atom", "action": "Update",
                  "body": "Hi", "image": "images/a.png" },
                { "title": "Left", "skipped": true }
            ] }"#,
        );
        write(root, "out/images/a.png", "png");
        write(root, "out/images/b.png", "png");
        let preview = read(&p, &m, "push").unwrap().unwrap();
        assert_eq!(preview.label.as_deref(), Some("Tickets"));
        assert_eq!(preview.items.len(), 2);
        assert!(preview.items[1].skipped);
        assert!(preview.modified > 0);

        assert!(matches!(
            image(&p, &m, "push", "images/a.png").unwrap(),
            OutputContent::Image { .. }
        ));
        for other in ["images/b.png", "../out/images/a.png", "preview.json"] {
            assert!(image(&p, &m, "push", other).is_err(), "{other}");
        }
    }

    #[test]
    fn never_follows_symlinks_or_reads_private_folders() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, "accounts/preview.json", r#"{ "items": [] }"#);
        std::os::unix::fs::symlink(root.join("accounts"), root.join("out")).unwrap();
        let (p, m) = project(root, manifest("out/preview.json"));
        assert!(matches!(read(&p, &m, "push"), Err(PreviewError::Unsafe(_))));

        let (p, m) = project(root, manifest("accounts/preview.json"));
        assert!(matches!(read(&p, &m, "push"), Err(PreviewError::Unsafe(_))));
    }

    #[test]
    fn says_why_a_broken_preview_is_unreadable() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(
            root,
            "out/preview.json",
            r#"{ "items": [{ "id": "no title" }] }"#,
        );
        let (p, m) = project(root, manifest("out/preview.json"));
        let err = read(&p, &m, "push").unwrap_err().to_string();
        assert!(err.contains("out/preview.json isn't readable"), "{err}");
    }
}
