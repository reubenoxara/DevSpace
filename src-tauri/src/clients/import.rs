//! Importing repos into DevSpace's clients from the tools' own files, once,
//! from Settings › Clients: every dotenv file the manifests' `configFiles`
//! name (jira-pickup's and code-review's `clients/*.env` and `env`,
//! `Workflows/.env`). Per-client files merge by name ignoring case, and each
//! name is a repo; plain files (`env`, `.env`) give their login keys to
//! `logins.env` and their other keys to the clients the import makes.
//!
//! A repo already in the store keeps its client; a new one goes into the
//! client its name suggests (`Chill_Backend` → `Chill`), made if missing. A
//! store still in Phase 16's flat layout is grouped first.
//!
//! Where files disagree on a key, the plan shows each side (secrets as hints
//! only) with the files it comes from, and the user picks a side by its id:
//! values never travel to the window and back. A repo already in DevSpace's
//! clients is another side (its values as a run gets them), the default, and
//! isn't imported at all unless the user includes it. The tools' files are
//! only read, never changed.

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use specta::Type;

use super::{
    CLIENT_GROUPS, ClientsError, ClientsResult, GROUPS, LOGIN_KEYS, REPO_GROUPS, Store, is_secret,
    overlay, suggest_client, template, valid_name, values_of,
};
use crate::config::{self, secret_hint};
use crate::envfile;
use crate::manifest::scan::Project;
use crate::manifest::types::ConfigFormat;
use crate::paths::tilde;

/// The option id of the value DevSpace's clients already hold.
pub const DEVSPACE: &str = "devspace";

/// One of the tools' files the import reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFile {
    pub path: PathBuf,
    /// The client a per-client file is for, as the file spells it; `None`
    /// for a shared file.
    pub client: Option<String>,
}

