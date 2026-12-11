//! The Config tab: the files a manifest lists in `configFiles`, and nothing
//! else. Files are named by an id the backend hands out (their path relative to
//! the project's root, e.g. `clients/FP_BAU.env`), and every command checks the
//! id against the manifest again, so the UI can't read or write any other path.
//!
//! Secret values never leave this module: a dotenv view carries at most the last
//! four characters of a secret, and a JSON file with a secret-looking key isn't
//! sent at all. A hint is given only for values of 12 characters or more.
//!
//! The tools' own secrets stay in these files (DevSpace's clients are
//! `crate::clients`). Saves take `set`/`remove` changes and the version the
//! editor opened; a file changed on disk since is a conflict. A new client file
//! (for a `clients/*.env`-style entry) is made from the folder's
//! `*.env.example`, else from an existing client's file, with every value
//! emptied.

use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::envfile::{self, EnvFileError};
use crate::manifest::scan::Project;
use crate::manifest::types::{ConfigFile, ConfigFormat, Manifest};
use crate::paths::tilde;
use crate::runs::redact::is_secret_key;

/// Secrets are shown as this plus their last four characters, when long enough.
const MASK: &str = "••••";
/// Shorter secrets show only the mask.
const MIN_HINT_LEN: usize = 12;

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("{0} isn't one of this project's config files.")]
    NotFound(String),
    #[error("{0}")]
    Invalid(String),
    #[error(
        "{0} changed on disk since you opened it. Reload it to see the changes, then edit again."
    )]
    Conflict(String),
    #[error(transparent)]
    EnvFile(#[from] EnvFileError),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

impl From<ConfigError> for crate::error::AppError {
    fn from(err: ConfigError) -> Self {
        use crate::error::AppError;
        match err {
            ConfigError::NotFound(_) => AppError::NotFound(err.to_string()),
            ConfigError::Conflict(_) => AppError::Conflict(err.to_string()),
            ConfigError::Io(e) => AppError::Io(e.to_string()),
            ConfigError::Invalid(_) | ConfigError::EnvFile(_) => AppError::Invalid(err.to_string()),
        }
    }
}

pub type ConfigResult<T> = Result<T, ConfigError>;

#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ConfigFileInfo {
    /// The path relative to the project's root, e.g. `clients/FP_BAU.env`.
    pub id: String,
    /// Which `configFiles` entry it comes from.
    pub entry: u32,
    pub label: Option<String>,
    pub format: ConfigFormat,
    pub name: String,
    /// What the entry's `*` matched, e.g. `FP_BAU` for `clients/*.env`.
    pub client: Option<String>,
    pub display_path: String,
    pub exists: bool,
    /// Permission bits, e.g. `0o600` (384).
    pub mode: Option<u32>,
    /// Other users on this Mac can read or change it. Shown as a warning for dotenv files.
    pub open_to_others: bool,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ConfigEntry {
    pub label: Option<String>,
    pub path: String,
    pub format: ConfigFormat,
    /// Whether "New client" can make a file for it: its file name has one `*`.
    pub can_add_client: bool,
}

/// One project's config: its `configFiles` entries and the files they match.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ConfigFiles {
    pub entries: Vec<ConfigEntry>,
    pub files: Vec<ConfigFileInfo>,
}

pub fn list(project: &Project, manifest: &Manifest) -> ConfigFiles {
    let root = Path::new(&project.dir);
    let private = private_dirs(root, manifest);
    let mut files = Vec::new();
    for (i, entry) in manifest.config_files.iter().enumerate() {
        for (id, client) in expand(root, &entry.path, &private) {
            let path = root.join(&id);
            if is_private(&path, &private) {
                continue;
            }
            files.push(info(i as u32, entry, id, client, &path));
        }
    }
    ConfigFiles {
        entries: manifest
            .config_files
            .iter()
            .map(|e| ConfigEntry {
                label: e.label.clone(),
                path: e.path.clone(),
                format: e.format,
                can_add_client: client_pattern(&e.path).is_some(),
            })
            .collect(),
        files,
    }
}

