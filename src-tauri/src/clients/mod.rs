//! DevSpace's own home for clients' settings, in DevSpace's data folder:
//!
//! ```text
//! clients/
//!   logins.env              the user's own logins, shared by every client
//!   <Client>/client.env     what a client's repos share (its Jira site, …)
//!   <Client>/<REPO>.env     one repo's own settings
//!   claude-accounts/*.env   Claude accounts
//!   <NAME>.env, shared.env  Phase 16's flat layout, until the user groups it
//! ```
//!
//! A repo's values are `logins.env`, then its client's `client.env`, then its
//! own file; a later non-empty value wins, and an empty one never hides an
//! earlier one. Until the user groups them (`grouping`), Phase 16's flat
//! files keep working: a flat `<NAME>.env` is a repo with no client, and
//! `shared.env` plays the part of `logins.env` (under it, when both exist).
//!
//! A repo's name is what runs, schedules and the manifests' `client` params
//! store, so it's unique across the store ignoring case, and "client" in
//! those places means a repo here.
//!
//! The folders are private to the user (`700`) and every file is written by
//! `envfile` through a temporary file and a rename (`600`), keeping comments,
//! order and lines it doesn't understand. Symbolic links are never read or
//! listed. Secret values never leave this module: views carry at most a hint
//! (`••••9f2c`), as the Config tab's do.
//!
//! Runner agents read it first (`agents::run::Client::load`), scripts take
//! the keys their manifest names from it at run time (`envFromClients`), every
//! runner masks every secret in it, and the folder is on every agent's deny
//! list.

pub mod accounts;
pub mod connections;
pub mod grouping;
pub mod import;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::agents::Service;
use crate::config::{self, EnvChange, EnvVar};
use crate::envfile::{self, EnvFileError};
use crate::paths::tilde;
use crate::runs::redact::is_secret_key;

/// The store's folder name in DevSpace's data folder.
pub const DIR_NAME: &str = "clients";
/// The user's own logins, shared by every client.
pub const LOGINS_FILE: &str = "logins.env";
/// A client's own settings, in its folder.
pub const CLIENT_FILE: &str = "client.env";
/// Phase 16's shared settings, until the user groups the store.
pub const SHARED_FILE: &str = "shared.env";
/// Claude accounts' folder.
pub const ACCOUNTS_DIR: &str = "claude-accounts";
/// Names no client, repo or account can have, ignoring case: they name the
/// store's own files and folders.
pub const RESERVED: &[&str] = &["shared", "logins", "claude-accounts", "client"];
/// When the Sigrid token in `logins.env` was saved (YYYY-MM-DD): it lasts
/// a year. Not secret-looking, so it's shown.
pub const SIGRID_ADDED: &str = "SIGRID_ADDED";
/// The keys that are the user's own logins to services.
pub const LOGIN_KEYS: &[&str] = &[
    "JIRA_EMAIL",
    "JIRA_API_TOKEN",
    "FIGMA_TOKEN",
    "SLACK_TOKEN",
    "SIGRID_TOKEN",
];

