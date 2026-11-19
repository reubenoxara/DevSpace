//! Which services a repo is connected to: the user adds each one to a repo
//! (Settings › Clients › a repo › Connectors), and a run on that repo reads
//! only those, whatever settings happen to be there. Kept as one line in the
//! repo's own file, `CONNECTORS='jira,github,sigrid'`, so the runner reads it
//! like every other setting, without the database. A repo whose file has no
//! such line yet gets the services it already has every setting for, and
//! start-up writes that down once ([`Store::write_missing_connections`]).
//! A new repo starts connected to nothing (`CONNECTORS=''`). A tool's own
//! client file, outside the store, has no connections and reads what it has
//! settings for.
//!
//! A service's settings are split by level: `repo_keys` on the repo,
//! `client_keys` on its client (shared by its other repos, so disconnecting
//! never clears them). The repo's and the client's settings forms leave
//! these to the Connectors section.

use std::collections::{BTreeMap, BTreeSet};

use crate::agents::Service;
use crate::agents::connectors::needs;
use crate::config::EnvChange;

use super::{
    CLIENT_GROUPS, ClientView, ClientsError, ClientsResult, KnownKey, REPO_GROUPS, RepoEntry,
    Store, is_secret,
};

/// The repo file's key for its connections.
pub const KEY: &str = "CONNECTORS";

/// A service's id in `CONNECTORS`, as the frontend spells it.
pub fn id(service: Service) -> &'static str {
    match service {
        Service::Jira => "jira",
        Service::Github => "github",
        Service::Figma => "figma",
        Service::Confluence => "confluence",
        Service::Slack => "slack",
        Service::Database => "database",
        Service::Sigrid => "sigrid",
        Service::Google => "google",
    }
}

/// The services a `CONNECTORS` value names; anything else is ignored.
pub fn parse(value: &str) -> BTreeSet<Service> {
    value
        .split(',')
        .map(str::trim)
        .filter_map(|s| {
            Service::ALL
                .into_iter()
                .find(|x| id(*x).eq_ignore_ascii_case(s))
        })
        .collect()
}

/// A `CONNECTORS` value, in the services' own order.
pub fn render(set: &BTreeSet<Service>) -> String {
    Service::ALL
        .into_iter()
        .filter(|s| set.contains(s))
        .map(id)
        .collect::<Vec<_>>()
        .join(",")
}

/// The settings a service takes on the repo itself.
pub fn repo_keys(service: Service) -> &'static [&'static str] {
    match service {
        Service::Jira => &["JIRA_PROJECT"],
        Service::Database => &["DATABASE_URL"],
        Service::Sigrid => &["SIGRID_SYSTEM", "SIGRID_SUBSYSTEM"],
        // GitHub reads REPO_DIR, which every agent needs and lives under
        // Repository; Figma, Slack and Confluence need only a login.
        Service::Github
        | Service::Figma
        | Service::Slack
        | Service::Confluence
        | Service::Google => &[],
    }
}

/// The settings a service takes on the client, shared by its repos.
pub fn client_keys(service: Service) -> &'static [&'static str] {
    match service {
        Service::Jira => &["JIRA_URL"],
        Service::Confluence => &["CONFLUENCE_URL"],
        Service::Sigrid => &["SIGRID_CUSTOMER"],
        Service::Google => &["GOOGLE_FILES"],
        Service::Github | Service::Figma | Service::Slack | Service::Database => &[],
    }
}

/// Whether one of a repo's own settings belongs to a connector, so the
/// repo's settings form leaves it to the Connectors section.
pub fn service_of_group(id: &str) -> Option<Service> {
    match id {
        "jira" => Some(Service::Jira),
        "database" => Some(Service::Database),
        "sigrid" => Some(Service::Sigrid),
        "confluence" => Some(Service::Confluence),
        "google" => Some(Service::Google),
        _ => None,
    }
}