/// The files an entry names, as `(id, client)`. A plain path is listed even
/// when it doesn't exist yet, so it can be created; a pattern lists the files
/// it matches. Manifest validation only allows a wildcard in the file name, so
/// only the one folder is listed, and only when it isn't private.
fn expand(root: &Path, pattern: &str, private: &[PathBuf]) -> Vec<(String, Option<String>)> {
    if !pattern.contains(['*', '?', '[']) {
        return vec![(pattern.to_string(), None)];
    }
    let Some((dir, prefix, suffix)) = client_pattern(pattern) else {
        return Vec::new();
    };
    if is_private(&root.join(&dir), private) {
        return Vec::new();
    }
    let mut out: Vec<_> = fs::read_dir(root.join(&dir))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter_map(|name| {
            let client = name.strip_prefix(&prefix)?.strip_suffix(&suffix)?;
            (!client.is_empty()).then(|| (join(&dir, &name), Some(client.to_string())))
        })
        .collect();
    out.sort();
    out
}

/// For a pattern whose only wildcard is one `*` in the file name
/// (`clients/*.env`): its folder and the text around the `*`.
pub fn client_pattern(pattern: &str) -> Option<(String, String, String)> {
    let (dir, name) = match pattern.rsplit_once('/') {
        Some((d, n)) => (d, n),
        None => ("", pattern),
    };
    if dir.contains(['*', '?', '[']) || name.contains(['?', '[']) || name.matches('*').count() != 1
    {
        return None;
    }
    let (prefix, suffix) = name.split_once('*')?;
    Some((dir.to_string(), prefix.to_string(), suffix.to_string()))
}

fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_string()
    } else {
        format!("{dir}/{name}")
    }
}

fn info(
    entry: u32,
    cf: &ConfigFile,
    id: String,
    client: Option<String>,
    path: &Path,
) -> ConfigFileInfo {
    let meta = fs::metadata(path).ok().filter(|m| m.is_file());
    let mode = meta.as_ref().map(|m| m.permissions().mode() & 0o777);
    ConfigFileInfo {
        name: Path::new(&id)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| id.clone()),
        id,
        entry,
        label: cf.label.clone(),
        format: cf.format,
        client,
        display_path: tilde(&normalise(path)),
        exists: meta.is_some(),
        mode,
        open_to_others: mode.is_some_and(|m| m & 0o077 != 0),
    }
}

/// `a/b/../c` as `a/c`, for display, without touching the disk.
pub(crate) fn normalise(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

fn private_dirs(root: &Path, manifest: &Manifest) -> Vec<PathBuf> {
    manifest
        .private
        .iter()
        .map(|p| {
            let dir = root.join(p);
            fs::canonicalize(&dir).unwrap_or(dir)
        })
        .collect()
}

fn is_private(path: &Path, private: &[PathBuf]) -> bool {
    let real = fs::canonicalize(path)
        .or_else(|_| {
            path.parent()
                .map_or(Ok(path.to_path_buf()), fs::canonicalize)
        })
        .unwrap_or_else(|_| path.to_path_buf());
    private.iter().any(|p| real.starts_with(p))
}

/// Every existing dotenv config file, whose secret values run and service
/// output masks.
pub fn secret_files(project: &Project, manifest: &Manifest) -> Vec<PathBuf> {
    list(project, manifest)
        .files
        .into_iter()
        .filter(|f| f.format == ConfigFormat::Dotenv && f.exists)
        .map(|f| Path::new(&project.dir).join(f.id))
        .collect()
}

/// The file with this id, if the manifest lists it.
pub fn find(
    project: &Project,
    manifest: &Manifest,
    id: &str,
) -> ConfigResult<(ConfigFileInfo, PathBuf)> {
    let file = list(project, manifest)
        .files
        .into_iter()
        .find(|f| f.id == id)
        .ok_or_else(|| ConfigError::NotFound(id.to_string()))?;
    let path = Path::new(&project.dir).join(&file.id);
    Ok((file, path))
}

/// Changes whenever the file does, so a save can tell it's editing what the
/// user saw. Made from the modification time and size, nothing in the file.
pub(crate) fn version(path: &Path) -> String {
    match fs::metadata(path) {
        Ok(m) => format!("{}.{}-{}", m.mtime(), m.mtime_nsec(), m.size()),
        Err(_) => "missing".into(),
    }
}

fn check_version(path: &Path, name: &str, expected: &str) -> ConfigResult<()> {
    if version(path) == expected {
        Ok(())
    } else {
        Err(ConfigError::Conflict(name.to_string()))
    }
}

fn read_text(path: &Path) -> ConfigResult<String> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(e.into()),
    }
}

