//! DevSpace's own home for clients' settings: `clients/<NAME>.env` per client
//! and `clients/shared.env` for what every client shares, in DevSpace's data
//! folder. A client's value wins over the shared one; an empty value in a
//! client's file counts as not set, so it never hides a shared one.
//!
//! The folder is private to the user (`700`) and every file is written by
//! `envfile` through a temporary file and a rename (`600`), keeping comments,
//! order and lines it doesn't understand. Secret values never leave this
//! module: views carry at most a hint (`••••9f2c`), as the Config tab's do.
//!
//! Runner agents read it first (`agents::run::Client::load`), scripts take
//! the keys their manifest names from it at run time (`envFromClients`), and
//! the folder is on every agent's deny list.

pub mod import;

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use serde::Serialize;
use specta::Type;

use crate::agents::Service;
use crate::config::{self, EnvChange, EnvVar};
use crate::envfile::{self, EnvFileError};
use crate::paths::tilde;
use crate::runs::redact::is_secret_key;

/// The store's folder name in DevSpace's data folder.
pub const DIR_NAME: &str = "clients";
/// The shared settings' file.
pub const SHARED_FILE: &str = "shared.env";
/// Reserved: no client can be called this, since it names the shared file.
const SHARED_NAME: &str = "shared";

#[derive(Debug, thiserror::Error)]
pub enum ClientsError {
    #[error("There's no {0} client in DevSpace's clients.")]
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
    Io(#[from] io::Error),
}

impl From<ClientsError> for crate::error::AppError {
    fn from(err: ClientsError) -> Self {
        use crate::error::AppError;
        match err {
            ClientsError::NotFound(_) => AppError::NotFound(err.to_string()),
            ClientsError::Conflict(_) => AppError::Conflict(err.to_string()),
            ClientsError::Io(e) => AppError::Io(e.to_string()),
            ClientsError::Invalid(_) | ClientsError::EnvFile(_) => {
                AppError::Invalid(err.to_string())
            }
        }
    }
}

pub type ClientsResult<T> = Result<T, ClientsError>;

/// A group of known settings: its id, its label, and each key with what it's for.
pub type Group = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);

/// The settings DevSpace knows, grouped as Settings › Clients shows them.
/// Every other key is kept and shown under Other.
pub const GROUPS: &[Group] = &[
    (
        "jira",
        "Jira",
        &[
            ("JIRA_URL", "The site, e.g. https://acme.atlassian.net"),
            ("JIRA_EMAIL", "The Atlassian account's email"),
            ("JIRA_API_TOKEN", "An API token from id.atlassian.com"),
            ("JIRA_PROJECT", "The project key, e.g. FP"),
        ],
    ),
    (
        "repository",
        "Repository",
        &[
            ("REPO_DIR", "The client's clone, e.g. ~/Workspace/acme/web"),
            (
                "GIT_SSH_KEY",
                "The SSH key file git uses for it, e.g. ~/.ssh/acme",
            ),
        ],
    ),
    (
        "claude",
        "Claude",
        &[(
            "CLAUDE_ACCOUNT",
            "The Claude login its agent runs use (from login.sh)",
        )],
    ),
    (
        "sandbox",
        "Sandbox",
        &[
            (
                "EXTRA_TOOLS",
                "More tools its agents may use, comma-separated",
            ),
            (
                "SANDBOX_DOMAINS",
                "More hosts its agents' commands may reach, comma-separated",
            ),
        ],
    ),
    (
        "connectors",
        "Connectors",
        &[
            (
                "CONFLUENCE_URL",
                "Confluence, when it isn't JIRA_URL with /wiki",
            ),
            ("FIGMA_TOKEN", "A Figma personal access token"),
            ("SLACK_TOKEN", "A Slack app's token with read scopes only"),
            (
                "DATABASE_URL",
                "Staging Postgres, for a user that can only read",
            ),
        ],
    ),
];

/// Keys that look secret by name but hold a path, so they're shown.
const PATH_KEYS: &[&str] = &["GIT_SSH_KEY"];