/// A known key with its description, for the connect dialog.
pub fn known(key: &str) -> KnownKey {
    let description = REPO_GROUPS
        .iter()
        .chain(CLIENT_GROUPS)
        .flat_map(|(_, _, keys)| keys.iter())
        .find(|(k, _)| *k == key)
        .map(|(_, d)| d.to_string())
        .unwrap_or_default();
    KnownKey {
        key: key.to_string(),
        description,
        secret: is_secret(key, ""),
    }
}

/// The services a repo has every setting for: what it's connected to until
/// its file says otherwise.
pub fn derived(values: &BTreeMap<String, String>) -> BTreeSet<Service> {
    Service::ALL
        .into_iter()
        .filter(|s| {
            needs(*s)
                .iter()
                .all(|k| values.get(*k).is_some_and(|v| !v.is_empty()))
        })
        .collect()
}

impl Store {
    /// The repo file's own `CONNECTORS`, if it has the line.
    fn own_connections(&self, entry: &RepoEntry) -> ClientsResult<Option<BTreeSet<Service>>> {
        let file = Self::read_file(&entry.path)?;
        Ok(file
            .vars()
            .into_iter()
            .rev()
            .find(|v| v.key == KEY)
            .map(|v| parse(v.value)))
    }

    /// The services `name` is connected to; `None` when the repo isn't in
    /// the store (a tool's own client file, which keeps reading everything
    /// it has settings for).
    pub fn connected(&self, name: &str) -> ClientsResult<Option<BTreeSet<Service>>> {
        let Some(entry) = self.find_repo(name) else {
            return Ok(None);
        };
        if let Some(own) = self.own_connections(&entry)? {
            return Ok(Some(own));
        }
        let values = self
            .values(&entry.name)?
            .map(|(_, v)| v)
            .unwrap_or_default();
        Ok(Some(derived(&values)))
    }

    fn write_connections(&self, entry: &RepoEntry, set: &BTreeSet<Service>) -> ClientsResult<()> {
        let version = crate::config::version(&entry.path);
        self.save_file(
            &entry.path,
            &entry.name,
            &version,
            &[EnvChange::Set {
                key: KEY.into(),
                value: render(set),
            }],
        )
    }

    /// Writes down what each repo without a `CONNECTORS` line is connected
    /// to now, so nothing that works today stops, and nothing new is read
    /// without the user adding it. Returns the repos written.
    pub fn write_missing_connections(&self) -> ClientsResult<Vec<String>> {
        let mut written = Vec::new();
        for entry in self.repos() {
            if self.own_connections(&entry)?.is_some() {
                continue;
            }
            let values = self
                .values(&entry.name)?
                .map(|(_, v)| v)
                .unwrap_or_default();
            self.write_connections(&entry, &derived(&values))?;
            written.push(entry.name);
        }
        Ok(written)
    }

    /// Connects `service` to `name`, saving its settings: `repo` on the repo,
    /// `client` on its client. Only the service's own keys are taken. `also` are more repos of the same
    /// client to connect, for a service with no settings of the repo's own.
    pub fn connect(
        &self,
        name: &str,
        service: Service,
        repo: &[EnvChange],
        client: &[EnvChange],
        also: &[String],
    ) -> ClientsResult<ClientView> {
        let entry = self
            .find_repo(name)
            .ok_or_else(|| ClientsError::NotFound(format!("{name} repo")))?;
        let check = |changes: &[EnvChange], allowed: &[&str]| -> ClientsResult<()> {
            for c in changes {
                let key = match c {
                    EnvChange::Set { key, .. } | EnvChange::Remove { key } => key,
                };
                if !allowed.contains(&key.as_str()) {
                    return Err(ClientsError::Invalid(format!(
                        "{key} isn't one of {}'s settings.",
                        crate::agents::connectors::service_name(service)
                    )));
                }
            }
            Ok(())
        };
        check(repo, repo_keys(service))?;
        check(client, client_keys(service))?;
        let mut others = Vec::new();
        for other in also {
            let found = self
                .find_repo(other)
                .ok_or_else(|| ClientsError::NotFound(format!("{other} repo")))?;
            if found.name.eq_ignore_ascii_case(&entry.name) {
                continue;
            }
            if !repo_keys(service).is_empty() || found.client != entry.client {
                return Err(ClientsError::Invalid(format!(
                    "{} can't be connected along with {}.",
                    found.name, entry.name
                )));
            }
            others.push(found);
        }

        // Settings first, then the connections, so a refused value connects
        // nothing.
        if !client.is_empty() {
            let path = self.client_file(&entry.client);
            self.save_file(&path, &entry.client, &crate::config::version(&path), client)?;
        }
        if !repo.is_empty() {
            self.save_file(
                &entry.path,
                &entry.name,
                &crate::config::version(&entry.path),
                repo,
            )?;
        }
        for e in std::iter::once(&entry).chain(others.iter()) {
            let mut set = self.connected(&e.name)?.unwrap_or_default();
            set.insert(service);
            self.write_connections(e, &set)?;
        }
        self.read_repo(&entry.name)
    }

