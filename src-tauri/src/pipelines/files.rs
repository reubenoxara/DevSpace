//! Pipelines as files: `<id>.json` directly in the folder a manifest's
//! `pipelines` names (relative to its `root`, e.g. `../pipelines`), so they
//! live in the repo and are shared like agents. Only real files with slug
//! names, up to 1 MB, are read, written or moved to the Trash; never a
//! symbolic link. Every save names the version of the file it saw, and a file
//! that changed since is a conflict.
//!
//! Files are written in serde's pretty JSON layout, so Prettier skips the
//! repo's `pipelines/` folder. New pipelines go in the first project's folder,
//! named after the pipeline; deleting moves the file to the Trash, and its
//! past runs keep the definition they ran. A test checks every committed
//! pipeline against the manifests.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::Serialize;
use specta::Type;

use super::PipelineDef;
use crate::config::version;
use crate::envfile::write_atomic;
use crate::error::AppError;
use crate::manifest::scan::Project;

/// The largest pipeline file DevSpace reads or writes.
const MAX_FILE: u64 = 1024 * 1024;

/// Ids the Pipelines page's own routes use.
const RESERVED: [&str; 3] = ["runs", "orchestrations", "new"];

/// The schema, relative to a pipelines folder beside `schemas/`.
const SCHEMA: &str = "schemas/pipeline.schema.json";