// ---- dotenv ----

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DotenvView {
    pub file: ConfigFileInfo,
    pub version: String,
    pub vars: Vec<EnvVar>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EnvVar {
    pub key: String,
    /// The value, or `None` for a secret, which is never sent.
    pub value: Option<String>,
    pub secret: bool,
    /// For a secret: `••••` and its last four characters when it's long enough.
    pub hint: Option<String>,
    pub empty: bool,
    /// The comment lines above it.
    pub comment: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum EnvChange {
    Set { key: String, value: String },
    Remove { key: String },
}

pub fn read_dotenv(project: &Project, manifest: &Manifest, id: &str) -> ConfigResult<DotenvView> {
    let (file, path) = find(project, manifest, id)?;
    if file.format != ConfigFormat::Dotenv {
        return Err(ConfigError::Invalid(format!(
            "{} isn't a dotenv file.",
            file.name
        )));
    }
    let version = version(&path);
    let text = read_text(&path)?;
    Ok(DotenvView {
        file,
        version,
        vars: view_vars(&envfile::parse(&text)),
    })
}

/// One entry per key, in the order keys first appear, with the value the shell
/// ends up with (the last one).
fn view_vars(file: &envfile::EnvFile) -> Vec<EnvVar> {
    view_vars_with(file, |key, _| is_secret_key(key))
}

/// A secret's hint: `••••` and its last four characters when it's long enough.
pub(crate) fn secret_hint(value: &str) -> Option<String> {
    let chars = value.chars().count();
    (chars >= MIN_HINT_LEN).then(|| {
        let last: String = value.chars().skip(chars - 4).collect();
        format!("{MASK}{last}")
    })
}

/// One variable as the editor shows it: a secret (by `secret(key, value)`)
/// carries at most its hint, never its value.
pub(crate) fn env_var(key: &str, value: &str, secret: bool, comment: Option<String>) -> EnvVar {
    EnvVar {
        key: key.to_string(),
        value: (!secret).then(|| value.to_string()),
        secret,
        hint: if secret { secret_hint(value) } else { None },
        empty: value.is_empty(),
        comment,
    }
}

/// [`view_vars`] with its own idea of which variables are secret.
pub(crate) fn view_vars_with(
    file: &envfile::EnvFile,
    secret: impl Fn(&str, &str) -> bool,
) -> Vec<EnvVar> {
    let mut out: Vec<EnvVar> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for var in file.vars() {
        let view = env_var(var.key, var.value, secret(var.key, var.value), var.comment);
        match index.get(var.key) {
            Some(&i) => {
                let comment = out[i].comment.take();
                out[i] = EnvVar {
                    comment: view.comment.or(comment),
                    ..view
                };
            }
            None => {
                index.insert(view.key.clone(), out.len());
                out.push(view);
            }
        }
    }
    out
}

/// Applies the changes to the file as it is on disk, if it hasn't changed since
/// `version`, and writes it back private to the user.
pub fn save_dotenv(
    project: &Project,
    manifest: &Manifest,
    id: &str,
    version_seen: &str,
    changes: &[EnvChange],
) -> ConfigResult<DotenvView> {
    let (file, path) = find(project, manifest, id)?;
    if file.format != ConfigFormat::Dotenv {
        return Err(ConfigError::Invalid(format!(
            "{} isn't a dotenv file.",
            file.name
        )));
    }
    check_version(&path, &file.name, version_seen)?;
    let mut env = envfile::parse(&read_text(&path)?);
    for change in changes {
        match change {
            EnvChange::Set { key, value } => env.set(key, value)?,
            EnvChange::Remove { key } => env.remove(key),
        }
    }
    envfile::write_atomic(&path, &env.render(), 0o600)?;
    read_dotenv(project, manifest, id)
}

/// Makes a config file readable and writable by the user only.
pub fn make_private(
    project: &Project,
    manifest: &Manifest,
    id: &str,
) -> ConfigResult<ConfigFileInfo> {
    let (_, path) = find(project, manifest, id)?;
    if fs::symlink_metadata(&path)?.file_type().is_symlink() {
        return Err(ConfigError::Invalid(
            "That file is a symbolic link; change the file it points to.".into(),
        ));
    }
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    Ok(find(project, manifest, id)?.0)
}

/// Makes `<name>` for an entry like `clients/*.env`, from the folder's example
/// file (`*.env.example`) or else an existing client's file, with every value
/// emptied. The new file is private to the user.
pub fn new_client(
    project: &Project,
    manifest: &Manifest,
    entry: u32,
    name: &str,
) -> ConfigResult<ConfigFileInfo> {
    let cf = manifest
        .config_files
        .get(entry as usize)
        .ok_or_else(|| ConfigError::NotFound(format!("configFiles[{entry}]")))?;
    let (dir, prefix, suffix) = client_pattern(&cf.path).ok_or_else(|| {
        ConfigError::Invalid(format!("{} isn't a per-client file pattern.", cf.path))
    })?;
    if cf.format != ConfigFormat::Dotenv {
        return Err(ConfigError::Invalid(
            "New clients need a dotenv pattern.".into(),
        ));
    }
    let valid = !name.is_empty()
        && name.len() <= 64
        && name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if !valid {
        return Err(ConfigError::Invalid(
            "Use letters, digits, _ and -, starting with a letter or digit.".into(),
        ));
    }
    let existing = list(project, manifest).files;
    if existing.iter().any(|f| {
        f.entry == entry
            && f.client
                .as_deref()
                .is_some_and(|c| c.eq_ignore_ascii_case(name))
    }) {
        return Err(ConfigError::Invalid(format!(
            "There's already a {name} client."
        )));
    }

    let root = Path::new(&project.dir);
    let folder = root.join(&dir);
    if is_private(&folder, &private_dirs(root, manifest)) {
        return Err(ConfigError::Invalid("That folder is private.".into()));
    }
    let template = example_file(&folder, &prefix, &suffix).or_else(|| {
        existing
            .iter()
            .find(|f| f.entry == entry && f.exists)
            .map(|f| root.join(&f.id))
    });
    let text = match template {
        Some(t) => envfile::parse(&fs::read_to_string(t)?).blanked().render(),
        None => String::new(),
    };

    let id = join(&dir, &format!("{prefix}{name}{suffix}"));
    fs::create_dir_all(&folder)?;
    let mut out = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(root.join(&id))?;
    std::io::Write::write_all(&mut out, text.as_bytes())?;
    fs::set_permissions(root.join(&id), fs::Permissions::from_mode(0o600))?;
    Ok(find(project, manifest, &id)?.0)
}

/// `client.env.example` for `*.env`: the first file named `<anything><suffix>.example`.
fn example_file(folder: &Path, prefix: &str, suffix: &str) -> Option<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(folder)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let base = name.strip_suffix(".example")?;
            (base.starts_with(prefix) && base.ends_with(suffix)).then(|| e.path())
        })
        .filter(|p| p.is_file())
        .collect();
    found.sort();
    found.into_iter().next()
}

