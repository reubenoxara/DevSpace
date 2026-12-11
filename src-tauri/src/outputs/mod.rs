//! The Outputs tab: files matching a manifest's `outputs` globs, and the
//! agent's git worktrees. Everything here only reads. Output files hold client
//! data: they're shown in the app and never sent anywhere.
//!
//! Globs are matched by walking only the folders a pattern can reach, without
//! following symlinks and never entering a `private` folder, so `accounts/` is
//! never listed even by `**/*`. Hidden and `node_modules` folders aren't
//! entered either.
//!
//! Files are grouped by the first ticket key in their name (`ABC-123`,
//! `NOTICKET-154`), and `name.roundN.ext` folds under `name.ext` as an earlier
//! round. Text is read up to 2 MB, images become `data:` URLs, and PDFs and
//! other files open in their default app. Links in Markdown open in the
//! browser through `open_url` (http and https only); the window never
//! navigates.

pub mod preview;
pub mod worktrees;

use std::fs;
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

use base64::Engine;
use regex::Regex;
use serde::Serialize;
use specta::Type;

use crate::manifest::scan::Project;
use crate::manifest::types::Manifest;

/// Stop listing an entry after this many files.
const MAX_FILES: usize = 2000;
/// How deep `**` goes below the pattern's fixed folders.
const MAX_DEPTH: usize = 8;
/// Text beyond this is cut off in the viewer.
const MAX_TEXT: u64 = 2 * 1024 * 1024;
/// Images beyond this are only opened in another app.
pub(crate) const MAX_IMAGE: u64 = 15 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum OutputError {
    #[error("{0} isn't one of this project's outputs.")]
    NotFound(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

impl From<OutputError> for crate::error::AppError {
    fn from(err: OutputError) -> Self {
        use crate::error::AppError;
        match err {
            OutputError::NotFound(_) => AppError::NotFound(err.to_string()),
            OutputError::Io(e) => AppError::Io(e.to_string()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum OutputKind {
    Markdown,
    Json,
    Text,
    Image,
    Pdf,
    Other,
}

#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OutputFile {
    /// The path relative to the project's root.
    pub id: String,
    /// Which `outputs` entry it matched.
    pub entry: u32,
    pub name: String,
    pub kind: OutputKind,
    pub size: u32,
    /// Seconds since 1970.
    pub modified: u32,
    /// The first ticket key in the name, e.g. `DE-3215` or `NOTICKET-154`.
    pub ticket: Option<String>,
    /// `2` for `report.round2.md`: an earlier round of `report.md`.
    pub round: Option<u32>,
    /// The name without `.roundN`, so rounds group with their latest file.
    pub base: String,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OutputEntry {
    pub label: String,
    pub glob: String,
    /// More files matched than are listed.
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Outputs {
    pub entries: Vec<OutputEntry>,
    /// Newest first.
    pub files: Vec<OutputFile>,
}

pub fn list(project: &Project, manifest: &Manifest) -> Outputs {
    let root = Path::new(&project.dir);
    let private = private_dirs(root, manifest);
    let mut entries = Vec::new();
    let mut files = Vec::new();
    for (i, output) in manifest.outputs.iter().enumerate() {
        let (found, truncated) = walk(root, &output.glob, &private);
        entries.push(OutputEntry {
            label: output.label.clone(),
            glob: output.glob.clone(),
            truncated,
        });
        files.extend(
            found
                .into_iter()
                .filter_map(|id| file_info(root, i as u32, id)),
        );
    }
    files.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.id.cmp(&b.id)));
    Outputs { entries, files }
}

pub(crate) fn private_dirs(root: &Path, manifest: &Manifest) -> Vec<PathBuf> {
    manifest
        .private
        .iter()
        .map(|p| {
            let dir = root.join(p);
            fs::canonicalize(&dir).unwrap_or(dir)
        })
        .collect()
}

pub(crate) fn is_private(path: &Path, private: &[PathBuf]) -> bool {
    let real = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    private.iter().any(|p| real.starts_with(p))
}

/// Paths relative to `root` matching `pattern`, and whether the list was cut short.
pub(crate) fn walk(root: &Path, pattern: &str, private: &[PathBuf]) -> (Vec<String>, bool) {
    let Ok(matcher) = glob::Pattern::new(pattern) else {
        return (Vec::new(), false);
    };
    let parts: Vec<&str> = pattern.split('/').collect();
    let fixed = parts
        .iter()
        .take_while(|p| !p.contains(['*', '?', '[']))
        .count();
    // The last part names files, so it's never a folder to start from.
    let fixed = fixed.min(parts.len() - 1);
    let base: String = parts[..fixed].join("/");
    // Without `**`, nothing deeper than the pattern can match.
    let depth = if pattern.contains("**") {
        MAX_DEPTH
    } else {
        parts.len() - fixed
    };
    let start = root.join(&base);
    if base.split('/').any(|p| p == "..") || is_private(&start, private) {
        return (Vec::new(), false);
    }

    let options = glob::MatchOptions {
        require_literal_separator: true,
        ..Default::default()
    };
    let mut found = Vec::new();
    let mut truncated = false;
    let mut stack = vec![(start, base, 1)];
    while let Some((dir, rel, level)) = stack.pop() {
        let Ok(read) = fs::read_dir(&dir) else {
            continue;
        };
        let mut names: Vec<_> = read.flatten().collect();
        names.sort_by_key(|e| e.file_name());
        for entry in names {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path_rel = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            };
            if kind.is_dir() {
                if level < depth
                    && !name.starts_with('.')
                    && name != "node_modules"
                    && !is_private(&entry.path(), private)
                {
                    stack.push((entry.path(), path_rel, level + 1));
                }
            } else if kind.is_file() && matcher.matches_with(&path_rel, options) {
                if found.len() == MAX_FILES {
                    truncated = true;
                    break;
                }
                found.push(path_rel);
            }
        }
    }
    (found, truncated)
}

fn file_info(root: &Path, entry: u32, id: String) -> Option<OutputFile> {
    let meta = fs::symlink_metadata(root.join(&id)).ok()?;
    let name = Path::new(&id).file_name()?.to_str()?.to_string();
    let (base, round) = split_round(&name);
    Some(OutputFile {
        kind: kind_of(&name),
        size: u32::try_from(meta.size()).unwrap_or(u32::MAX),
        modified: u32::try_from(meta.mtime()).unwrap_or(0),
        ticket: ticket_key(&name),
        round,
        base,
        name,
        id,
        entry,
    })
}

fn kind_of(name: &str) -> OutputKind {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    match ext.as_deref() {
        Some("md" | "markdown") => OutputKind::Markdown,
        Some("json" | "jsonl") => OutputKind::Json,
        Some("txt" | "log" | "diff" | "patch" | "csv" | "yml" | "yaml" | "xml" | "html") => {
            OutputKind::Text
        }
        Some("png" | "jpg" | "jpeg" | "gif" | "webp") => OutputKind::Image,
        Some("pdf") => OutputKind::Pdf,
        _ => OutputKind::Other,
    }
}

fn ticket_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?:^|[^A-Za-z0-9])([A-Z][A-Z0-9]+-[0-9]+)").expect("valid regex")
    })
}