#[derive(Debug, thiserror::Error)]
pub enum FileError {
    #[error("{0}")]
    Invalid(String),
    #[error("pipeline {0}")]
    NotFound(String),
    #[error("{0} changed since it was opened. Reload before saving.")]
    Conflict(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

impl From<FileError> for AppError {
    fn from(err: FileError) -> Self {
        match err {
            FileError::Invalid(m) => AppError::Invalid(m),
            FileError::NotFound(_) => AppError::NotFound(err.to_string()),
            FileError::Conflict(_) => AppError::Conflict(err.to_string()),
            FileError::Io(e) => AppError::Io(e.to_string()),
        }
    }
}

type FileResult<T> = Result<T, FileError>;

/// A folder of pipelines, from a project's manifest.
#[derive(Debug, Clone, PartialEq)]
pub struct Folder {
    pub project_id: String,
    pub dir: PathBuf,
}

/// The pipeline folders of projects without errors, by project id. New
/// pipelines go in the first.
pub fn folders(projects: &[Project]) -> Vec<Folder> {
    let mut out: Vec<Folder> = projects
        .iter()
        .filter(|p| p.errors.is_empty())
        .filter_map(|p| {
            let rel = p.manifest.as_ref()?.pipelines.as_deref()?;
            Some(Folder {
                project_id: p.id.clone(),
                dir: Path::new(&p.dir).join(rel),
            })
        })
        .collect();
    out.sort_by(|a, b| a.project_id.cmp(&b.project_id));
    out.dedup_by(|a, b| a.dir == b.dir);
    out
}

/// A pipeline's file and what's in it.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Pipeline {
    /// The file's name without `.json`.
    pub id: String,
    /// The project whose manifest names the folder.
    pub project_id: String,
    /// The file, with the home folder as `~`.
    pub file: String,
    pub def: PipelineDef,
    /// Changes whenever the file does; a save names the one it saw.
    pub version: String,
    /// When the file last changed.
    pub updated_at: String,
    /// What's wrong with the file itself (not JSON, or another file with
    /// the same id); a pipeline with any can't start or be saved.
    pub file_problems: Vec<String>,
    #[serde(skip)]
    pub path: PathBuf,
}

fn is_slug(s: &str) -> bool {
    let mut chars = s.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn read_limited(path: &Path) -> std::io::Result<String> {
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(MAX_FILE)
        .read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn modified(path: &Path) -> String {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| crate::agents::connect::iso_utc(d.as_secs() as i64))
        .unwrap_or_default()
}

fn read_one(folder: &Folder, id: &str, path: PathBuf) -> Pipeline {
    let mut file_problems = Vec::new();
    let def = match fs::metadata(&path) {
        Ok(m) if m.len() > MAX_FILE => {
            file_problems.push(format!("{id}.json is over 1 MB."));
            None
        }
        _ => match read_limited(&path) {
            Ok(text) => match serde_json::from_str::<PipelineDef>(&text) {
                Ok(def) => Some(def),
                Err(e) => {
                    file_problems.push(format!("{id}.json isn't a valid pipeline: {e}."));
                    None
                }
            },
            Err(e) => {
                file_problems.push(format!("Couldn't read {id}.json: {e}."));
                None
            }
        },
    };
    Pipeline {
        id: id.to_string(),
        project_id: folder.project_id.clone(),
        file: crate::paths::tilde(&path),
        def: def.unwrap_or(PipelineDef {
            name: id.to_string(),
            description: None,
            inputs: vec![],
            for_each: vec![],
            only: None,
            steps: vec![],
        }),
        version: version(&path),
        updated_at: modified(&path),
        file_problems,
        path,
    }
}

/// Every pipeline in the folders, by name. When two files share an id, the
/// first folder's is listed, with a problem naming the other.
pub fn list(folders: &[Folder]) -> Vec<Pipeline> {
    let mut out: Vec<Pipeline> = Vec::new();
    for folder in folders {
        let Ok(entries) = fs::read_dir(&folder.dir) else {
            continue;
        };
        let mut found: Vec<(String, PathBuf)> = entries
            .flatten()
            // DirEntry::file_type doesn't follow links, so a link isn't a file.
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .filter_map(|e| {
                let name = e.file_name().to_str()?.to_string();
                let id = name.strip_suffix(".json")?.to_string();
                (is_slug(&id) && !RESERVED.contains(&id.as_str())).then(|| (id, e.path()))
            })
            .collect();
        found.sort();
        for (id, path) in found {
            if let Some(first) = out.iter_mut().find(|p| p.id == id) {
                first.file_problems.push(format!(
                    "Another file also uses the id {id}: {}.",
                    crate::paths::tilde(&path)
                ));
                continue;
            }
            out.push(read_one(folder, &id, path));
        }
    }
    out.sort_by_key(|p| (p.def.name.to_lowercase(), p.id.clone()));
    out
}

pub fn get(folders: &[Folder], id: &str) -> Option<Pipeline> {
    list(folders).into_iter().find(|p| p.id == id)
}

/// A file id from a name: `Bug to draft PR` → `bug-to-draft-pr`.
fn slug_of(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out: String = out.trim_end_matches('-').chars().take(48).collect();
    let out = out.trim_end_matches('-').to_string();
    if out.is_empty() {
        "pipeline".into()
    } else {
        out
    }
}

/// The file's text: the definition, with the schema first when the folder
/// sits beside `schemas/`.
fn text_of(dir: &Path, def: &PipelineDef) -> String {
    let body = serde_json::to_string_pretty(def).unwrap_or_default();
    let schema = dir.parent().map(|p| p.join(SCHEMA));
    match (
        schema.is_some_and(|s| s.is_file()),
        body.strip_prefix("{\n"),
    ) {
        (true, Some(rest)) => format!("{{\n  \"$schema\": \"../{SCHEMA}\",\n{rest}\n"),
        _ => body + "\n",
    }
}

/// Saves a pipeline. With an `id`, overwrites its file if it's still the
/// `version` the editor opened; without one, makes a new file named after
/// the pipeline in the first folder. Returns the id.
pub fn save(
    folders: &[Folder],
    id: Option<&str>,
    def: &PipelineDef,
    expected: Option<&str>,
) -> FileResult<String> {
    let name = def.name.trim();
    if name.is_empty() || name.contains('\n') {
        return Err(FileError::Invalid("Give the pipeline a name.".into()));
    }
    let all = list(folders);
    if let Some(id) = id {
        let p = all
            .iter()
            .find(|p| p.id == id)
            .ok_or_else(|| FileError::NotFound(id.to_string()))?;
        if let Some(problem) = p.file_problems.first() {
            return Err(FileError::Invalid(format!(
                "Fix the file outside DevSpace first: {problem}"
            )));
        }
        if fs::symlink_metadata(&p.path).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(FileError::Invalid(format!(
                "{} is a symbolic link.",
                p.file
            )));
        }
        if expected != Some(version(&p.path).as_str()) {
            return Err(FileError::Conflict(format!("{id}.json")));
        }
        let dir = p.path.parent().unwrap_or(Path::new("."));
        write_atomic(&p.path, &text_of(dir, def), 0o644)?;
        return Ok(id.to_string());
    }
    let folder = folders.first().ok_or_else(|| {
        FileError::Invalid(
            "No folder for pipelines: add `\"pipelines\": \"../pipelines\"` to a manifest.".into(),
        )
    })?;
    let base = slug_of(name);
    let taken = |id: &str| {
        RESERVED.contains(&id)
            || all.iter().any(|p| p.id == id)
            || fs::symlink_metadata(folder.dir.join(format!("{id}.json"))).is_ok()
    };
    let id = std::iter::once(base.clone())
        .chain((2..).map(|n| format!("{base}-{n}")))
        .find(|id| !taken(id))
        .unwrap_or(base);
    fs::create_dir_all(&folder.dir)?;
    write_atomic(
        &folder.dir.join(format!("{id}.json")),
        &text_of(&folder.dir, def),
        0o644,
    )?;
    Ok(id)
}

/// Moves a pipeline's file to the Trash. Its past runs stay, with the
/// definition they ran.
pub fn delete(folders: &[Folder], id: &str) -> FileResult<()> {
    let p = get(folders, id).ok_or_else(|| FileError::NotFound(id.to_string()))?;
    crate::trash::move_to_trash(&p.path).map_err(FileError::Invalid)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipelines::tests::{def, step};

    fn folder(dir: &Path) -> Vec<Folder> {
        vec![Folder {
            project_id: "agents".into(),
            dir: dir.join("pipelines"),
        }]
    }

    #[test]
    fn saves_new_pipelines_as_files_named_after_them() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir_all(tmp.path().join("schemas")).unwrap();
        fs::write(tmp.path().join(SCHEMA), "{}").unwrap();
        let folders = folder(tmp.path());
        let mut d = def(vec![step("triage", &[], &[("ticket", "{inputs.ticket}")])]);
        d.name = "Bug to draft PR!".into();

        let id = save(&folders, None, &d, None).unwrap();
        assert_eq!(id, "bug-to-draft-pr");
        let text = fs::read_to_string(tmp.path().join("pipelines/bug-to-draft-pr.json")).unwrap();
        assert!(text.starts_with("{\n  \"$schema\": \"../schemas/pipeline.schema.json\",\n  \"name\": \"Bug to draft PR!\""), "{text}");
        assert_eq!(save(&folders, None, &d, None).unwrap(), "bug-to-draft-pr-2");

        let p = get(&folders, &id).unwrap();
        assert_eq!(p.def, d, "the $schema line is ignored when reading");
        assert!(p.file_problems.is_empty());
        assert_eq!(list(&folders).len(), 2);
    }