#[derive(Debug, thiserror::Error)]
pub enum ClientsError {
    #[error("There's no {0} in DevSpace's clients.")]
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

/// Every setting DevSpace knows, grouped as Phase 16's flat files show them
/// (a flat repo's page). Every other key is kept and shown under Other.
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
        &[("CLAUDE_ACCOUNT", "The Claude account its agent runs use")],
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

/// The known keys of `logins.env`.
pub const LOGIN_GROUPS: &[Group] = &[
    (
        "jira",
        "Jira and Confluence",
        &[
            ("JIRA_EMAIL", "Your Atlassian account's email"),
            ("JIRA_API_TOKEN", "An API token from id.atlassian.com"),
        ],
    ),
    (
        "figma",
        "Figma",
        &[("FIGMA_TOKEN", "A Figma personal access token")],
    ),
    (
        "slack",
        "Slack",
        &[("SLACK_TOKEN", "A Slack app's token with read scopes only")],
    ),
    (
        "sigrid",
        "Sigrid",
        &[(
            "SIGRID_TOKEN",
            "Your Sigrid token, from Sigrid's user settings (it lasts a year)",
        )],
    ),
];

/// The known keys of a client's `client.env`.
pub const CLIENT_GROUPS: &[Group] = &[
    (
        "jira",
        "Jira",
        &[("JIRA_URL", "The site, e.g. https://acme.atlassian.net")],
    ),
    (
        "confluence",
        "Confluence",
        &[(
            "CONFLUENCE_URL",
            "Confluence, when it isn't JIRA_URL with /wiki",
        )],
    ),
    (
        "claude",
        "Claude",
        &[(
            "CLAUDE_ACCOUNT",
            "The Claude account its repos' agent runs use",
        )],
    ),
    (
        "sigrid",
        "Sigrid",
        &[(
            "SIGRID_CUSTOMER",
            "Sigrid's name for the client, e.g. chillinsurance",
        )],
    ),
];

/// The known keys of a repo's file.
pub const REPO_GROUPS: &[Group] = &[
    (
        "jira",
        "Jira",
        &[("JIRA_PROJECT", "The project key, e.g. FP")],
    ),
    (
        "repository",
        "Repository",
        &[
            ("REPO_DIR", "The clone, e.g. ~/Workspace/acme/web"),
            (
                "GIT_SSH_KEY",
                "The SSH key file git uses for it, e.g. ~/.ssh/acme",
            ),
        ],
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
        "database",
        "Database",
        &[(
            "DATABASE_URL",
            "Staging Postgres, for a user that can only read",
        )],
    ),
    (
        "sigrid",
        "Sigrid",
        &[
            ("SIGRID_SYSTEM", "Sigrid's system for this repo, e.g. cms"),
            (
                "SIGRID_SUBSYSTEM",
                "Its subsystem, when the repo is one part of a system, e.g. backend",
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

fn reserved(name: &str) -> bool {
    RESERVED.iter().any(|r| r.eq_ignore_ascii_case(name))
}

/// Whether a client, repo or account name is allowed: letters, digits, `_`
/// and `-`, starting with a letter or digit, so it's a plain file name with
/// no path in it, and none of the store's own names.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        && !reserved(name)
}

/// Refuses a name [`valid_name`] doesn't allow, saying why.
pub fn check_name(name: &str) -> ClientsResult<()> {
    if reserved(name) {
        return Err(ClientsError::Invalid(format!(
            "`{name}` is one of the store's own names; pick another."
        )));
    }
    if !valid_name(name) {
        return Err(ClientsError::Invalid(
            "Use letters, digits, _ and -, starting with a letter or digit (64 at most).".into(),
        ));
    }
    Ok(())
}

/// The client a repo's name suggests: the name up to its first `_` or `-`
/// (`Chill_Backend` → `Chill`), else the name itself.
pub fn suggest_client(repo: &str) -> String {
    let head = repo.split(['_', '-']).next().unwrap_or(repo);
    if valid_name(head) {
        head.to_string()
    } else {
        repo.to_string()
    }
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
    /// The connector these settings belong to: a repo's page shows them in
    /// its Connectors section, not in its settings.
    pub service: Option<Service>,
}

/// Which of the store's files a view is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ViewKind {
    Logins,
    Client,
    Repo,
    /// A repo in Phase 16's flat layout, not yet grouped into a client.
    Legacy,
}

impl ViewKind {
    fn groups(self) -> &'static [Group] {
        match self {
            ViewKind::Logins => LOGIN_GROUPS,
            ViewKind::Client => CLIENT_GROUPS,
            ViewKind::Repo => REPO_GROUPS,
            ViewKind::Legacy => GROUPS,
        }
    }
}

/// The known keys of one kind of file, for its page.
pub fn groups_for(kind: ViewKind) -> Vec<KeyGroup> {
    kind.groups()
        .iter()
        .map(|(id, label, keys)| KeyGroup {
            service: connections::service_of_group(id),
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

/// Where a repo's value comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ValueSource {
    /// The repo's own file.
    Repo,
    /// Its client's `client.env`.
    Client,
    /// `logins.env`.
    Logins,
    /// Phase 16's `shared.env`, until the store is grouped.
    Shared,
}

/// A value a file gets from elsewhere (or, for a login, where it's set).
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SourcedVar {
    #[serde(flatten)]
    pub var: EnvVar,
    /// `None` when it isn't set anywhere.
    pub from: Option<ValueSource>,
    /// The client's name when it comes from a client.
    pub from_name: Option<String>,
}

/// Whether a connector has what it reads with: booleans and key names only.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ConnectorStatus {
    pub service: Service,
    pub name: String,
    /// The user added it to this repo (Settings › Clients › the repo): runs
    /// on the repo read only the services it's connected to. Always false
    /// on the logins' and a client's own page.
    pub connected: bool,
    pub ready: bool,
    /// The settings it still needs, e.g. `FIGMA_TOKEN`.
    pub missing: Vec<String>,
    /// Its settings on the repo itself, e.g. `SIGRID_SYSTEM`.
    pub repo_keys: Vec<KnownKey>,
    /// Its settings on the client, shared by the client's repos.
    pub client_keys: Vec<KnownKey>,
    /// Where it reads for this repo, e.g. `chillinsurance · cms / backend`;
    /// on a repo's own page only. Never a secret.
    pub detail: Option<String>,
}

fn connector_statuses(
    values: &BTreeMap<String, String>,
    connected: Option<&BTreeSet<Service>>,
    with_detail: bool,
) -> Vec<ConnectorStatus> {
    let client = with_detail.then(|| {
        crate::agents::run::Client::from_vars(values.clone(), PathBuf::new(), String::new())
    });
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
                connected: connected.is_some_and(|c| c.contains(&service)),
                ready: missing.is_empty(),
                missing,
                repo_keys: connections::repo_keys(service)
                    .iter()
                    .map(|k| connections::known(k))
                    .collect(),
                client_keys: connections::client_keys(service)
                    .iter()
                    .map(|k| connections::known(k))
                    .collect(),
                detail: client
                    .as_ref()
                    .and_then(|c| crate::agents::connectors::detail(service, c)),
            }
        })
        .collect()
}