// ---- JSON ----

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct JsonView {
    pub file: ConfigFileInfo,
    pub version: String,
    /// The file's text, or `None` when it holds secret-looking keys.
    pub text: Option<String>,
    /// Secret-looking keys that kept the text from being sent.
    pub secret_keys: Vec<String>,
}

pub fn read_json(project: &Project, manifest: &Manifest, id: &str) -> ConfigResult<JsonView> {
    let (file, path) = find(project, manifest, id)?;
    if file.format != ConfigFormat::Json {
        return Err(ConfigError::Invalid(format!(
            "{} isn't a JSON file.",
            file.name
        )));
    }
    let version = version(&path);
    let text = read_text(&path)?;
    // Found by name in the text, so a file that isn't valid JSON is checked too.
    let mut secret_keys: Vec<String> = json_key_re()
        .captures_iter(&text)
        .map(|c| c[1].to_string())
        .filter(|k| is_secret_key(k))
        .collect();
    secret_keys.sort();
    secret_keys.dedup();
    Ok(JsonView {
        file,
        version,
        text: secret_keys.is_empty().then_some(text),
        secret_keys,
    })
}

fn json_key_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#""((?:[^"\\]|\\.)*)"\s*:"#).expect("valid regex"))
}

/// Saves valid JSON, keeping the file's permissions.
pub fn save_json(
    project: &Project,
    manifest: &Manifest,
    id: &str,
    version_seen: &str,
    text: &str,
) -> ConfigResult<JsonView> {
    let current = read_json(project, manifest, id)?;
    if current.text.is_none() {
        return Err(ConfigError::Invalid(
            "This file holds secrets, so DevSpace doesn't edit it.".into(),
        ));
    }
    let path = Path::new(&project.dir).join(&current.file.id);
    check_version(&path, &current.file.name, version_seen)?;
    if let Err(e) = serde_json::from_str::<serde_json::Value>(text) {
        // serde_json's message names the line and column, not the text.
        return Err(ConfigError::Invalid(format!("That isn't valid JSON: {e}.")));
    }
    envfile::write_atomic(&path, text, current.file.mode.unwrap_or(0o644))?;
    read_json(project, manifest, id)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "ATATT3xFfGF0-very-secret-token-9f2c";

    struct Fixture {
        _dir: tempfile::TempDir,
        project: Project,
        manifest: Manifest,
        root: PathBuf,
    }

    fn setup() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("jira-pickup");
        fs::create_dir_all(root.join("clients")).unwrap();
        fs::create_dir_all(root.join("accounts")).unwrap();
        fs::write(
            root.join("env"),
            format!("# Shared\nJIRA_URL=https://x.atlassian.net\nJIRA_API_TOKEN={TOKEN}\n"),
        )
        .unwrap();
        fs::write(
            root.join("clients/FP_BAU.env"),
            format!("# Jira\nJIRA_EMAIL=me@example.com\nJIRA_API_TOKEN='{TOKEN}'\nSHORT_KEY=abc\n"),
        )
        .unwrap();
        fs::write(
            root.join("clients/client.env.example"),
            "# Copy me\nJIRA_EMAIL=you@example.com\nJIRA_API_TOKEN=paste-here\n",
        )
        .unwrap();
        fs::write(root.join("clients/README.md"), "not config").unwrap();
        fs::write(root.join("accounts/a.env"), "SECRET=1\n").unwrap();
        fs::write(root.join("settings.json"), "{\n  \"model\": \"opus\"\n}\n").unwrap();
        fs::write(
            root.join("claude.json"),
            format!("{{\"oauthToken\": \"{TOKEN}\"}}"),
        )
        .unwrap();
        fs::set_permissions(
            root.join("clients/FP_BAU.env"),
            fs::Permissions::from_mode(0o644),
        )
        .unwrap();

        let manifest: Manifest = serde_json::from_value(serde_json::json!({
            "id": "jira-pickup",
            "name": "Jira pickup",
            "tools": [],
            "private": ["accounts"],
            "configFiles": [
                { "path": "env", "label": "Shared", "format": "dotenv" },
                { "path": "clients/*.env", "label": "Clients", "format": "dotenv" },
                { "path": "accounts/*.env", "format": "dotenv" },
                { "path": "settings.json", "format": "json" },
                { "path": "claude.json", "format": "json" },
                { "path": "missing.env", "format": "dotenv" }
            ]
        }))
        .unwrap();
        let project = Project {
            id: "jira-pickup".into(),
            name: "Jira pickup".into(),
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
        Fixture {
            _dir: dir,
            project,
            manifest,
            root,
        }
    }

    #[test]
    fn lists_the_manifests_files_and_nothing_private() {
        let f = setup();
        let files = list(&f.project, &f.manifest).files;
        let ids: Vec<_> = files.iter().map(|f| f.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "env",
                "clients/FP_BAU.env",
                "settings.json",
                "claude.json",
                "missing.env"
            ]
        );
        let fp = &files[1];
        assert_eq!(fp.client.as_deref(), Some("FP_BAU"));
        assert_eq!(fp.mode, Some(0o644));
        assert!(fp.open_to_others);
        assert!(!files[4].exists);

        assert!(matches!(
            read_dotenv(&f.project, &f.manifest, "accounts/a.env"),
            Err(ConfigError::NotFound(_))
        ));
        assert!(matches!(
            read_dotenv(&f.project, &f.manifest, "../../etc/passwd"),
            Err(ConfigError::NotFound(_))
        ));
    }

    #[test]
    fn secrets_never_leave_in_a_view() {
        let f = setup();
        for id in ["env", "clients/FP_BAU.env"] {
            let view = read_dotenv(&f.project, &f.manifest, id).unwrap();
            // What crosses IPC is the serialized view.
            let json = serde_json::to_string(&view).unwrap();
            assert!(!json.contains(TOKEN), "{id}: {json}");
            assert!(!json.contains(&TOKEN[..8]), "{id}");
            let token = view
                .vars
                .iter()
                .find(|v| v.key == "JIRA_API_TOKEN")
                .unwrap();
            assert!(token.secret && token.value.is_none());
            assert_eq!(token.hint.as_deref(), Some("••••9f2c"));
        }

        let view = read_dotenv(&f.project, &f.manifest, "clients/FP_BAU.env").unwrap();
        let email = &view.vars[0];
        assert_eq!(email.value.as_deref(), Some("me@example.com"));
        assert_eq!(email.comment.as_deref(), Some("Jira"));
        // Too short to show any of it.
        let short = view.vars.iter().find(|v| v.key == "SHORT_KEY").unwrap();
        assert_eq!(
            (short.value.as_deref(), short.hint.as_deref()),
            (None, None)
        );

        let json = read_json(&f.project, &f.manifest, "claude.json").unwrap();
        assert_eq!(json.text, None);
        assert_eq!(json.secret_keys, ["oauthToken"]);
        assert!(!serde_json::to_string(&json).unwrap().contains(TOKEN));
    }

    #[test]
    fn replaces_a_secret_and_makes_the_file_private() {
        let f = setup();
        let id = "clients/FP_BAU.env";
        let view = read_dotenv(&f.project, &f.manifest, id).unwrap();
        let new_token = "ATATT-brand-new-token-1234";
        let saved = save_dotenv(
            &f.project,
            &f.manifest,
            id,
            &view.version,
            &[
                EnvChange::Set {
                    key: "JIRA_API_TOKEN".into(),
                    value: new_token.into(),
                },
                EnvChange::Remove {
                    key: "SHORT_KEY".into(),
                },
                EnvChange::Set {
                    key: "REPO_DIR".into(),
                    value: "~/repos/fp".into(),
                },
            ],
        )
        .unwrap();

        let text = fs::read_to_string(f.root.join(id)).unwrap();
        assert_eq!(
            text,
            format!(
                "# Jira\nJIRA_EMAIL=me@example.com\nJIRA_API_TOKEN='{new_token}'\nREPO_DIR='~/repos/fp'\n"
            )
        );
        assert!(!saved.file.open_to_others);
        assert_eq!(saved.file.mode, Some(0o600));
        assert!(!serde_json::to_string(&saved).unwrap().contains(new_token));
    }

    #[test]
    fn refuses_to_save_over_a_file_that_changed() {
        let f = setup();
        let view = read_dotenv(&f.project, &f.manifest, "env").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(10));
        fs::write(f.root.join("env"), "EDITED=elsewhere\n").unwrap();

        let err = save_dotenv(
            &f.project,
            &f.manifest,
            "env",
            &view.version,
            &[EnvChange::Remove {
                key: "JIRA_URL".into(),
            }],
        )
        .unwrap_err();
        assert!(matches!(err, ConfigError::Conflict(_)));
        assert_eq!(
            fs::read_to_string(f.root.join("env")).unwrap(),
            "EDITED=elsewhere\n"
        );
    }

    #[test]
    fn creates_a_listed_file_that_was_missing() {
        let f = setup();
        let view = read_dotenv(&f.project, &f.manifest, "missing.env").unwrap();
        assert_eq!(view.version, "missing");
        assert!(view.vars.is_empty());
        save_dotenv(
            &f.project,
            &f.manifest,
            "missing.env",
            &view.version,
            &[EnvChange::Set {
                key: "A".into(),
                value: "1".into(),
            }],
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(f.root.join("missing.env")).unwrap(),
            "A='1'\n"
        );
    }

    #[test]
    fn makes_a_file_private() {
        let f = setup();
        let file = make_private(&f.project, &f.manifest, "clients/FP_BAU.env").unwrap();
        assert_eq!(file.mode, Some(0o600));
    }

    #[test]
    fn adds_a_client_from_the_example() {
        let f = setup();
        let file = new_client(&f.project, &f.manifest, 1, "FP_1P").unwrap();
        assert_eq!(file.id, "clients/FP_1P.env");
        assert_eq!(file.mode, Some(0o600));
        assert_eq!(
            fs::read_to_string(f.root.join("clients/FP_1P.env")).unwrap(),
            "# Copy me\nJIRA_EMAIL=\nJIRA_API_TOKEN=\n"
        );

        assert!(
            new_client(&f.project, &f.manifest, 1, "fp_bau").is_err(),
            "exists"
        );
        assert!(new_client(&f.project, &f.manifest, 1, "../x").is_err());
        assert!(
            new_client(&f.project, &f.manifest, 0, "X").is_err(),
            "not a pattern"
        );
        assert!(
            new_client(&f.project, &f.manifest, 2, "X").is_err(),
            "private"
        );
    }

    #[test]
    fn adds_a_client_from_another_client_without_its_values() {
        let f = setup();
        fs::remove_file(f.root.join("clients/client.env.example")).unwrap();
        new_client(&f.project, &f.manifest, 1, "NEW").unwrap();
        let text = fs::read_to_string(f.root.join("clients/NEW.env")).unwrap();
        assert!(!text.contains(TOKEN));
        assert_eq!(text, "# Jira\nJIRA_EMAIL=\nJIRA_API_TOKEN=\nSHORT_KEY=\n");
    }

    #[test]
    fn edits_json_only_when_valid() {
        let f = setup();
        let view = read_json(&f.project, &f.manifest, "settings.json").unwrap();
        assert_eq!(view.text.as_deref(), Some("{\n  \"model\": \"opus\"\n}\n"));

        let err = save_json(
            &f.project,
            &f.manifest,
            "settings.json",
            &view.version,
            "{ nope",
        )
        .unwrap_err();
        assert!(
            err.to_string().starts_with("That isn't valid JSON"),
            "{err}"
        );

        save_json(
            &f.project,
            &f.manifest,
            "settings.json",
            &view.version,
            "{\"model\": \"sonnet\"}\n",
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(f.root.join("settings.json")).unwrap(),
            "{\"model\": \"sonnet\"}\n"
        );

        let secret = read_json(&f.project, &f.manifest, "claude.json").unwrap();
        assert!(
            save_json(
                &f.project,
                &f.manifest,
                "claude.json",
                &secret.version,
                "{}"
            )
            .is_err()
        );
    }

    /// Reads every config file of the real manifests in `manifests/` the way
    /// the app does, and checks no secret value is in what would cross IPC.
    /// Prints file names and counts only, never values. Run with
    /// `cargo test real_config_files -- --ignored --nocapture`.
    #[test]
    #[ignore = "reads the real tools' config files"]
    fn real_config_files_never_expose_secrets() {
        let dir = crate::paths::tools_manifests()
            .expect("the tools' manifests: set DEVSPACE_TOOLS_MANIFESTS");
        let mut checked = 0;
        for entry in fs::read_dir(dir).unwrap().flatten() {
            let project = crate::manifest::scan::load_project(&entry.path(), 1);
            let Some(manifest) = project.manifest.clone() else {
                continue;
            };
            for file in list(&project, &manifest)
                .files
                .into_iter()
                .filter(|f| f.exists)
            {
                let path = Path::new(&project.dir).join(&file.id);
                let text = fs::read_to_string(&path).unwrap();
                let json = match file.format {
                    ConfigFormat::Dotenv => {
                        serde_json::to_string(&read_dotenv(&project, &manifest, &file.id).unwrap())
                    }
                    ConfigFormat::Json => {
                        serde_json::to_string(&read_json(&project, &manifest, &file.id).unwrap())
                    }
                }
                .unwrap();
                let secrets: Vec<String> = envfile::parse(&text)
                    .vars()
                    .into_iter()
                    .filter(|v| is_secret_key(v.key) && v.value.chars().count() >= 5)
                    .map(|v| v.value.to_string())
                    .collect();
                for secret in &secrets {
                    assert!(
                        !json.contains(secret.as_str()),
                        "{}/{}: a secret value is in the view",
                        project.id,
                        file.id
                    );
                }
                println!(
                    "{}/{}: {} secret values checked, mode {:o}",
                    project.id,
                    file.id,
                    secrets.len(),
                    file.mode.unwrap_or(0)
                );
                checked += 1;
            }
        }
        assert!(checked > 0, "no config files found");
    }
}