    /// Disconnects `service` from `name`; with `clear`, also removes its
    /// settings on the repo (never the client's, which its other repos
    /// share).
    pub fn disconnect(
        &self,
        name: &str,
        service: Service,
        clear: bool,
    ) -> ClientsResult<ClientView> {
        let entry = self
            .find_repo(name)
            .ok_or_else(|| ClientsError::NotFound(format!("{name} repo")))?;
        let mut set = self.connected(&entry.name)?.unwrap_or_default();
        set.remove(&service);
        self.write_connections(&entry, &set)?;
        if clear && !repo_keys(service).is_empty() {
            let changes: Vec<EnvChange> = repo_keys(service)
                .iter()
                .map(|k| EnvChange::Remove { key: k.to_string() })
                .collect();
            self.save_file(
                &entry.path,
                &entry.name,
                &crate::config::version(&entry.path),
                &changes,
            )?;
        }
        self.read_repo(&entry.name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn set_up() -> (tempfile::TempDir, Store) {
        let tmp = tempfile::tempdir().unwrap();
        let store = Store::at(tmp.path().join("clients"));
        // Repos from before connectors: no CONNECTORS line.
        let old = super::super::template(REPO_GROUPS);
        store.create_client("Chill").unwrap();
        store
            .create_repo_with("Chill", "Chill_Backend", &old)
            .unwrap();
        store
            .create_repo_with("Chill", "Chill_Frontend", &old)
            .unwrap();
        store.create_client("FP").unwrap();
        store.create_repo_with("FP", "FP_BAU", &old).unwrap();
        (tmp, store)
    }

    fn set(store: &Store, path: &std::path::Path, key: &str, value: &str) {
        store
            .save_file(
                path,
                "t",
                &crate::config::version(path),
                &[EnvChange::Set {
                    key: key.into(),
                    value: value.into(),
                }],
            )
            .unwrap();
    }

    #[test]
    fn a_new_repo_is_connected_to_nothing() {
        let (_tmp, store) = set_up();
        store.create_repo("FP", "FP_1P").unwrap();
        assert_eq!(store.connected("FP_1P").unwrap(), Some(BTreeSet::new()));
        // Its connections are the Connectors section, not a setting.
        let view = store.read_repo("FP_1P").unwrap();
        assert!(view.vars.iter().all(|v| v.key != KEY));
        assert!(view.connectors.iter().all(|c| !c.connected));
    }

    #[test]
    fn parses_and_renders_in_order() {
        let s = parse(" sigrid,JIRA , nope,github");
        assert_eq!(render(&s), "jira,github,sigrid");
        assert!(parse("").is_empty());
    }

    #[test]
    fn writes_down_what_each_repo_has_once() {
        let (_tmp, store) = set_up();
        let chill = store.find_repo("Chill_Backend").unwrap();
        set(
            &store,
            &store.client_file("Chill"),
            "JIRA_URL",
            "https://chill.atlassian.net",
        );
        set(&store, &store.logins_path(), "JIRA_EMAIL", "me@example.com");
        set(
            &store,
            &store.logins_path(),
            "JIRA_API_TOKEN",
            "tok-0123456789",
        );
        set(&store, &chill.path, "REPO_DIR", "~/Workspace/chill/backend");

        // No line yet: what it has every setting for.
        let now = store.connected("chill_backend").unwrap().unwrap();
        assert_eq!(render(&now), "jira,github,confluence");
        let written = store.write_missing_connections().unwrap();
        assert_eq!(written.len(), 3);
        assert!(
            fs::read_to_string(&chill.path)
                .unwrap()
                .contains("CONNECTORS='jira,github,confluence'")
        );
        // Written once: Sigrid's settings later don't connect it.
        set(&store, &chill.path, "SIGRID_SYSTEM", "cms");
        assert!(store.write_missing_connections().unwrap().is_empty());
        assert!(
            !store
                .connected("Chill_Backend")
                .unwrap()
                .unwrap()
                .contains(&Service::Sigrid)
        );
        assert_eq!(store.connected("nope").unwrap(), None);
    }

    #[test]
    fn connects_with_its_settings_and_disconnects() {
        let (_tmp, store) = set_up();
        store.write_missing_connections().unwrap();
        let view = store
            .connect(
                "Chill_Backend",
                Service::Sigrid,
                &[
                    EnvChange::Set {
                        key: "SIGRID_SYSTEM".into(),
                        value: "cms".into(),
                    },
                    EnvChange::Set {
                        key: "SIGRID_SUBSYSTEM".into(),
                        value: "backend".into(),
                    },
                ],
                &[EnvChange::Set {
                    key: "SIGRID_CUSTOMER".into(),
                    value: "chillinsurance".into(),
                }],
                &[],
            )
            .unwrap();
        let sigrid = view
            .connectors
            .iter()
            .find(|c| c.service == Service::Sigrid)
            .unwrap();
        assert!(sigrid.connected);
        assert_eq!(sigrid.missing, ["SIGRID_TOKEN"]);
        let client = fs::read_to_string(store.client_file("Chill")).unwrap();
        assert!(client.contains("SIGRID_CUSTOMER='chillinsurance'"));
        // Only the service's own keys.
        let err = store
            .connect(
                "Chill_Backend",
                Service::Sigrid,
                &[EnvChange::Set {
                    key: "REPO_DIR".into(),
                    value: "/tmp".into(),
                }],
                &[],
                &[],
            )
            .unwrap_err();
        assert!(err.to_string().contains("REPO_DIR"));
        // Repo settings of its own: never along with another repo.
        assert!(
            store
                .connect(
                    "Chill_Backend",
                    Service::Sigrid,
                    &[],
                    &[],
                    &["Chill_Frontend".into()]
                )
                .is_err()
        );
        // A login-only service: along with a sibling, not another client's.
        store
            .connect(
                "Chill_Backend",
                Service::Figma,
                &[],
                &[],
                &["chill_frontend".into()],
            )
            .unwrap();
        assert!(
            store
                .connected("Chill_Frontend")
                .unwrap()
                .unwrap()
                .contains(&Service::Figma)
        );
        assert!(
            store
                .connect(
                    "Chill_Backend",
                    Service::Figma,
                    &[],
                    &[],
                    &["FP_BAU".into()]
                )
                .is_err()
        );

        let view = store
            .disconnect("Chill_Backend", Service::Sigrid, true)
            .unwrap();
        assert!(
            !view
                .connectors
                .iter()
                .any(|c| c.service == Service::Sigrid && c.connected)
        );
        let repo = fs::read_to_string(store.find_repo("Chill_Backend").unwrap().path).unwrap();
        assert!(!repo.contains("SIGRID_SYSTEM"));
        // The client's stays for its other repos.
        assert!(
            fs::read_to_string(store.client_file("Chill"))
                .unwrap()
                .contains("SIGRID_CUSTOMER='chillinsurance'")
        );
    }
}