/// Whether a value is a secret: secret-looking keys (AGENTS.md's patterns),
/// except `GIT_SSH_KEY` while it holds a path (a pasted key stays hidden).
pub fn is_secret(key: &str, value: &str) -> bool {
    if PATH_KEYS.contains(&key) {
        let path = value.is_empty()
            || ((value.starts_with('/') || value.starts_with("~/"))
                && value.len() < 512
                && !value.contains(['\n', '\r']));
        return !path;
    }
    is_secret_key(key)
}

/// Whether a client name is allowed: letters, digits, `_` and `-`, starting
/// with a letter or digit, so it's a plain file name with no path in it.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        && !name.eq_ignore_ascii_case(SHARED_NAME)
}

fn check_name(name: &str) -> ClientsResult<()> {
    if name.eq_ignore_ascii_case(SHARED_NAME) {
        return Err(ClientsError::Invalid(
            "`shared` is the shared settings' name; pick another.".into(),
        ));
    }
    if !valid_name(name) {
        return Err(ClientsError::Invalid(
            "Use letters, digits, _ and -, starting with a letter or digit (64 at most).".into(),
        ));
    }
    Ok(())
}

// ---- views ----

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct KnownKey {
    pub key: String,
    pub description: String,
    pub secret: bool,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct KeyGroup {
    pub id: String,
    pub label: String,
    pub keys: Vec<KnownKey>,
}

pub fn groups() -> Vec<KeyGroup> {
    GROUPS
        .iter()
        .map(|(id, label, keys)| KeyGroup {
            id: id.to_string(),
            label: label.to_string(),
            keys: keys
                .iter()
                .map(|(key, description)| KnownKey {
                    key: key.to_string(),
                    description: description.to_string(),
                    secret: is_secret(key, ""),
                })
                .collect(),
        })
        .collect()
}

/// Whether a connector has what it reads with: booleans and key names only.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ConnectorStatus {
    pub service: Service,
    pub name: String,
    pub ready: bool,
    /// The settings it still needs, e.g. `FIGMA_TOKEN`.
    pub missing: Vec<String>,
}

fn connector_statuses(values: &BTreeMap<String, String>) -> Vec<ConnectorStatus> {
    Service::ALL
        .iter()
        .map(|&service| {
            let missing: Vec<String> = crate::agents::connectors::needs(service)
                .iter()
                .filter(|k| values.get(**k).is_none_or(|v| v.is_empty()))
                .map(|k| k.to_string())
                .collect();
            ConnectorStatus {
                service,
                name: crate::agents::connectors::service_name(service).into(),
                ready: missing.is_empty(),
                missing,
            }
        })
        .collect()
}

/// One client in the list. Only settings that aren't secret are shown.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ClientSummary {
    pub name: String,
    pub jira_project: Option<String>,
    /// `REPO_DIR`, with the home folder as `~`.
    pub repo: Option<String>,
    pub account: Option<String>,
    pub connectors: Vec<ConnectorStatus>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SharedSummary {
    pub exists: bool,
    /// How many settings it gives every client.
    pub set: u32,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ClientList {
    pub clients: Vec<ClientSummary>,
    pub shared: SharedSummary,
    pub display_dir: String,
}

/// A client's file (or the shared settings) for its page.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ClientView {
    /// `None` for the shared settings.
    pub name: Option<String>,
    pub version: String,
    pub exists: bool,
    pub display_path: String,
    /// The file's own settings, secrets as hints only.
    pub vars: Vec<EnvVar>,
    /// Shared settings this client gets because it doesn't set them itself.
    /// Empty for the shared settings.
    pub inherited: Vec<EnvVar>,
    pub groups: Vec<KeyGroup>,
    /// With the shared settings, for a client; the shared settings alone otherwise.
    pub connectors: Vec<ConnectorStatus>,
}

// ---- the store ----

/// DevSpace's clients folder.
#[derive(Debug, Clone)]
pub struct Store {
    pub dir: PathBuf,
}

