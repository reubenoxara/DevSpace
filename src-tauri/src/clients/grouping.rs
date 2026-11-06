//! Grouping Phase 16's flat store into clients, once, from Settings ›
//! Clients: each flat `<REPO>.env` goes into a client's folder, what every
//! repo of a client shares goes once into its `client.env`, the login keys of
//! `shared.env` go to `logins.env`, its other keys onto the clients, and the
//! flat files go to the Trash only after everything is written.
//!
//! Everything is worked out in memory first, and nothing is written unless
//! every repo's values (the logins, then its client's, then its own) come
//! out exactly as they were.

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hasher};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use specta::Type;

use super::{
    CLIENT_GROUPS, ClientsError, ClientsResult, LOGIN_KEYS, Store, check_name, overlay,
    suggest_client, template, values_of,
};
use crate::envfile::{self, EnvFile};
use crate::paths::tilde;

/// The client the user chose for a flat repo.
#[derive(Debug, Clone, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct GroupChoice {
    pub repo: String,
    pub client: String,
}

/// One flat repo in the plan. Key names only, never values.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct GroupingRepo {
    pub name: String,
    /// The client its name suggests (`Chill_Backend` → `Chill`).
    pub suggested: String,
    /// The client it goes into with the choices given (else the suggestion).
    pub client: String,
    /// Keys that leave its file for its client's `client.env`.
    pub to_client: Vec<String>,
    /// Login keys dropped from its file because `logins.env` has the same value.
    pub to_logins: Vec<String>,
    /// Keys it keeps as its own.
    pub keeps: Vec<String>,
}