/// Every existing dotenv file the projects' `configFiles` name, each once
/// (by its real path), private folders skipped as the Config tab skips them.
pub fn find_files(projects: &[Project]) -> Vec<SourceFile> {
    let mut projects: Vec<&Project> = projects.iter().collect();
    projects.sort_by(|a, b| a.id.cmp(&b.id));
    let mut out: Vec<SourceFile> = Vec::new();
    for project in projects {
        let Some(manifest) = &project.manifest else {
            continue;
        };
        let listed = config::list(project, manifest);
        for file in listed.files {
            if file.format != ConfigFormat::Dotenv || !file.exists {
                continue;
            }
            let per_client = listed
                .entries
                .get(file.entry as usize)
                .is_some_and(|e| e.can_add_client);
            let path = Path::new(&project.dir).join(&file.id);
            let path = std::fs::canonicalize(&path).unwrap_or(path);
            if out.iter().any(|f| f.path == path) {
                continue;
            }
            out.push(SourceFile {
                path,
                client: if per_client { file.client } else { None },
            });
        }
    }
    out
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportSource {
    pub id: String,
    /// The file, with the home folder as `~`.
    pub label: String,
    /// The client it's for as the file spells it; `None` for shared settings.
    pub client: Option<String>,
    pub keys: u32,
}

/// One side of a key: a value and every file that has it.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportOption {
    /// What the user picks it by: a source's id, or `devspace`.
    pub id: String,
    /// The files with this value (and "DevSpace's clients" for its own).
    pub from: Vec<String>,
    /// The value, when it isn't a secret.
    pub value: Option<String>,
    /// For a secret: `••••` and its last four characters when it's long enough.
    pub hint: Option<String>,
    pub empty: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum KeyState {
    /// Not in DevSpace's clients yet, and every file agrees: it's added.
    New,
    /// DevSpace's clients already hold this value: nothing changes.
    Same,
    /// The files disagree, with each other or with DevSpace's clients: pick one.
    Conflict,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportKey {
    pub key: String,
    pub secret: bool,
    pub state: KeyState,
    pub options: Vec<ImportOption>,
    /// The side taken unless the user picks another: DevSpace's own value
    /// for a conflict, when there is one; `None` means the user must pick.
    pub default_pick: Option<String>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportTarget {
    /// The repo's name as it would be saved; `None` for the plain files
    /// (logins, and what new clients share).
    pub name: Option<String>,
    /// Already in DevSpace's clients. Left alone unless the user includes it.
    pub exists: bool,
    /// The client the repo is in, or would go into.
    pub client: Option<String>,
    /// Importing it makes that client.
    pub new_client: bool,
    /// Every spelling the files use, e.g. `Chill_FE_CMS` and `CHILL_FE_CMS`.
    pub spellings: Vec<String>,
    /// The source ids it's made from.
    pub sources: Vec<String>,
    pub keys: Vec<ImportKey>,
    /// Why it can't be imported (a name DevSpace can't use), if it can't.
    pub problem: Option<String>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportPlan {
    /// Changes when any file read changes, so an import applies what was shown.
    pub version: String,
    pub sources: Vec<ImportSource>,
    pub targets: Vec<ImportTarget>,
}

/// What the user chose for one repo (or the plain files): the side they
/// picked for keys, by option id.
#[derive(Debug, Clone, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportChoice {
    pub name: Option<String>,
    #[serde(default)]
    pub picks: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportResult {
    /// Repos added.
    pub created: Vec<String>,
    /// Repos already in DevSpace that changed.
    pub updated: Vec<String>,
    /// Clients made for new repos.
    pub clients: Vec<String>,
    /// Whether `logins.env` changed.
    pub logins: bool,
}

// ---- working it out ----

struct Read {
    id: String,
    label: String,
    client: Option<String>,
    /// Each key's last value, in the order keys first appear.
    values: Vec<(String, String)>,
}

struct Side {
    id: String,
    from: Vec<String>,
    value: String,
}

struct KeyData {
    key: String,
    sides: Vec<Side>,
    store: Option<String>,
    state: KeyState,
    default_pick: Option<String>,
}

struct TargetData {
    name: Option<String>,
    exists: bool,
    client: Option<String>,
    new_client: bool,
    spellings: Vec<String>,
    sources: Vec<String>,
    keys: Vec<KeyData>,
    problem: Option<String>,
}

fn read_sources(files: &[SourceFile]) -> ClientsResult<Vec<Read>> {
    let mut out = Vec::new();
    for (i, f) in files.iter().enumerate() {
        let text = std::fs::read_to_string(&f.path)?;
        let mut values: Vec<(String, String)> = Vec::new();
        for v in envfile::parse(&text).vars() {
            match values.iter_mut().find(|(k, _)| k == v.key) {
                Some(slot) => slot.1 = v.value.to_string(),
                None => values.push((v.key.to_string(), v.value.to_string())),
            }
        }
        out.push(Read {
            id: format!("s{i}"),
            label: tilde(&f.path),
            client: f.client.clone(),
            values,
        });
    }
    Ok(out)
}

fn fingerprint(files: &[SourceFile], store: &Store) -> String {
    let mut h = DefaultHasher::new();
    for f in files {
        f.path.hash(&mut h);
        config::version(&f.path).hash(&mut h);
    }
    store.fingerprint_into(&mut h);
    format!("{:016x}", h.finish())
}

/// Known keys in their groups' order, then the rest as they first appear.
fn order_keys(keys: &mut [String]) {
    let rank = |k: &str| {
        GROUPS
            .iter()
            .flat_map(|(_, _, keys)| keys.iter())
            .position(|(known, _)| *known == k)
            .unwrap_or(usize::MAX)
    };
    keys.sort_by_key(|k| rank(k));
}

fn work_out(
    store: &Store,
    files: &[SourceFile],
) -> ClientsResult<(String, Vec<Read>, Vec<TargetData>)> {
    if store.grouping_needed() {
        return Err(ClientsError::Invalid(
            "Group your repos into clients first: DevSpace's clients are still in the old flat layout."
                .into(),
        ));
    }
    let version = fingerprint(files, store);
    let reads = read_sources(files)?;

    // Group the files: the plain ones first, then repos by name ignoring case.
    let mut groups: Vec<(Option<String>, Vec<usize>)> = Vec::new();
    for (i, r) in reads.iter().enumerate() {
        let key = r.client.as_ref().map(|c| c.to_lowercase());
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, list)) => list.push(i),
            None => groups.push((key, vec![i])),
        }
    }
    groups.sort_by(|a, b| a.0.is_some().cmp(&b.0.is_some()).then(a.0.cmp(&b.0)));

    // New clients' spellings, the first suggestion of each winning.
    let mut new_clients: Vec<String> = Vec::new();
    let mut targets = Vec::new();
    for (key, members) in groups {
        let mut spellings: Vec<String> = Vec::new();
        for &i in &members {
            if let Some(c) = &reads[i].client
                && !spellings.contains(c)
            {
                spellings.push(c.clone());
            }
        }
        let in_store = match &key {
            None => None,
            Some(k) => store.find_repo(k),
        };
        let name = key.as_ref().map(|_| match &in_store {
            Some(entry) => entry.name.clone(),
            None => {
                // The spelling most files use, the first on a tie.
                let count = |s: &String| {
                    members
                        .iter()
                        .filter(|&&i| reads[i].client.as_ref() == Some(s))
                        .count()
                };
                spellings
                    .iter()
                    .fold(None::<&String>, |best, s| match best {
                        Some(b) if count(b) >= count(s) => Some(b),
                        _ => Some(s),
                    })
                    .cloned()
                    .unwrap_or_default()
            }
        });
        let exists = match &key {
            None => super::is_regular_file(&store.logins_path()),
            Some(_) => in_store.is_some(),
        };
        let problem = name
            .as_deref()
            .filter(|n| !valid_name(n))
            .map(|n| format!("`{n}` can't be a repo's name in DevSpace: rename the file first."));
        let (client, new_client) = match (&name, &in_store) {
            (None, _) => (None, false),
            (Some(_), Some(entry)) => (entry.client.clone(), false),
            (Some(n), None) => {
                let suggested = suggest_client(n);
                match store.find_client(&suggested) {
                    Some(found) => (Some(found), false),
                    None => {
                        let spelt = match new_clients
                            .iter()
                            .find(|c| c.eq_ignore_ascii_case(&suggested))
                        {
                            Some(c) => c.clone(),
                            None => {
                                if problem.is_none() {
                                    new_clients.push(suggested.clone());
                                }
                                suggested
                            }
                        };
                        (Some(spelt), true)
                    }
                }
            }
        };
        let store_values = match (&key, &in_store) {
            (None, _) => values_of(&Store::read_file(&store.logins_path())?),
            (Some(_), Some(entry)) => store
                .values(&entry.name)?
                .map(|(_, v)| v)
                .unwrap_or_default(),
            (Some(_), None) => BTreeMap::new(),
        };

        let mut keys: Vec<String> = Vec::new();
        for &i in &members {
            for (k, _) in &reads[i].values {
                if !keys.contains(k) {
                    keys.push(k.clone());
                }
            }
        }
        if !exists {
            order_keys(&mut keys);
        }

        let mut key_data = Vec::new();
        for k in keys {
            let store_value = store_values.get(&k).cloned();
            let mut sides: Vec<Side> = Vec::new();
            if let Some(v) = store_value.as_ref().filter(|v| !v.is_empty()) {
                sides.push(Side {
                    id: DEVSPACE.into(),
                    from: vec!["DevSpace's clients".into()],
                    value: v.clone(),
                });
            }
            let mut first_empty: Option<&Read> = None;
            for &i in &members {
                let r = &reads[i];
                let Some((_, v)) = r.values.iter().find(|(key, _)| *key == k) else {
                    continue;
                };
                if v.is_empty() {
                    first_empty.get_or_insert(r);
                    continue;
                }
                match sides.iter_mut().find(|s| s.value == *v) {
                    Some(s) => s.from.push(r.label.clone()),
                    None => sides.push(Side {
                        id: r.id.clone(),
                        from: vec![r.label.clone()],
                        value: v.clone(),
                    }),
                }
            }
            let (state, default_pick) = match sides.len() {
                0 => match (&store_value, first_empty) {
                    (Some(_), _) | (None, None) => (KeyState::Same, None),
                    (None, Some(r)) => {
                        sides.push(Side {
                            id: r.id.clone(),
                            from: vec![r.label.clone()],
                            value: String::new(),
                        });
                        (KeyState::New, Some(r.id.clone()))
                    }
                },
                1 if sides[0].id == DEVSPACE => (KeyState::Same, Some(DEVSPACE.into())),
                1 => (KeyState::New, Some(sides[0].id.clone())),
                _ => {
                    let default = sides
                        .iter()
                        .find(|s| s.id == DEVSPACE)
                        .map(|s| s.id.clone());
                    (KeyState::Conflict, default)
                }
            };
            key_data.push(KeyData {
                key: k,
                sides,
                store: store_value,
                state,
                default_pick,
            });
        }

        targets.push(TargetData {
            name,
            exists,
            client,
            new_client,
            spellings,
            sources: members.iter().map(|&i| reads[i].id.clone()).collect(),
            keys: key_data,
            problem,
        });
    }
    Ok((version, reads, targets))
}

/// What importing would do, for the user to check and pick from.
pub fn plan(store: &Store, files: &[SourceFile]) -> ClientsResult<ImportPlan> {
    let (version, reads, targets) = work_out(store, files)?;
    Ok(ImportPlan {
        version,
        sources: reads
            .iter()
            .map(|r| ImportSource {
                id: r.id.clone(),
                label: r.label.clone(),
                client: r.client.clone(),
                keys: r.values.len() as u32,
            })
            .collect(),
        targets: targets
            .into_iter()
            .map(|t| ImportTarget {
                keys: t
                    .keys
                    .into_iter()
                    .map(|k| {
                        let secret = k.sides.iter().any(|s| is_secret(&k.key, &s.value))
                            || is_secret(&k.key, "");
                        ImportKey {
                            options: k
                                .sides
                                .into_iter()
                                .map(|s| ImportOption {
                                    id: s.id,
                                    from: s.from,
                                    value: (!secret).then(|| s.value.clone()),
                                    hint: if secret { secret_hint(&s.value) } else { None },
                                    empty: s.value.is_empty(),
                                })
                                .collect(),
                            key: k.key,
                            secret,
                            state: k.state,
                            default_pick: k.default_pick,
                        }
                    })
                    .collect(),
                name: t.name,
                exists: t.exists,
                client: t.client,
                new_client: t.new_client,
                spellings: t.spellings,
                sources: t.sources,
                problem: t.problem,
            })
            .collect(),
    })
}

/// The values a target takes: each key's picked side, where it differs
/// from what DevSpace already holds.
fn picked(
    target: &TargetData,
    choice: &ImportChoice,
    label_of: &dyn Fn(&str) -> String,
) -> ClientsResult<Vec<(String, String, String)>> {
    let who = target.name.as_deref().unwrap_or("the plain files");
    let mut out = Vec::new();
    for k in &target.keys {
        let pick = match k.state {
            KeyState::Same => continue,
            KeyState::New => k.default_pick.clone(),
            KeyState::Conflict => choice
                .picks
                .get(&k.key)
                .cloned()
                .or_else(|| k.default_pick.clone()),
        };
        let pick = pick.ok_or_else(|| {
            ClientsError::Invalid(format!("Pick a value for {} in {who}.", k.key))
        })?;
        let side = k.sides.iter().find(|s| s.id == pick).ok_or_else(|| {
            ClientsError::Invalid(format!(
                "That choice for {} in {who} isn't one of its values.",
                k.key
            ))
        })?;
        if k.store.as_deref() == Some(side.value.as_str()) {
            continue;
        }
        out.push((k.key.clone(), side.value.clone(), label_of(&side.id)));
    }
    Ok(out)
}

fn set_checked(
    file: &mut envfile::EnvFile,
    key: &str,
    value: &str,
    label: &str,
) -> ClientsResult<()> {
    file.set(key, value).map_err(|_| {
        ClientsError::Invalid(format!(
            "{key} from {label} can't be imported: it has a single quote or a line break."
        ))
    })
}

/// Imports the chosen repos (and the plain files, when chosen), if no file
/// changed since `version_seen`. Every value is checked before anything is
/// written, so a refused value leaves DevSpace's clients as they were.
pub fn apply(
    store: &Store,
    files: &[SourceFile],
    version_seen: &str,
    choices: &[ImportChoice],
) -> ClientsResult<ImportResult> {
    let (version, reads, targets) = work_out(store, files)?;
    if version != version_seen {
        return Err(ClientsError::Conflict(
            "A file being imported (or one of DevSpace's clients)".into(),
        ));
    }
    let label_of = |id: &str| {
        reads
            .iter()
            .find(|r| r.id == id)
            .map(|r| r.label.clone())
            .unwrap_or_else(|| "DevSpace's clients".into())
    };
    let find = |choice: &ImportChoice| -> ClientsResult<&TargetData> {
        let target = targets
            .iter()
            .find(|t| match (&t.name, &choice.name) {
                (None, None) => true,
                (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
                _ => false,
            })
            .ok_or_else(|| {
                ClientsError::NotFound(choice.name.clone().unwrap_or_else(|| "plain files".into()))
            })?;
        if let Some(p) = &target.problem {
            return Err(ClientsError::Invalid(p.clone()));
        }
        Ok(target)
    };

    // Everything is worked out in memory first: the logins, then the
    // clients new repos need, then the repos.
    let mut logins = Store::read_file(&store.logins_path())?;
    let mut logins_changed = false;
    let mut extras: Vec<(String, String, String)> = Vec::new();
    for choice in choices.iter().filter(|c| c.name.is_none()) {
        let target = find(choice)?;
        for (k, v, label) in picked(target, choice, &label_of)? {
            if LOGIN_KEYS.contains(&k.as_str()) {
                set_checked(&mut logins, &k, &v, &label)?;
                logins_changed = true;
            } else if !v.is_empty() {
                extras.push((k, v, label));
            }
        }
    }
    let mut logins_after = BTreeMap::new();
    overlay(&mut logins_after, values_of(&logins));

    let mut new_clients: Vec<(String, envfile::EnvFile)> = Vec::new();
    let mut repo_writes: Vec<(String, Option<PathBuf>, Option<String>, envfile::EnvFile)> =
        Vec::new();
    for choice in choices.iter().filter(|c| c.name.is_some()) {
        let target = find(choice)?;
        let Some(name) = &target.name else {
            continue;
        };
        let values = picked(target, choice, &label_of)?;
        if target.exists {
            let entry = store
                .find_repo(name)
                .ok_or_else(|| ClientsError::NotFound(format!("{name} repo")))?;
            let mut file = Store::read_file(&entry.path)?;
            for (k, v, label) in &values {
                set_checked(&mut file, k, v, label)?;
            }
            if !values.is_empty() {
                repo_writes.push((name.clone(), Some(entry.path), None, file));
            }
            continue;
        }
        let client = target
            .client
            .clone()
            .unwrap_or_else(|| suggest_client(name));
        // What the new repo gets from its client and the logins.
        let client_file = if target.new_client {
            match new_clients.iter().find(|(c, _)| *c == client) {
                Some((_, f)) => f.clone(),
                None => {
                    let mut f = envfile::parse(&template(CLIENT_GROUPS));
                    for (k, v, label) in &extras {
                        if logins_after.get(k) != Some(v) {
                            set_checked(&mut f, k, v, label)?;
                        }
                    }
                    new_clients.push((client.clone(), f.clone()));
                    f
                }
            }
        } else {
            Store::read_file(&store.client_file(&client))?
        };
        let mut inherited = logins_after.clone();
        overlay(&mut inherited, values_of(&client_file));
        let mut file = envfile::parse(&template(REPO_GROUPS));
        for (k, v, label) in &values {
            if !v.is_empty() && inherited.get(k) == Some(v) {
                continue;
            }
            set_checked(&mut file, k, v, label)?;
        }
        repo_writes.push((name.clone(), None, Some(client), file));
    }

    let mut result = ImportResult {
        created: Vec::new(),
        updated: Vec::new(),
        clients: Vec::new(),
        logins: false,
    };
    if logins_changed {
        store.ensure_dir()?;
        envfile::write_atomic(&store.logins_path(), &logins.render(), 0o600)?;
        result.logins = true;
    }
    for (name, file) in &new_clients {
        store.create_client_with(name, &file.render())?;
        result.clients.push(name.clone());
    }
    for (name, path, client, file) in repo_writes {
        match (path, client) {
            (Some(path), _) => {
                envfile::write_atomic(&path, &file.render(), 0o600)?;
                result.updated.push(name);
            }
            (None, Some(client)) => {
                store.create_repo_with(&client, &name, &file.render())?;
                result.created.push(name);
            }
            (None, None) => {}
        }
    }
    Ok(result)
}