/// The first `ABC-123` in a name, not counting one inside a longer word.
pub fn ticket_key(name: &str) -> Option<String> {
    ticket_re().captures(name).map(|c| c[1].to_string())
}

/// Every `ABC-123` in a text, in order, each once.
pub fn ticket_keys(text: &str) -> Vec<String> {
    let mut keys: Vec<String> = Vec::new();
    for c in ticket_re().captures_iter(text) {
        if !keys.iter().any(|k| k == &c[1]) {
            keys.push(c[1].to_string());
        }
    }
    keys
}

/// `report.round2.md` → (`report.md`, Some(2)).
fn split_round(name: &str) -> (String, Option<u32>) {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"^(.+)\.round([0-9]+)(\..+)?$").expect("valid regex"));
    match re.captures(name) {
        Some(c) => (
            format!("{}{}", &c[1], c.get(3).map_or("", |m| m.as_str())),
            c[2].parse().ok(),
        ),
        None => (name.to_string(), None),
    }
}

/// An output, if the manifest's outputs list it.
pub fn find(
    project: &Project,
    manifest: &Manifest,
    id: &str,
) -> Result<(OutputFile, PathBuf), OutputError> {
    // Listing again is what checks the id; a crafted one like `../x` never matches.
    if Path::new(id)
        .components()
        .any(|c| !matches!(c, Component::Normal(_)))
    {
        return Err(OutputError::NotFound(id.to_string()));
    }
    let file = list(project, manifest)
        .files
        .into_iter()
        .find(|f| f.id == id)
        .ok_or_else(|| OutputError::NotFound(id.to_string()))?;
    let path = Path::new(&project.dir).join(&file.id);
    Ok((file, path))
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum OutputContent {
    Text {
        text: String,
        truncated: bool,
    },
    /// A `data:` URL, since the webview can't load files itself.
    Image {
        data_url: String,
    },
    /// Opened in another app instead.
    External,
}

pub fn read(
    project: &Project,
    manifest: &Manifest,
    id: &str,
) -> Result<OutputContent, OutputError> {
    let (file, path) = find(project, manifest, id)?;
    let size = u64::from(file.size);
    Ok(match file.kind {
        OutputKind::Markdown | OutputKind::Json | OutputKind::Text => {
            let mut bytes = Vec::new();
            fs::File::open(&path)?
                .take(MAX_TEXT)
                .read_to_end(&mut bytes)?;
            OutputContent::Text {
                text: String::from_utf8_lossy(&bytes).into_owned(),
                truncated: size > MAX_TEXT,
            }
        }
        OutputKind::Image if size <= MAX_IMAGE => image(&path, &file.name)?,
        _ => OutputContent::External,
    })
}

/// An image file as a `data:` URL, its type from `name`'s extension.
pub(crate) fn image(path: &Path, name: &str) -> std::io::Result<OutputContent> {
    let mime = match name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()) {
        Some(e) if e == "jpg" || e == "jpeg" => "image/jpeg",
        Some(e) if e == "gif" => "image/gif",
        Some(e) if e == "webp" => "image/webp",
        _ => "image/png",
    };
    let data = base64::engine::general_purpose::STANDARD.encode(fs::read(path)?);
    Ok(OutputContent::Image {
        data_url: format!("data:{mime};base64,{data}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn project(root: &Path, manifest: serde_json::Value) -> (Project, Manifest) {
        let manifest: Manifest = serde_json::from_value(manifest).unwrap();
        let project = Project {
            id: "p".into(),
            name: "P".into(),
            manifest_path: String::new(),
            display_manifest_path: String::new(),
            dir: root.to_string_lossy().into_owned(),
            display_dir: String::new(),
            workspace_id: 1,
            manifest: Some(manifest.clone()),
            errors: vec![],
            agent_problems: Vec::new(),
            agent_variants: Default::default(),
            clients: vec![],
            client_options: vec![],
        };
        (project, manifest)
    }

    fn write(root: &Path, rel: &str, text: &str) {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    #[test]
    fn finds_tickets_and_rounds() {
        assert_eq!(
            ticket_key("funkypigeonltd__funkypigeon-web-monorepo-DE-3215-pr3610.md").as_deref(),
            Some("DE-3215")
        );
        assert_eq!(
            ticket_key("ChillInsurance__CMS-Frontend-NOTICKET-154-pr154.md").as_deref(),
            Some("NOTICKET-154")
        );
        assert_eq!(ticket_key("PXM-1817.md").as_deref(), Some("PXM-1817"));
        assert_eq!(ticket_key("aDE-1.md"), None);
        assert_eq!(ticket_key("PR=3582.json"), None);

        assert_eq!(
            split_round("x-DE-1-pr2.round1.md"),
            ("x-DE-1-pr2.md".into(), Some(1))
        );
        assert_eq!(
            split_round("x.round12.ui.json"),
            ("x.ui.json".into(), Some(12))
        );
        assert_eq!(split_round("x.md"), ("x.md".into(), None));
    }

    #[test]
    fn lists_matching_files_newest_first_and_never_private_ones() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, "reports/a-DE-1.md", "# A");
        write(root, "reports/a-DE-1.round1.md", "# A, round 1");
        write(root, "reports/a-DE-1.ui.json", "{}");
        write(root, "reports/deep/no.md", "not matched by reports/*.md");
        write(root, "results/x/y/trace.zip", "z");
        write(root, "results/.hidden/z.png", "z");
        write(root, "accounts/creds.md", "never");
        write(root, "shot.png", "png");
        std::os::unix::fs::symlink(root.join("accounts"), root.join("results/link")).unwrap();
        let old = fs::File::options()
            .write(true)
            .open(root.join("reports/a-DE-1.round1.md"))
            .unwrap();
        old.set_modified(
            std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000),
        )
        .unwrap();

        let (p, m) = project(
            root,
            serde_json::json!({
                "id": "p", "name": "P", "tools": [], "private": ["accounts"],
                "outputs": [
                    { "label": "Reports", "glob": "reports/*.md" },
                    { "label": "Results", "glob": "results/**/*" },
                    { "label": "Shots", "glob": "*.png" },
                    { "label": "Everything", "glob": "**/*.md" }
                ]
            }),
        );
        let outputs = list(&p, &m);
        let ids = |entry: u32| -> Vec<String> {
            let mut v: Vec<_> = outputs
                .files
                .iter()
                .filter(|f| f.entry == entry)
                .map(|f| f.id.clone())
                .collect();
            v.sort();
            v
        };
        assert_eq!(ids(0), ["reports/a-DE-1.md", "reports/a-DE-1.round1.md"]);
        assert_eq!(ids(1), ["results/x/y/trace.zip"]);
        assert_eq!(ids(2), ["shot.png"]);
        assert_eq!(
            ids(3),
            [
                "reports/a-DE-1.md",
                "reports/a-DE-1.round1.md",
                "reports/deep/no.md"
            ]
        );
        assert!(
            !outputs
                .files
                .iter()
                .any(|f| f.id.contains("accounts") || f.id.contains("link"))
        );

        let round = outputs
            .files
            .iter()
            .find(|f| f.id == "reports/a-DE-1.round1.md")
            .unwrap();
        assert_eq!(
            (round.round, round.base.as_str(), round.ticket.as_deref()),
            (Some(1), "a-DE-1.md", Some("DE-1"))
        );
        // The old round sorts last.
        assert_eq!(outputs.files.last().unwrap().id, "reports/a-DE-1.round1.md");
    }

    #[test]
    fn reads_only_listed_outputs() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, "reports/r.md", "# Report");
        write(root, "secret.md", "not an output");
        write(root, "shot.png", "\u{89}PNG");
        let (p, m) = project(
            root,
            serde_json::json!({
                "id": "p", "name": "P", "tools": [],
                "outputs": [{ "label": "R", "glob": "reports/*.md" }, { "label": "S", "glob": "*.png" }]
            }),
        );
        match read(&p, &m, "reports/r.md").unwrap() {
            OutputContent::Text { text, truncated } => {
                assert_eq!((text.as_str(), truncated), ("# Report", false))
            }
            other => panic!("{other:?}"),
        }
        assert!(
            matches!(read(&p, &m, "shot.png").unwrap(), OutputContent::Image { data_url } if data_url.starts_with("data:image/png;base64,"))
        );
        for id in ["secret.md", "reports/../secret.md", "/etc/hosts"] {
            assert!(
                matches!(read(&p, &m, id), Err(OutputError::NotFound(_))),
                "{id}"
            );
        }
    }

    /// Lists the real tools' outputs and worktrees, printing counts only.
    /// `cargo test real_outputs -- --ignored --nocapture`
    #[test]
    #[ignore = "reads the real tools' folders"]
    fn real_outputs() {
        let dir = crate::paths::tools_manifests()
            .expect("the tools' manifests: set DEVSPACE_TOOLS_MANIFESTS");
        let env = crate::shell_env::ShellEnv::default().get();
        for name in ["code-review", "jira-pickup"] {
            let p =
                crate::manifest::scan::load_project(&dir.join(format!("{name}.devspace.json")), 1);
            let m = p.manifest.clone().unwrap();
            let started = std::time::Instant::now();
            let outputs = list(&p, &m);
            let with_ticket = outputs.files.iter().filter(|f| f.ticket.is_some()).count();
            let rounds = outputs.files.iter().filter(|f| f.round.is_some()).count();
            assert!(!outputs.files.iter().any(|f| f.id.starts_with("accounts")));
            println!(
                "{name}: {} outputs ({with_ticket} with a ticket, {rounds} earlier rounds) in {:?}",
                outputs.files.len(),
                started.elapsed()
            );
            if let Some(f) = outputs
                .files
                .iter()
                .find(|f| f.kind == OutputKind::Markdown)
            {
                assert!(matches!(
                    read(&p, &m, &f.id).unwrap(),
                    OutputContent::Text { .. }
                ));
            }
            let started = std::time::Instant::now();
            let trees = worktrees::list(&p, &m, &env);
            let ok = trees.iter().filter(|t| t.error.is_none()).count();
            let based = trees.iter().filter(|t| t.base.is_some()).count();
            println!(
                "{name}: {} worktrees, {ok} readable, {based} with a base, in {:?}",
                trees.len(),
                started.elapsed()
            );
            if let Some(t) = trees.iter().find(|t| t.base.is_some()) {
                let started = std::time::Instant::now();
                let d = worktrees::diff(&p, &m, &t.id, &env).unwrap();
                println!(
                    "{name}: one diff has {} files, {} bytes, in {:?}",
                    d.files.len(),
                    d.diff.len(),
                    started.elapsed()
                );
            }
        }
    }
}
