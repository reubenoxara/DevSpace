//! Importing clients into DevSpace's clients from the tools' own files, once,
//! from Settings › Clients: every dotenv file the manifests' `configFiles`
//! name (jira-pickup's and code-review's `clients/*.env` and `env`,
//! `Workflows/.env`). Per-client files merge by name ignoring case; plain
//! files (`env`, `.env`) become the shared settings.
//!
//! Where files disagree on a key, the plan shows each side (secrets as hints
//! only) with the files it comes from, and the user picks a side by its id:
//! values never travel to the window and back. A client already in DevSpace's
//! clients is another side, the default, and isn't imported at all unless the
//! user includes it. The tools' files are only read, never changed.

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use specta::Type;

use super::{ClientsError, ClientsResult, GROUPS, Store, is_secret, valid_name};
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
    /// The client's name as it would be saved; `None` for the shared settings.
    pub name: Option<String>,
    /// Already in DevSpace's clients. Left alone unless the user includes it.
    pub exists: bool,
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

/// What the user chose for one client (or the shared settings): the side
/// they picked for keys, by option id.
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
    pub created: Vec<String>,
    pub updated: Vec<String>,
    pub shared: bool,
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
    let mut store_files = store.files();
    store_files.push(store.shared_path());
    for f in store_files {
        f.hash(&mut h);
        config::version(&f).hash(&mut h);
    }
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
    let version = fingerprint(files, store);
    let reads = read_sources(files)?;

    // Group the files: shared first, then clients by name ignoring case.
    let mut groups: Vec<(Option<String>, Vec<usize>)> = Vec::new();
    for (i, r) in reads.iter().enumerate() {
        let key = r.client.as_ref().map(|c| c.to_lowercase());
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, list)) => list.push(i),
            None => groups.push((key, vec![i])),
        }
    }
    groups.sort_by(|a, b| a.0.is_some().cmp(&b.0.is_some()).then(a.0.cmp(&b.0)));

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
            Some(k) => store.find(k),
        };
        let name = key.as_ref().map(|_| {
            in_store.clone().unwrap_or_else(|| {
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
            })
        });
        let exists = match &key {
            None => super::is_regular_file(&store.shared_path()),
            Some(_) => in_store.is_some(),
        };
        let store_values = match (&key, &in_store) {
            (None, _) => store.shared_values()?,
            (Some(_), Some(n)) => super::values_of(&Store::read_file(&store.client_path(n))?),
            (Some(_), None) => BTreeMap::new(),
        };
        let problem = name
            .as_deref()
            .filter(|n| !valid_name(n))
            .map(|n| format!("`{n}` can't be a client's name in DevSpace: rename the file first."));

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
                spellings: t.spellings,
                sources: t.sources,
                problem: t.problem,
            })
            .collect(),
    })
}

/// Imports the chosen clients (and the shared settings, when chosen), if no
/// file changed since `version_seen`. Every value is checked before anything
/// is written, so a refused value leaves DevSpace's clients as they were.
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

    // Everything is worked out in memory first.
    let mut writes: Vec<(Option<String>, bool, envfile::EnvFile)> = Vec::new();
    for choice in choices {
        let target = targets
            .iter()
            .find(|t| match (&t.name, &choice.name) {
                (None, None) => true,
                (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
                _ => false,
            })
            .ok_or_else(|| {
                ClientsError::NotFound(
                    choice
                        .name
                        .clone()
                        .unwrap_or_else(|| "shared settings".into()),
                )
            })?;
        if let Some(p) = &target.problem {
            return Err(ClientsError::Invalid(p.clone()));
        }
        let who = target.name.as_deref().unwrap_or("the shared settings");
        let mut file = match (&target.name, target.exists) {
            (Some(n), true) => Store::read_file(&store.client_path(n))?,
            (None, _) => Store::read_file(&store.shared_path())?,
            (Some(_), false) => envfile::parse(&super::template()),
        };
        let mut changed = !target.exists;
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
            file.set(&k.key, &side.value).map_err(|_| {
                ClientsError::Invalid(format!(
                    "{} from {} can't be imported: it has a single quote or a line break.",
                    k.key,
                    label_of(&side.id)
                ))
            })?;
            changed = true;
        }
        if changed {
            writes.push((target.name.clone(), target.exists, file));
        }
    }

    let mut result = ImportResult {
        created: Vec::new(),
        updated: Vec::new(),
        shared: false,
    };
    for (name, exists, file) in writes {
        match (name, exists) {
            (None, _) => {
                store.ensure_dir()?;
                envfile::write_atomic(&store.shared_path(), &file.render(), 0o600)?;
                result.shared = true;
            }
            (Some(n), true) => {
                envfile::write_atomic(&store.client_path(&n), &file.render(), 0o600)?;
                result.updated.push(n);
            }
            (Some(n), false) => {
                store.create_with(&n, &file.render())?;
                result.created.push(n);
            }
        }
    }
    Ok(result)
}