/// Whether the user's login to a service is set, by key name only.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ServiceLogin {
    pub service: Service,
    pub name: String,
    pub set: bool,
    /// Its login keys that have no value, e.g. `JIRA_API_TOKEN`.
    pub missing: Vec<String>,
}

fn login_statuses(base: &BTreeMap<String, String>) -> Vec<ServiceLogin> {
    Service::ALL
        .iter()
        .filter(|s| !crate::agents::connectors::login_keys(**s).is_empty())
        .map(|&service| {
            let missing: Vec<String> = crate::agents::connectors::login_keys(service)
                .iter()
                .filter(|k| base.get(**k).is_none_or(|v| v.is_empty()))
                .map(|k| k.to_string())
                .collect();
            ServiceLogin {
                service,
                name: crate::agents::connectors::service_name(service).into(),
                set: missing.is_empty(),
                missing,
            }
        })
        .collect()
}

/// One repo in a list. Only settings that aren't secret are shown.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RepoSummary {
    pub name: String,
    /// The client it belongs to; `None` for a repo in Phase 16's flat layout.
    pub client: Option<String>,
    pub jira_project: Option<String>,
    /// `REPO_DIR`, with the home folder as `~`.
    pub repo: Option<String>,
    pub account: Option<String>,
    pub connectors: Vec<ConnectorStatus>,
}

/// One client in the list, with its repos.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ClientSummary {
    pub name: String,
    /// How many settings its `client.env` gives its repos.
    pub set: u32,
    pub account: Option<String>,
    pub repos: Vec<RepoSummary>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ClientList {
    pub clients: Vec<ClientSummary>,
    /// Repos in Phase 16's flat layout, with no client yet.
    pub legacy: Vec<RepoSummary>,
    /// Phase 16's flat files are still there: the user should group them.
    pub grouping_needed: bool,
    /// Each service's login (Jira, Confluence, Figma, Slack): set or missing.
    pub logins: Vec<ServiceLogin>,
    pub display_dir: String,
}

/// One of the store's files for its page: the logins, a client or a repo.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ClientView {
    pub kind: ViewKind,
    /// The client's or repo's name; `None` for the logins.
    pub name: Option<String>,
    /// A repo's client.
    pub client: Option<String>,
    pub version: String,
    pub exists: bool,
    pub display_path: String,
    /// The file's own settings, secrets as hints only.
    pub vars: Vec<EnvVar>,
    /// Values it gets from elsewhere because it doesn't set them itself, and
    /// where from.
    pub inherited: Vec<SourcedVar>,
    pub groups: Vec<KeyGroup>,
    /// With everything it gets from elsewhere.
    pub connectors: Vec<ConnectorStatus>,
    /// A client's repos; empty for anything else.
    pub repos: Vec<RepoSummary>,
}

/// A client param's option: a repo, with the client it belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ClientOption {
    pub name: String,
    /// The client, e.g. `Chill` for `Chill_Backend`; `None` when it has none
    /// (Phase 16's flat files, or a tool's own client files).
    pub group: Option<String>,
}

// ---- the store ----

/// DevSpace's clients folder.
#[derive(Debug, Clone)]
pub struct Store {
    pub dir: PathBuf,
}

/// A repo found in the store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoEntry {
    pub name: String,
    /// `None` for a flat (Phase 16) file.
    pub client: Option<String>,
    pub path: PathBuf,
}

/// A repo's values, each with where it comes from.
#[derive(Debug, Clone)]
pub struct Resolved {
    pub name: String,
    pub client: Option<String>,
    pub values: BTreeMap<String, (String, ValueSource)>,
}

impl Resolved {
    /// The values alone.
    pub fn plain(&self) -> BTreeMap<String, String> {
        self.values
            .iter()
            .map(|(k, (v, _))| (k.clone(), v.clone()))
            .collect()
    }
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

fn is_regular_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_file())
}

fn is_real_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_dir())
}

/// The names of `<name>.env` regular files in `dir` with an allowed name.
fn env_names(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = fs::read_dir(dir)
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

/// Creates a folder private to the user. Refuses a symbolic link.
fn ensure_private_dir(dir: &Path) -> ClientsResult<()> {
    if fs::symlink_metadata(dir).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(ClientsError::Invalid(format!(
            "{} is a symbolic link.",
            tilde(dir)
        )));
    }
    fs::create_dir_all(dir)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    Ok(())
}