    #[test]
    fn a_save_needs_the_version_it_opened() {
        let tmp = tempfile::tempdir().unwrap();
        let folders = folder(tmp.path());
        let mut d = def(vec![]);
        d.name = "Runs".into();
        let id = save(&folders, None, &d, None).unwrap();
        assert_eq!(id, "runs-2", "`runs` is a route");
        let seen = get(&folders, &id).unwrap().version;

        assert!(matches!(
            save(&folders, Some(&id), &d, Some("old")),
            Err(FileError::Conflict(_))
        ));
        d.description = Some("Changed".into());
        save(&folders, Some(&id), &d, Some(&seen)).unwrap();
        assert_eq!(
            get(&folders, &id).unwrap().def.description.as_deref(),
            Some("Changed")
        );
        assert!(matches!(
            save(&folders, Some("nope"), &d, None),
            Err(FileError::NotFound(_))
        ));
        assert!(matches!(
            save(&[], None, &d, None),
            Err(FileError::Invalid(_))
        ));
    }

    #[test]
    fn lists_only_real_slug_files_and_reports_broken_ones() {
        let tmp = tempfile::tempdir().unwrap();
        let folders = folder(tmp.path());
        let dir = tmp.path().join("pipelines");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("broken.json"), "{ not json").unwrap();
        fs::write(dir.join("Not A Slug.json"), "{}").unwrap();
        fs::write(dir.join("notes.md"), "x").unwrap();
        fs::write(tmp.path().join("elsewhere.json"), r#"{"name":"x"}"#).unwrap();
        std::os::unix::fs::symlink(tmp.path().join("elsewhere.json"), dir.join("link.json"))
            .unwrap();

        let all = list(&folders);
        assert_eq!(
            all.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
            ["broken"]
        );
        assert!(all[0].file_problems[0].contains("isn't a valid pipeline"));
        let seen = all[0].version.clone();
        assert!(matches!(
            save(&folders, Some("broken"), &def(vec![]), Some(&seen)),
            Err(FileError::Invalid(_))
        ));

        // The same id in a second folder: the first is listed, with a problem.
        let other = tmp.path().join("other");
        fs::create_dir_all(&other).unwrap();
        fs::write(other.join("broken.json"), r#"{"name":"x"}"#).unwrap();
        let mut two = folders.clone();
        two.push(Folder {
            project_id: "zz".into(),
            dir: other,
        });
        let all = list(&two);
        assert_eq!(all.len(), 1);
        assert!(all[0].file_problems[1].contains("Another file also uses the id broken"));
    }

    #[test]
    fn slugs_names() {
        assert_eq!(slug_of("  Bug → draft PR (v2) "), "bug-draft-pr-v2");
        assert_eq!(slug_of("!!!"), "pipeline");
    }
}

#[cfg(test)]
mod bundled {
    use super::*;

    /// The pipelines committed in `pipelines/` read cleanly, and, where the
    /// tool folders are on this machine, have no problems.
    #[test]
    fn the_committed_pipelines_are_valid() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../manifests");
        let mut projects = Vec::new();
        for e in fs::read_dir(&dir).unwrap().flatten() {
            if e.file_name().to_string_lossy().ends_with(".devspace.json") {
                projects.push(crate::manifest::scan::load_project(&e.path(), 1));
            }
        }
        let folders = folders(&projects);
        assert_eq!(folders.len(), 1, "{folders:?}");
        let all = list(&folders);
        assert!(!all.is_empty());
        let on_this_machine = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../Agents/jira-pickup")
            .is_dir();
        for p in all {
            assert!(
                p.file_problems.is_empty(),
                "{}: {:?}",
                p.id,
                p.file_problems
            );
            if !on_this_machine {
                continue;
            }
            let problems = super::super::validate(&p.def, &|project, tool| {
                let p = projects.iter().find(|p| p.id == project)?;
                p.manifest
                    .as_ref()?
                    .tools
                    .iter()
                    .find(|t| t.id == tool)
                    .cloned()
            });
            assert!(problems.is_empty(), "{}: {problems:?}", p.id);
        }
    }
}