/// One client the grouping writes. Key names only.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct GroupingClient {
    pub name: String,
    /// Already in the store.
    pub exists: bool,
    /// Its repos after grouping (those already in it, too).
    pub repos: Vec<String>,
    /// Keys its repos all had, kept once here.
    pub shared_by_repos: Vec<String>,
    /// `shared.env`'s other keys it takes, since it doesn't set them.
    pub from_shared: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct GroupingPlan {
    /// Whether there's anything to group.
    pub needed: bool,
    /// Changes when any file in the store does, so grouping applies what was shown.
    pub fingerprint: String,
    pub repos: Vec<GroupingRepo>,
    pub clients: Vec<GroupingClient>,
    /// Login keys `shared.env` gives `logins.env`.
    pub to_logins: Vec<String>,
    /// Why it can't be applied as chosen, if it can't.
    pub problems: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct GroupingResult {
    /// Clients made by the grouping.
    pub created: Vec<String>,
    /// How many repos went into clients.
    pub repos: u32,
    /// Where Phase 16's files went in the Trash.
    pub trashed: Vec<String>,
}

/// Non-empty values only: an empty value is the same as none to every reader.
type Values = BTreeMap<String, String>;

fn set_values(values: Values) -> Values {
    values.into_iter().filter(|(_, v)| !v.is_empty()).collect()
}

struct ClientWork {
    name: String,
    exists: bool,
    file: EnvFile,
    changed: bool,
    shared_by_repos: Vec<String>,
    from_shared: Vec<String>,
}

struct RepoWork {
    name: String,
    client: String,
    /// A flat repo being grouped (else one already in a client).
    incoming: bool,
    from: PathBuf,
    to: PathBuf,
    file: EnvFile,
    changed: bool,
    before: Values,
    to_client: Vec<String>,
    to_logins: Vec<String>,
}

struct Work {
    fingerprint: String,
    logins: EnvFile,
    logins_changed: bool,
    to_logins: Vec<String>,
    clients: Vec<ClientWork>,
    repos: Vec<RepoWork>,
    suggested: BTreeMap<String, String>,
    problems: Vec<String>,
}

fn fingerprint(store: &Store) -> String {
    let mut h = DefaultHasher::new();
    store.fingerprint_into(&mut h);
    format!("{:016x}", h.finish())
}

fn effective(logins: &Values, client: &EnvFile, own: &EnvFile) -> Values {
    let mut out = logins.clone();
    overlay(&mut out, set_values(values_of(client)));
    overlay(&mut out, set_values(values_of(own)));
    out
}

fn set(file: &mut EnvFile, key: &str, value: &str, problems: &mut Vec<String>, who: &str) -> bool {
    match file.set(key, value) {
        Ok(()) => true,
        Err(_) => {
            problems.push(format!(
                "{key} in {who} has a single quote or a line break, so it can't be moved: edit it first."
            ));
            false
        }
    }
}

fn work_out(store: &Store, choices: Option<&[GroupChoice]>) -> ClientsResult<Work> {
    let fingerprint = fingerprint(store);
    let mut problems: Vec<String> = Vec::new();
    let shared = values_of(&Store::read_file(&store.shared_path())?);
    let mut logins = Store::read_file(&store.logins_path())?;
    let logins_own = set_values(values_of(&logins));
    let mut base_before = set_values(shared.clone());
    overlay(&mut base_before, logins_own.clone());

    // Who goes where.
    let legacy = store.legacy_repos();
    let suggested: BTreeMap<String, String> = legacy
        .iter()
        .map(|r| (r.name.clone(), suggest_client(&r.name)))
        .collect();
    let mut chosen: Vec<(String, String)> = Vec::new();
    match choices {
        None => {
            for r in &legacy {
                chosen.push((r.name.clone(), suggested[&r.name].clone()));
            }
        }
        Some(choices) => {
            for c in choices {
                match legacy.iter().find(|r| r.name.eq_ignore_ascii_case(&c.repo)) {
                    Some(r) => {
                        if chosen.iter().any(|(n, _)| *n == r.name) {
                            problems.push(format!("{} is chosen twice.", r.name));
                        } else {
                            chosen.push((r.name.clone(), c.client.trim().to_string()));
                        }
                    }
                    None => problems.push(format!("{} isn't a repo left to group.", c.repo)),
                }
            }
            for r in &legacy {
                if !chosen.iter().any(|(n, _)| *n == r.name) {
                    problems.push(format!("Choose a client for {}.", r.name));
                }
            }
        }
    }
    // One spelling per client: the store's, else the first chosen.
    let existing = store.client_names();
    let mut spelling: Vec<String> = existing.clone();
    for (repo, client) in &mut chosen {
        if let Err(e) = check_name(client) {
            problems.push(format!("{repo}'s client: {e}"));
            continue;
        }
        match spelling.iter().find(|s| s.eq_ignore_ascii_case(client)) {
            Some(s) => *client = s.clone(),
            None => {
                if std::fs::symlink_metadata(store.client_dir(client)).is_ok() {
                    problems.push(format!(
                        "{} is in the way of the {client} client.",
                        tilde(&store.client_dir(client))
                    ));
                }
                spelling.push(client.clone());
            }
        }
    }

    // Logins: shared.env's login keys where logins.env doesn't set them.
    let mut to_logins = Vec::new();
    let mut logins_changed = false;
    for key in LOGIN_KEYS {
        if let Some(v) = shared.get(*key).filter(|v| !v.is_empty())
            && !logins_own.contains_key(*key)
            && set(&mut logins, key, v, &mut problems, "shared.env")
        {
            to_logins.push(key.to_string());
            logins_changed = true;
        }
    }
    let logins_after = set_values(values_of(&logins));
    // shared.env's other keys, where logins.env doesn't already win over them.
    let shared_other: Vec<(String, String)> = shared
        .iter()
        .filter(|(k, v)| {
            !v.is_empty() && !LOGIN_KEYS.contains(&k.as_str()) && !logins_own.contains_key(*k)
        })
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();

    // Every client, existing or new.
    let mut clients: Vec<ClientWork> = Vec::new();
    for name in &spelling {
        let exists = existing.contains(name);
        let file = if exists {
            Store::read_file(&store.client_file(name))?
        } else {
            envfile::parse(&template(CLIENT_GROUPS))
        };
        clients.push(ClientWork {
            name: name.clone(),
            exists,
            file,
            changed: !exists,
            shared_by_repos: Vec::new(),
            from_shared: Vec::new(),
        });
    }

    // Every repo: the flat ones being grouped and those already in clients,
    // with their values as they are now.
    let mut repos: Vec<RepoWork> = Vec::new();
    for entry in store.repos() {
        let own = Store::read_file(&entry.path)?;
        let (client, incoming) = match &entry.client {
            Some(c) => (c.clone(), false),
            None => match chosen.iter().find(|(n, _)| *n == entry.name) {
                Some((_, c)) => (c.clone(), true),
                None => continue,
            },
        };
        let before = match &entry.client {
            Some(c) => {
                let client_file = Store::read_file(&store.client_file(c))?;
                effective(&base_before, &client_file, &own)
            }
            None => {
                let mut v = base_before.clone();
                overlay(&mut v, set_values(values_of(&own)));
                v
            }
        };
        let to = store.repo_path(Some(&client), &entry.name);
        if incoming && std::fs::symlink_metadata(&to).is_ok() {
            problems.push(format!("{} is in the way.", tilde(&to)));
        }
        repos.push(RepoWork {
            name: entry.name.clone(),
            client,
            incoming,
            from: entry.path.clone(),
            to,
            file: own,
            changed: false,
            before,
            to_client: Vec::new(),
            to_logins: Vec::new(),
        });
    }

    // shared.env's other keys onto every client that doesn't set them, so
    // its repos keep them once shared.env has gone.
    for c in &mut clients {
        let own = set_values(values_of(&c.file));
        for (k, v) in &shared_other {
            if !own.contains_key(k) && set(&mut c.file, k, v, &mut problems, "shared.env") {
                c.from_shared.push(k.clone());
                c.changed = true;
            }
        }
    }

    // A login value the same as logins.env's is dropped from a grouped repo.
    for r in repos.iter_mut().filter(|r| r.incoming) {
        let own = set_values(values_of(&r.file));
        for key in LOGIN_KEYS {
            if own
                .get(*key)
                .is_some_and(|v| logins_after.get(*key) == Some(v))
            {
                r.file.remove(key);
                r.to_logins.push(key.to_string());
                r.changed = true;
            }
        }
    }

    // What every repo of a client has, the same and non-empty, goes onto
    // the client once. With a single repo, only the client-level keys move.
    for c in &mut clients {
        let members: Vec<usize> = (0..repos.len())
            .filter(|&i| repos[i].client == c.name)
            .collect();
        let incoming: Vec<usize> = members
            .iter()
            .copied()
            .filter(|&i| repos[i].incoming)
            .collect();
        let Some(&first) = incoming.first() else {
            continue;
        };
        let client_own = set_values(values_of(&c.file));
        let candidates = set_values(values_of(&repos[first].file));
        for (k, v) in candidates {
            let client_level = CLIENT_GROUPS
                .iter()
                .flat_map(|(_, _, keys)| keys.iter())
                .any(|(key, _)| *key == k);
            if members.len() < 2 && !client_level {
                continue;
            }
            if client_own.get(&k).is_some_and(|cv| *cv != v) {
                continue;
            }
            let all = members.iter().all(|&i| {
                let own = values_of(&repos[i].file);
                match own.get(&k).filter(|x| !x.is_empty()) {
                    Some(x) => *x == v,
                    None => !repos[i].incoming && client_own.get(&k) == Some(&v),
                }
            });
            if !all {
                continue;
            }
            if client_own.get(&k) != Some(&v) {
                if !set(&mut c.file, &k, &v, &mut problems, &repos[first].name) {
                    continue;
                }
                c.changed = true;
            }
            c.shared_by_repos.push(k.clone());
            for &i in &incoming {
                repos[i].file.remove(&k);
                repos[i].to_client.push(k.clone());
                repos[i].changed = true;
            }
        }
    }

    // Anything that would come out differently is put back on the repo
    // itself; a value it would gain that it can't hide is a problem.
    let client_file = |clients: &[ClientWork], name: &str| -> EnvFile {
        clients
            .iter()
            .find(|c| c.name == name)
            .map(|c| c.file.clone())
            .unwrap_or_else(|| envfile::parse(""))
    };
    for r in &mut repos {
        let after = effective(&logins_after, &client_file(&clients, &r.client), &r.file);
        let keys: Vec<String> = r.before.keys().chain(after.keys()).cloned().collect();
        for k in keys {
            if r.before.get(&k) == after.get(&k) {
                continue;
            }
            match r.before.get(&k).cloned() {
                Some(b) => {
                    if set(&mut r.file, &k, &b, &mut problems, &r.name) {
                        r.changed = true;
                        r.to_client.retain(|x| *x != k);
                        r.to_logins.retain(|x| *x != k);
                    }
                }
                None => problems.push(format!(
                    "{} would get {k} from {}, which it doesn't have now: remove it from {} or give {} its own value first.",
                    r.name, r.client, r.client, r.name
                )),
            }
        }
    }

    // The assertion: every repo's values are exactly what they were.
    for r in &repos {
        let after = effective(&logins_after, &client_file(&clients, &r.client), &r.file);
        if after != r.before {
            let changed: Vec<&String> = r
                .before
                .keys()
                .chain(after.keys())
                .filter(|k| r.before.get(*k) != after.get(*k))
                .collect();
            let msg = format!(
                "Grouping would change {}'s {}; nothing was changed.",
                r.name,
                changed
                    .iter()
                    .map(|k| k.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            if !problems.contains(&msg) {
                problems.push(msg);
            }
        }
    }

    Ok(Work {
        fingerprint,
        logins,
        logins_changed,
        to_logins,
        clients,
        repos,
        suggested,
        problems,
    })
}

impl Store {
    /// What grouping would do: every flat repo with the client its name
    /// suggests (or the one chosen), and the key names that move. Reads,
    /// changes nothing.
    pub fn grouping_plan(&self, choices: Option<&[GroupChoice]>) -> ClientsResult<GroupingPlan> {
        let work = work_out(self, choices)?;
        let needed = self.grouping_needed();
        let mut repos: Vec<GroupingRepo> = work
            .repos
            .iter()
            .filter(|r| r.incoming)
            .map(|r| GroupingRepo {
                name: r.name.clone(),
                suggested: work.suggested.get(&r.name).cloned().unwrap_or_default(),
                client: r.client.clone(),
                to_client: r.to_client.clone(),
                to_logins: r.to_logins.clone(),
                keeps: values_of(&r.file).into_keys().collect(),
            })
            .collect();
        repos.sort_by_key(|r| r.name.to_lowercase());
        let clients = work
            .clients
            .iter()
            .filter(|c| c.changed || work.repos.iter().any(|r| r.incoming && r.client == c.name))
            .map(|c| GroupingClient {
                name: c.name.clone(),
                exists: c.exists,
                repos: work
                    .repos
                    .iter()
                    .filter(|r| r.client == c.name)
                    .map(|r| r.name.clone())
                    .collect(),
                shared_by_repos: c.shared_by_repos.clone(),
                from_shared: c.from_shared.clone(),
            })
            .collect();
        Ok(GroupingPlan {
            needed,
            fingerprint: work.fingerprint,
            repos,
            clients,
            to_logins: work.to_logins,
            problems: work.problems,
        })
    }

    /// Groups the flat store as chosen, if nothing in it changed since the
    /// plan (`fingerprint_seen`). Checks everything first and writes nothing
    /// on any problem; Phase 16's files are handed to `trash` only after
    /// everything is written.
    pub fn apply_grouping(
        &self,
        choices: &[GroupChoice],
        fingerprint_seen: &str,
        mut trash: impl FnMut(&Path) -> Result<PathBuf, String>,
    ) -> ClientsResult<GroupingResult> {
        let work = work_out(self, Some(choices))?;
        if work.fingerprint != fingerprint_seen {
            return Err(ClientsError::Conflict("DevSpace's clients".into()));
        }
        if !work.problems.is_empty() {
            return Err(ClientsError::Invalid(work.problems.join(" ")));
        }

        self.ensure_dir()?;
        if work.logins_changed {
            envfile::write_atomic(&self.logins_path(), &work.logins.render(), 0o600)?;
        }
        let mut created = Vec::new();
        for c in &work.clients {
            if !c.changed {
                continue;
            }
            super::ensure_private_dir(&self.client_dir(&c.name))?;
            envfile::write_atomic(&self.client_file(&c.name), &c.file.render(), 0o600)?;
            if !c.exists {
                created.push(c.name.clone());
            }
        }
        let mut grouped = 0u32;
        for r in &work.repos {
            if r.incoming {
                envfile::write_atomic(&r.to, &r.file.render(), 0o600)?;
                grouped += 1;
            } else if r.changed {
                envfile::write_atomic(&r.to, &r.file.render(), 0o600)?;
            }
        }

        // Only now do Phase 16's files go.
        let mut trashed = Vec::new();
        for r in work.repos.iter().filter(|r| r.incoming) {
            trashed.push(tilde(&trash(&r.from).map_err(ClientsError::Invalid)?));
        }
        let shared = self.shared_path();
        if super::is_regular_file(&shared) {
            trashed.push(tilde(&trash(&shared).map_err(ClientsError::Invalid)?));
        }
        Ok(GroupingResult {
            created,
            repos: grouped,
            trashed,
        })
    }
}