/// Renames through a temporary name, so a change of case works on a
/// case-insensitive disk.
fn rename_via_tmp(from: &Path, to: &Path) -> ClientsResult<()> {
    if fs::symlink_metadata(from)?.file_type().is_symlink() {
        return Err(ClientsError::Invalid(format!(
            "{} is a symbolic link.",
            tilde(from)
        )));
    }
    let dir = from.parent().unwrap_or(Path::new("/"));
    let name = from
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = dir.join(format!(".{name}.rename-{}.tmp", std::process::id()));
    fs::rename(from, &tmp)?;
    if let Err(e) = fs::rename(&tmp, to) {
        let _ = fs::rename(&tmp, from);
        return Err(e.into());
    }
    Ok(())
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

    pub(crate) fn shared_path(&self) -> PathBuf {
        self.dir.join(SHARED_FILE)
    }

    pub(crate) fn logins_path(&self) -> PathBuf {
        self.dir.join(LOGINS_FILE)
    }

    pub(crate) fn client_dir(&self, client: &str) -> PathBuf {
        self.dir.join(client)
    }

    pub(crate) fn client_file(&self, client: &str) -> PathBuf {
        self.client_dir(client).join(CLIENT_FILE)
    }

    pub(crate) fn repo_path(&self, client: Option<&str>, repo: &str) -> PathBuf {
        match client {
            Some(c) => self.client_dir(c).join(format!("{repo}.env")),
            None => self.dir.join(format!("{repo}.env")),
        }
    }

    pub(crate) fn ensure_dir(&self) -> ClientsResult<()> {
        ensure_private_dir(&self.dir)
    }

    /// Every client's name (a real folder with an allowed name), sorted
    /// ignoring case.
    pub fn client_names(&self) -> Vec<String> {
        let mut out: Vec<String> = fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| valid_name(n))
            .collect();
        out.sort_by_key(|n| n.to_lowercase());
        out
    }

    /// The client's name as the store spells it, matched ignoring case.
    pub fn find_client(&self, name: &str) -> Option<String> {
        self.client_names()
            .into_iter()
            .find(|n| n.eq_ignore_ascii_case(name))
    }

    /// Every repo: each client's, then the flat ones. A name is listed once
    /// ignoring case, a client's repo before a flat file of the same name.
    pub fn repos(&self) -> Vec<RepoEntry> {
        let mut out: Vec<RepoEntry> = Vec::new();
        let mut push = |entry: RepoEntry| {
            if !out.iter().any(|e| e.name.eq_ignore_ascii_case(&entry.name)) {
                out.push(entry);
            }
        };
        for client in self.client_names() {
            for name in env_names(&self.client_dir(&client)) {
                push(RepoEntry {
                    path: self.repo_path(Some(&client), &name),
                    client: Some(client.clone()),
                    name,
                });
            }
        }
        for name in env_names(&self.dir) {
            push(RepoEntry {
                path: self.repo_path(None, &name),
                client: None,
                name,
            });
        }
        out
    }

    /// Repos in Phase 16's flat layout.
    pub fn legacy_repos(&self) -> Vec<RepoEntry> {
        self.repos()
            .into_iter()
            .filter(|r| r.client.is_none())
            .collect()
    }

    /// Whether Phase 16's flat files are still there to group.
    pub fn grouping_needed(&self) -> bool {
        is_regular_file(&self.shared_path()) || !self.legacy_repos().is_empty()
    }

    /// Every repo's name, sorted ignoring case.
    #[cfg(test)]
    pub fn names(&self) -> Vec<String> {
        let mut out: Vec<String> = self.repos().into_iter().map(|r| r.name).collect();
        out.sort_by_key(|n| n.to_lowercase());
        out
    }

    /// The repo found by name, ignoring case.
    pub fn find_repo(&self, name: &str) -> Option<RepoEntry> {
        self.repos()
            .into_iter()
            .find(|r| r.name.eq_ignore_ascii_case(name))
    }

    /// The repo's name as the store spells it, matched ignoring case.
    pub fn find(&self, name: &str) -> Option<String> {
        self.find_repo(name).map(|r| r.name)
    }

    /// Every repo as a client param's option, with its client as its group.
    pub fn options(&self) -> Vec<ClientOption> {
        let mut out: Vec<ClientOption> = self
            .repos()
            .into_iter()
            .map(|r| ClientOption {
                name: r.name,
                group: r.client,
            })
            .collect();
        out.sort_by_key(|o| o.name.to_lowercase());
        out
    }

    /// Every env file in the store (logins, shared, clients, repos, Claude
    /// accounts), whose secret values every run's output masks.
    pub fn files(&self) -> Vec<PathBuf> {
        let mut files = Vec::new();
        for path in [self.logins_path(), self.shared_path()] {
            if is_regular_file(&path) {
                files.push(path);
            }
        }
        for client in self.client_names() {
            let path = self.client_file(&client);
            if is_regular_file(&path) {
                files.push(path);
            }
        }
        files.extend(self.repos().into_iter().map(|r| r.path));
        let accounts = self.dir.join(ACCOUNTS_DIR);
        if is_real_dir(&accounts) {
            files.extend(
                env_names(&accounts)
                    .into_iter()
                    .map(|n| accounts.join(format!("{n}.env"))),
            );
        }
        files
    }

    pub(crate) fn read_file(path: &Path) -> ClientsResult<envfile::EnvFile> {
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

    fn read_values(path: &Path) -> ClientsResult<BTreeMap<String, String>> {
        Ok(values_of(&Self::read_file(path)?))
    }

    /// What every repo starts from, with where each value comes from:
    /// Phase 16's `shared.env`, then `logins.env`.
    fn base_sourced(&self) -> ClientsResult<BTreeMap<String, (String, ValueSource)>> {
        let mut out = BTreeMap::new();
        overlay_sourced(
            &mut out,
            Self::read_values(&self.shared_path())?,
            ValueSource::Shared,
        );
        overlay_sourced(
            &mut out,
            Self::read_values(&self.logins_path())?,
            ValueSource::Logins,
        );
        Ok(out)
    }

    /// The logins every repo gets (with Phase 16's shared settings under
    /// them, until the store is grouped), by key.
    pub fn logins_values(&self) -> ClientsResult<BTreeMap<String, String>> {
        Ok(plain(&self.base_sourced()?))
    }

    /// A repo's values with where each comes from: the logins, then its
    /// client's, then its own. `None` when the repo isn't in the store.
    pub fn resolve(&self, name: &str) -> ClientsResult<Option<Resolved>> {
        let Some(entry) = self.find_repo(name) else {
            return Ok(None);
        };
        let mut values = self.base_sourced()?;
        if let Some(client) = &entry.client {
            overlay_sourced(
                &mut values,
                Self::read_values(&self.client_file(client))?,
                ValueSource::Client,
            );
        }
        overlay_sourced(
            &mut values,
            Self::read_values(&entry.path)?,
            ValueSource::Repo,
        );
        Ok(Some(Resolved {
            name: entry.name,
            client: entry.client,
            values,
        }))
    }

    /// What a repo gets: the logins, then its client's settings, then its own
    /// non-empty ones. `None` when the repo isn't in the store. Carries the
    /// store's spelling.
    pub fn values(&self, name: &str) -> ClientsResult<Option<(String, BTreeMap<String, String>)>> {
        Ok(self.resolve(name)?.map(|r| {
            let values = r.plain();
            (r.name, values)
        }))
    }

    fn summary(&self, entry: &RepoEntry) -> ClientsResult<RepoSummary> {
        let values = self
            .values(&entry.name)?
            .map(|(_, v)| v)
            .unwrap_or_default();
        let plain = |k: &str| {
            values
                .get(k)
                .filter(|v| !v.is_empty() && !is_secret(k, v))
                .cloned()
        };
        Ok(RepoSummary {
            name: entry.name.clone(),
            client: entry.client.clone(),
            jira_project: plain("JIRA_PROJECT"),
            repo: plain("REPO_DIR").map(|d| match d.strip_prefix("~/") {
                Some(_) => d,
                None => tilde(Path::new(&d)),
            }),
            account: plain("CLAUDE_ACCOUNT"),
            connectors: connector_statuses(&values, self.connected(&entry.name)?.as_ref(), false),
        })
    }

    fn client_repos(&self, client: &str) -> ClientsResult<Vec<RepoSummary>> {
        self.repos()
            .iter()
            .filter(|r| r.client.as_deref() == Some(client))
            .map(|r| self.summary(r))
            .collect()
    }

    pub fn list(&self) -> ClientsResult<ClientList> {
        let mut clients = Vec::new();
        for name in self.client_names() {
            let own = Self::read_values(&self.client_file(&name))?;
            clients.push(ClientSummary {
                set: own.values().filter(|v| !v.is_empty()).count() as u32,
                account: own.get("CLAUDE_ACCOUNT").filter(|v| !v.is_empty()).cloned(),
                repos: self.client_repos(&name)?,
                name,
            });
        }
        let legacy = self
            .legacy_repos()
            .iter()
            .map(|r| self.summary(r))
            .collect::<ClientsResult<Vec<_>>>()?;
        Ok(ClientList {
            clients,
            legacy,
            grouping_needed: self.grouping_needed(),
            logins: login_statuses(&self.logins_values()?),
            display_dir: tilde(&self.dir),
        })
    }

    fn view(
        &self,
        kind: ViewKind,
        name: Option<String>,
        client: Option<String>,
        path: &Path,
        // What it gets from elsewhere, with sources.
        under: BTreeMap<String, (String, ValueSource)>,
        repos: Vec<RepoSummary>,
    ) -> ClientsResult<ClientView> {
        let file = Self::read_file(path)?;
        let own = values_of(&file);
        let repo = matches!(kind, ViewKind::Repo | ViewKind::Legacy);
        let connected = match &name {
            Some(n) if repo => self.connected(n)?,
            _ => None,
        };
        let inherited = under
            .iter()
            .filter(|(k, _)| *k != connections::KEY)
            .filter(|(k, (v, _))| !v.is_empty() && own.get(*k).is_none_or(|o| o.is_empty()))
            .map(|(k, (v, from))| SourcedVar {
                var: config::env_var(k, v, is_secret(k, v), None),
                from: Some(*from),
                from_name: (*from == ValueSource::Client)
                    .then(|| client.clone())
                    .flatten(),
            })
            .collect();
        let mut all = plain(&under);
        overlay(&mut all, own);
        Ok(ClientView {
            kind,
            version: config::version(path),
            exists: is_regular_file(path),
            display_path: tilde(path),
            // Its connections are shown as the Connectors section.
            vars: config::view_vars_with(&file, is_secret)
                .into_iter()
                .filter(|v| v.key != connections::KEY)
                .collect(),
            inherited,
            groups: groups_for(kind),
            connectors: connector_statuses(&all, connected.as_ref(), repo),
            repos,
            name,
            client,
        })
    }

    /// `logins.env`'s page, with Phase 16's shared settings under it.
    pub fn read_logins(&self) -> ClientsResult<ClientView> {
        let shared = Self::read_values(&self.shared_path())?;
        let mut under = BTreeMap::new();
        overlay_sourced(&mut under, shared, ValueSource::Shared);
        self.view(
            ViewKind::Logins,
            None,
            None,
            &self.logins_path(),
            under,
            Vec::new(),
        )
    }

    /// A client's page: its `client.env`, what it gets from the logins, and
    /// its repos.
    pub fn read_client(&self, name: &str) -> ClientsResult<ClientView> {
        let found = self
            .find_client(name)
            .ok_or_else(|| ClientsError::NotFound(format!("{name} client")))?;
        self.view(
            ViewKind::Client,
            Some(found.clone()),
            None,
            &self.client_file(&found),
            self.base_sourced()?,
            self.client_repos(&found)?,
        )
    }

    /// A repo's page: its own file and what it gets from its client and the
    /// logins.
    pub fn read_repo(&self, name: &str) -> ClientsResult<ClientView> {
        let entry = self
            .find_repo(name)
            .ok_or_else(|| ClientsError::NotFound(format!("{name} repo")))?;
        let mut under = self.base_sourced()?;
        if let Some(client) = &entry.client {
            overlay_sourced(
                &mut under,
                Self::read_values(&self.client_file(client))?,
                ValueSource::Client,
            );
        }
        let kind = match entry.client {
            Some(_) => ViewKind::Repo,
            None => ViewKind::Legacy,
        };
        self.view(
            kind,
            Some(entry.name.clone()),
            entry.client.clone(),
            &entry.path,
            under,
            Vec::new(),
        )
    }

    /// Applies set/remove changes to a file as it is on disk, if it hasn't
    /// changed since `version_seen`.
    fn save_file(
        &self,
        path: &Path,
        label: &str,
        version_seen: &str,
        changes: &[EnvChange],
    ) -> ClientsResult<()> {
        if config::version(path) != version_seen {
            return Err(ClientsError::Conflict(label.to_string()));
        }
        let mut file = Self::read_file(path)?;
        for change in changes {
            match change {
                EnvChange::Set { key, value } => file.set(key, value)?,
                EnvChange::Remove { key } => file.remove(key),
            }
        }
        self.ensure_dir()?;
        if let Some(parent) = path.parent()
            && parent != self.dir
        {
            ensure_private_dir(parent)?;
        }
        envfile::write_atomic(path, &file.render(), 0o600)?;
        Ok(())
    }

    pub fn save_logins(
        &self,
        version_seen: &str,
        changes: &[EnvChange],
    ) -> ClientsResult<ClientView> {
        // A new Sigrid token lasts a year from today: Home warns before then.
        let mut changes = changes.to_vec();
        if changes.iter().any(|c| {
            matches!(c, EnvChange::Set { key, value } if key == "SIGRID_TOKEN" && !value.trim().is_empty())
        }) {
            changes.push(EnvChange::Set {
                key: SIGRID_ADDED.into(),
                value: accounts::local_date(crate::home::now_secs()),
            });
        }
        self.save_file(&self.logins_path(), "Your logins", version_seen, &changes)?;
        self.read_logins()
    }

    pub fn save_client(
        &self,
        name: &str,
        version_seen: &str,
        changes: &[EnvChange],
    ) -> ClientsResult<ClientView> {
        let found = self
            .find_client(name)
            .ok_or_else(|| ClientsError::NotFound(format!("{name} client")))?;
        self.save_file(&self.client_file(&found), &found, version_seen, changes)?;
        self.read_client(&found)
    }

    pub fn save_repo(
        &self,
        name: &str,
        version_seen: &str,
        changes: &[EnvChange],
    ) -> ClientsResult<ClientView> {
        let entry = self
            .find_repo(name)
            .ok_or_else(|| ClientsError::NotFound(format!("{name} repo")))?;
        self.save_file(&entry.path, &entry.name, version_seen, changes)?;
        self.read_repo(&entry.name)
    }

    /// Refuses a client name that's taken (ignoring case) or in the way.
    fn check_new_client(&self, name: &str) -> ClientsResult<()> {
        check_name(name)?;
        if let Some(existing) = self.find_client(name) {
            return Err(ClientsError::Invalid(format!(
                "There's already a {existing} client."
            )));
        }
        let dir = self.client_dir(name);
        if fs::symlink_metadata(&dir).is_ok() {
            return Err(ClientsError::Invalid(format!(
                "{} is in the way.",
                tilde(&dir)
            )));
        }
        Ok(())
    }

    /// Refuses a repo name that's taken anywhere in the store, ignoring case.
    fn check_new_repo(&self, name: &str) -> ClientsResult<()> {
        check_name(name)?;
        if let Some(existing) = self.find(name) {
            return Err(ClientsError::Invalid(format!(
                "There's already a {existing} repo."
            )));
        }
        Ok(())
    }

    /// Makes a client's folder with `client.env` holding `text`.
    pub(crate) fn create_client_with(&self, name: &str, text: &str) -> ClientsResult<()> {
        self.check_new_client(name)?;
        self.ensure_dir()?;
        ensure_private_dir(&self.client_dir(name))?;
        envfile::write_atomic(&self.client_file(name), text, 0o600)?;
        Ok(())
    }

    /// A new client: a folder with `client.env` holding the client-level
    /// known keys, empty. Names are unique ignoring case.
    pub fn create_client(&self, name: &str) -> ClientsResult<ClientView> {
        self.create_client_with(name, &template(CLIENT_GROUPS))?;
        self.read_client(name)
    }

    /// Writes a new repo's file in a client's folder.
    pub(crate) fn create_repo_with(
        &self,
        client: &str,
        name: &str,
        text: &str,
    ) -> ClientsResult<()> {
        let client = self
            .find_client(client)
            .ok_or_else(|| ClientsError::NotFound(format!("{client} client")))?;
        self.check_new_repo(name)?;
        let path = self.repo_path(Some(&client), name);
        if fs::symlink_metadata(&path).is_ok() {
            return Err(ClientsError::Invalid(format!(
                "{} is in the way.",
                tilde(&path)
            )));
        }
        ensure_private_dir(&self.client_dir(&client))?;
        envfile::write_atomic(&path, text, 0o600)?;
        Ok(())
    }

    /// A new repo under a client, holding the repo-level known keys, empty.
    /// Repo names are unique across every client, ignoring case.
    pub fn create_repo(&self, client: &str, name: &str) -> ClientsResult<ClientView> {
        // Connected to nothing until the user adds a service.
        let text = format!(
            "{}\n# Connectors\n{}=''\n",
            template(REPO_GROUPS),
            connections::KEY
        );
        self.create_repo_with(client, name, &text)?;
        self.read_repo(name)
    }

    /// Renames a client's folder. Changing only the case is allowed.
    pub fn rename_client(&self, from: &str, to: &str) -> ClientsResult<ClientView> {
        check_name(to)?;
        let found = self
            .find_client(from)
            .ok_or_else(|| ClientsError::NotFound(format!("{from} client")))?;
        if found == to {
            return self.read_client(to);
        }
        if let Some(other) = self.find_client(to)
            && other != found
        {
            return Err(ClientsError::Invalid(format!(
                "There's already a {other} client."
            )));
        }
        let target = self.client_dir(to);
        if !found.eq_ignore_ascii_case(to) && fs::symlink_metadata(&target).is_ok() {
            return Err(ClientsError::Invalid(format!(
                "{} is in the way.",
                tilde(&target)
            )));
        }
        rename_via_tmp(&self.client_dir(&found), &target)?;
        self.read_client(to)
    }

    /// Renames a repo's file. Changing only the case is allowed.
    pub fn rename_repo(&self, from: &str, to: &str) -> ClientsResult<ClientView> {
        check_name(to)?;
        let entry = self
            .find_repo(from)
            .ok_or_else(|| ClientsError::NotFound(format!("{from} repo")))?;
        if entry.name == to {
            return self.read_repo(to);
        }
        if let Some(other) = self.find(to)
            && other != entry.name
        {
            return Err(ClientsError::Invalid(format!(
                "There's already a {other} repo."
            )));
        }
        rename_via_tmp(&entry.path, &self.repo_path(entry.client.as_deref(), to))?;
        self.read_repo(to)
    }

    /// Moves a repo's file into another client's folder (a flat one into a
    /// client, too). Its values then build on that client's.
    pub fn move_repo(&self, name: &str, client: &str) -> ClientsResult<ClientView> {
        let entry = self
            .find_repo(name)
            .ok_or_else(|| ClientsError::NotFound(format!("{name} repo")))?;
        let client = self
            .find_client(client)
            .ok_or_else(|| ClientsError::NotFound(format!("{client} client")))?;
        if entry.client.as_deref() == Some(client.as_str()) {
            return self.read_repo(&entry.name);
        }
        if fs::symlink_metadata(&entry.path)?.file_type().is_symlink() {
            return Err(ClientsError::Invalid(format!(
                "{} is a symbolic link.",
                tilde(&entry.path)
            )));
        }
        let to = self.repo_path(Some(&client), &entry.name);
        if fs::symlink_metadata(&to).is_ok() {
            return Err(ClientsError::Invalid(format!(
                "{} is in the way.",
                tilde(&to)
            )));
        }
        ensure_private_dir(&self.client_dir(&client))?;
        fs::rename(&entry.path, &to)?;
        self.read_repo(&entry.name)
    }

    /// Deletes a client with no repos by handing its folder to `trash` (the
    /// Trash, in the app), and returns where it went.
    pub fn delete_client(
        &self,
        name: &str,
        trash: impl FnOnce(&Path) -> Result<PathBuf, String>,
    ) -> ClientsResult<PathBuf> {
        let found = self
            .find_client(name)
            .ok_or_else(|| ClientsError::NotFound(format!("{name} client")))?;
        let dir = self.client_dir(&found);
        let others: Vec<String> = fs::read_dir(&dir)?
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| n != CLIENT_FILE && !n.starts_with('.'))
            .collect();
        if !others.is_empty() {
            return Err(ClientsError::Invalid(format!(
                "{found} still has repos (or other files): move or delete them first."
            )));
        }
        trash(&dir).map_err(ClientsError::Invalid)
    }

    /// Deletes a repo by handing its file to `trash`, and returns where it went.
    pub fn delete_repo(
        &self,
        name: &str,
        trash: impl FnOnce(&Path) -> Result<PathBuf, String>,
    ) -> ClientsResult<PathBuf> {
        let entry = self
            .find_repo(name)
            .ok_or_else(|| ClientsError::NotFound(format!("{name} repo")))?;
        trash(&entry.path).map_err(ClientsError::Invalid)
    }

    /// Changes whenever any file in the store does (by size and time only),
    /// so a plan applies to what was shown.
    pub(crate) fn fingerprint_into(&self, h: &mut impl std::hash::Hasher) {
        use std::hash::Hash;
        let mut files = self.files();
        files.push(self.shared_path());
        files.push(self.logins_path());
        for f in files {
            f.hash(h);
            config::version(&f).hash(h);
        }
        self.client_names().hash(h);
    }
}