#[cfg(test)]
thread_local! {
    static TEST_STORE: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// For tests: makes [`Store::user`] this folder on the current thread.
#[cfg(test)]
pub fn use_test_store(dir: &Path) {
    TEST_STORE.with(|s| *s.borrow_mut() = Some(dir.to_path_buf()));
}

impl Store {
    pub fn at(dir: impl Into<PathBuf>) -> Store {
        Store { dir: dir.into() }
    }

    /// The store in DevSpace's data folder (`AppPaths::data_dir`).
    pub fn in_data_dir(data_dir: &Path) -> Store {
        Store::at(data_dir.join(DIR_NAME))
    }

    /// The user's store, for processes that only know the home folder (the
    /// agent runner, the connector process, scanning). Tests never see the
    /// real one: there it's a folder that doesn't exist unless a test sets one.
    pub fn user() -> Store {
        #[cfg(test)]
        {
            TEST_STORE
                .with(|s| s.borrow().clone())
                .map(Store::at)
                .unwrap_or_else(|| {
                    Store::at(std::env::temp_dir().join("devspace-tests-no-client-store"))
                })
        }
        #[cfg(not(test))]
        {
            Store::in_data_dir(
                &crate::paths::home_dir().join("Library/Application Support/DevSpace"),
            )
        }
    }

    fn shared_path(&self) -> PathBuf {
        self.dir.join(SHARED_FILE)
    }

    fn client_path(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{name}.env"))
    }

    /// Creates the folder, private to the user. Refuses a symbolic link.
    fn ensure_dir(&self) -> ClientsResult<()> {
        if fs::symlink_metadata(&self.dir).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(ClientsError::Invalid(format!(
                "{} is a symbolic link.",
                tilde(&self.dir)
            )));
        }
        fs::create_dir_all(&self.dir)?;
        fs::set_permissions(&self.dir, fs::Permissions::from_mode(0o700))?;
        Ok(())
    }

    /// Every client's name, sorted ignoring case. Only regular files with a
    /// valid name count; symbolic links and anything else are skipped.
    pub fn names(&self) -> Vec<String> {
        let mut out: Vec<String> = fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .filter_map(|e| e.file_name().into_string().ok())
            .filter_map(|n| n.strip_suffix(".env").map(str::to_string))
            .filter(|n| valid_name(n))
            .collect();
        out.sort_by_key(|n| n.to_lowercase());
        out
    }

    /// The client's name as the store spells it, matched ignoring case.
    pub fn find(&self, name: &str) -> Option<String> {
        self.names()
            .into_iter()
            .find(|n| n.eq_ignore_ascii_case(name))
    }

    /// Every file in the store, whose secret values run output masks.
    pub fn files(&self) -> Vec<PathBuf> {
        let mut files: Vec<PathBuf> = self.names().iter().map(|n| self.client_path(n)).collect();
        let shared = self.shared_path();
        if is_regular_file(&shared) {
            files.push(shared);
        }
        files
    }

    fn read_file(path: &Path) -> ClientsResult<envfile::EnvFile> {
        match fs::symlink_metadata(path) {
            Ok(m) if m.file_type().is_symlink() => Err(ClientsError::Invalid(format!(
                "{} is a symbolic link.",
                tilde(path)
            ))),
            Ok(_) => Ok(envfile::parse(&fs::read_to_string(path)?)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(envfile::parse("")),
            Err(e) => Err(e.into()),
        }
    }

    /// The shared settings, by key (the last value of each).
    pub fn shared_values(&self) -> ClientsResult<BTreeMap<String, String>> {
        Ok(values_of(&Self::read_file(&self.shared_path())?))
    }

    /// What a client gets: the shared settings, then its own non-empty ones.
    /// `None` when the client isn't in the store. Carries the store's spelling.
    pub fn values(&self, name: &str) -> ClientsResult<Option<(String, BTreeMap<String, String>)>> {
        let Some(found) = self.find(name) else {
            return Ok(None);
        };
        let mut values = self.shared_values()?;
        overlay(
            &mut values,
            values_of(&Self::read_file(&self.client_path(&found))?),
        );
        Ok(Some((found, values)))
    }

    pub fn list(&self) -> ClientsResult<ClientList> {
        let shared = self.shared_values()?;
        let mut clients = Vec::new();
        for name in self.names() {
            let Some((name, values)) = self.values(&name)? else {
                continue;
            };
            let plain = |k: &str| {
                values
                    .get(k)
                    .filter(|v| !v.is_empty() && !is_secret(k, v))
                    .cloned()
            };
            clients.push(ClientSummary {
                jira_project: plain("JIRA_PROJECT"),
                repo: plain("REPO_DIR").map(|d| match d.strip_prefix("~/") {
                    Some(_) => d,
                    None => tilde(Path::new(&d)),
                }),
                account: plain("CLAUDE_ACCOUNT"),
                connectors: connector_statuses(&values),
                name,
            });
        }
        Ok(ClientList {
            clients,
            shared: SharedSummary {
                exists: is_regular_file(&self.shared_path()),
                set: shared.values().filter(|v| !v.is_empty()).count() as u32,
            },
            display_dir: tilde(&self.dir),
        })
    }

    /// A client's page (`Some(name)`) or the shared settings' (`None`).
    pub fn read(&self, name: Option<&str>) -> ClientsResult<ClientView> {
        let (name, path) = self.target(name)?;
        let file = Self::read_file(&path)?;
        let own = values_of(&file);
        let shared = self.shared_values()?;
        let (inherited, connectors) = match &name {
            Some(_) => {
                let inherited = shared
                    .iter()
                    .filter(|(k, v)| !v.is_empty() && own.get(*k).is_none_or(|o| o.is_empty()))
                    .map(|(k, v)| config::env_var(k, v, is_secret(k, v), None))
                    .collect();
                let mut all = shared.clone();
                overlay(&mut all, own);
                (inherited, connector_statuses(&all))
            }
            None => (Vec::new(), connector_statuses(&own)),
        };
        Ok(ClientView {
            version: config::version(&path),
            exists: is_regular_file(&path),
            display_path: tilde(&path),
            vars: config::view_vars_with(&file, is_secret),
            inherited,
            groups: groups(),
            connectors,
            name,
        })
    }

    /// The store's spelling and file for a client, or the shared settings.
    fn target(&self, name: Option<&str>) -> ClientsResult<(Option<String>, PathBuf)> {
        match name {
            None => Ok((None, self.shared_path())),
            Some(n) => {
                let found = self
                    .find(n)
                    .ok_or_else(|| ClientsError::NotFound(n.to_string()))?;
                let path = self.client_path(&found);
                Ok((Some(found), path))
            }
        }
    }

    /// Applies set/remove changes to a client's file (or the shared settings)
    /// as it is on disk, if it hasn't changed since `version_seen`.
    pub fn save(
        &self,
        name: Option<&str>,
        version_seen: &str,
        changes: &[EnvChange],
    ) -> ClientsResult<ClientView> {
        let (found, path) = self.target(name)?;
        if config::version(&path) != version_seen {
            return Err(ClientsError::Conflict(
                found
                    .clone()
                    .unwrap_or_else(|| "The shared settings".into()),
            ));
        }
        let mut file = Self::read_file(&path)?;
        for change in changes {
            match change {
                EnvChange::Set { key, value } => file.set(key, value)?,
                EnvChange::Remove { key } => file.remove(key),
            }
        }
        self.ensure_dir()?;
        envfile::write_atomic(&path, &file.render(), 0o600)?;
        self.read(found.as_deref())
    }

    /// A new client from the template: every known key, empty, under its
    /// group's heading. Names are unique ignoring case.
    pub fn create(&self, name: &str) -> ClientsResult<ClientView> {
        self.create_with(name, &template())?;
        self.read(Some(name))
    }

    /// Writes a new client's file, refusing a name that's taken.
    fn create_with(&self, name: &str, text: &str) -> ClientsResult<()> {
        check_name(name)?;
        if let Some(existing) = self.find(name) {
            return Err(ClientsError::Invalid(format!(
                "There's already a {existing} client."
            )));
        }
        self.ensure_dir()?;
        let path = self.client_path(name);
        if fs::symlink_metadata(&path).is_ok() {
            return Err(ClientsError::Invalid(format!(
                "{} is in the way.",
                tilde(&path)
            )));
        }
        envfile::write_atomic(&path, text, 0o600)?;
        Ok(())
    }

    /// Renames a client. Changing only the case of its name is allowed.
    pub fn rename(&self, from: &str, to: &str) -> ClientsResult<ClientView> {
        check_name(to)?;
        let found = self
            .find(from)
            .ok_or_else(|| ClientsError::NotFound(from.to_string()))?;
        if found == to {
            return self.read(Some(to));
        }
        if let Some(other) = self.find(to)
            && other != found
        {
            return Err(ClientsError::Invalid(format!(
                "There's already a {other} client."
            )));
        }
        let old = self.client_path(&found);
        if fs::symlink_metadata(&old)?.file_type().is_symlink() {
            return Err(ClientsError::Invalid(format!(
                "{} is a symbolic link.",
                tilde(&old)
            )));
        }
        // Through a temporary name, so a change of case works on a
        // case-insensitive disk.
        let tmp = self
            .dir
            .join(format!(".{found}.rename-{}.tmp", std::process::id()));
        fs::rename(&old, &tmp)?;
        if let Err(e) = fs::rename(&tmp, self.client_path(to)) {
            let _ = fs::rename(&tmp, &old);
            return Err(e.into());
        }
        self.read(Some(to))
    }

    /// Deletes a client by handing its file to `trash` (the Trash, in the
    /// app), and returns where it went.
    pub fn delete(
        &self,
        name: &str,
        trash: impl FnOnce(&Path) -> Result<PathBuf, String>,
    ) -> ClientsResult<PathBuf> {
        let found = self
            .find(name)
            .ok_or_else(|| ClientsError::NotFound(name.to_string()))?;
        trash(&self.client_path(&found)).map_err(ClientsError::Invalid)
    }
}

fn is_regular_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_file())
}