/// Every key's value (the last one, as the shell sees it).
pub(crate) fn values_of(file: &envfile::EnvFile) -> BTreeMap<String, String> {
    file.vars()
        .into_iter()
        .map(|v| (v.key.to_string(), v.value.to_string()))
        .collect()
}

/// `over`'s non-empty values on top of `base`.
pub(crate) fn overlay(base: &mut BTreeMap<String, String>, over: BTreeMap<String, String>) {
    for (k, v) in over {
        if !v.is_empty() || !base.contains_key(&k) {
            base.insert(k, v);
        }
    }
}

fn overlay_sourced(
    base: &mut BTreeMap<String, (String, ValueSource)>,
    over: BTreeMap<String, String>,
    from: ValueSource,
) {
    for (k, v) in over {
        if !v.is_empty() || !base.contains_key(&k) {
            base.insert(k, (v, from));
        }
    }
}

fn plain(values: &BTreeMap<String, (String, ValueSource)>) -> BTreeMap<String, String> {
    values
        .iter()
        .map(|(k, (v, _))| (k.clone(), v.clone()))
        .collect()
}

/// A new file's text: each group's keys, empty, under a comment.
pub fn template(groups: &[Group]) -> String {
    let mut out = String::new();
    for (i, (_, label, keys)) in groups.iter().enumerate() {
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
/// has a value, from the logins and then the run's repo's client and its own
/// file, when it's in the store. Never stored anywhere; the runner sets them.
pub fn env_for_run(
    store: &Store,
    keys: &[String],
    client: Option<&str>,
) -> ClientsResult<BTreeMap<String, String>> {
    if keys.is_empty() {
        return Ok(BTreeMap::new());
    }
    let in_store = match client {
        Some(c) => store.values(c)?.map(|(_, v)| v),
        None => None,
    };
    let values = match in_store {
        Some(v) => v,
        None => store.logins_values()?,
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