/// Every key's value (the last one, as the shell sees it).
pub(crate) fn values_of(file: &envfile::EnvFile) -> BTreeMap<String, String> {
    file.vars()
        .into_iter()
        .map(|v| (v.key.to_string(), v.value.to_string()))
        .collect()
}

/// `over`'s non-empty values on top of `base`.
fn overlay(base: &mut BTreeMap<String, String>, over: BTreeMap<String, String>) {
    for (k, v) in over {
        if !v.is_empty() || !base.contains_key(&k) {
            base.insert(k, v);
        }
    }
}

/// A new client's file: each group's keys, empty, under a comment.
pub fn template() -> String {
    let mut out = String::new();
    for (i, (_, label, keys)) in GROUPS.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(&format!("# {label}\n"));
        for (key, _) in keys.iter() {
            out.push_str(&format!("{key}=\n"));
        }
    }
    out
}

/// The variables a run of a script gets from the store: each of `keys` that
/// has a value, from the shared settings and then the run's client, when it
/// has one in the store. Never stored anywhere; the runner sets them.
pub fn env_for_run(
    store: &Store,
    keys: &[String],
    client: Option<&str>,
) -> ClientsResult<BTreeMap<String, String>> {
    if keys.is_empty() {
        return Ok(BTreeMap::new());
    }
    let values = match client.and_then(|c| self_values(store, c).transpose()) {
        Some(v) => v?,
        None => store.shared_values()?,
    };
    Ok(keys
        .iter()
        .filter_map(|k| {
            values
                .get(k)
                .filter(|v| !v.is_empty())
                .map(|v| (k.clone(), v.clone()))
        })
        .collect())
}

fn self_values(store: &Store, client: &str) -> ClientsResult<Option<BTreeMap<String, String>>> {
    Ok(store.values(client)?.map(|(_, v)| v))
}

/// Which of `keys` a run would get from the store, by name only, for the Run
/// form's preview.
pub fn keys_for_run(store: &Store, keys: &[String], client: Option<&str>) -> Vec<String> {
    let env = env_for_run(store, keys, client).unwrap_or_default();
    keys.iter()
        .filter(|k| env.contains_key(*k))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests;
