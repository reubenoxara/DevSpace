//! Finding manifests in workspace folders and loading them.
//!
//! A manifest is a file named `devspace.json` (beside the tool it describes) or
//! `<name>.devspace.json` (usually kept together in one folder, with `root`
//! pointing at each tool).
//!
//! Each workspace folder is searched up to `MAX_DEPTH` folders deep, without
//! following symlinks, skipping hidden folders, `SKIP_DIRS` and any folder
//! a manifest marks `private` ([`find_manifests`]).

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;
use specta::Type;

use super::types::{DefaultValue, Manifest, ParamType, Scalar};
use super::validate;
use crate::paths::{home_dir, tilde};
use crate::workspaces::Workspace;

pub const MANIFEST_FILE: &str = "devspace.json";
const MANIFEST_SUFFIX: &str = ".devspace.json";

pub fn is_manifest_name(name: &str) -> bool {
    name == MANIFEST_FILE || (name.ends_with(MANIFEST_SUFFIX) && name.len() > MANIFEST_SUFFIX.len())
}

/// Folders never descended into. Hidden folders (`.git`, `.claude`…) are skipped too.
const SKIP_DIRS: &[&str] = &["node_modules", "worktrees", "target", "dist", "build"];

/// How many folders below a workspace a manifest may be, e.g.
/// `~/Workspace/oxara` → `Agents/jira-pickup/devspace.json` is 2.
const MAX_DEPTH: usize = 4;

const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;

/// One manifest file as the UI sees it. `errors` is empty when every tool in it
/// can be run; otherwise the project is listed with the errors and no tools.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    /// The manifest's id, or its path when it couldn't be parsed.
    pub id: String,
    pub name: String,
    pub manifest_path: String,
    /// `manifest_path` with the home folder shown as `~`.
    pub display_manifest_path: String,
    /// The tool folder: the manifest's `root`, or the folder the manifest is in.
    pub dir: String,
    /// `dir` with the home folder shown as `~`.
    pub display_dir: String,
    pub workspace_id: u32,
    pub manifest: Option<Manifest>,
    pub errors: Vec<String>,
    /// Runner agents that can't be run as they are (a broken `agent.json`,
    /// no `SKILL.md`), without making the project's other agents unusable.
    pub agent_problems: Vec<crate::agents::AgentProblem>,
    /// Runner agents that are variants of another, by id: the original's id.
    pub agent_variants: std::collections::BTreeMap<String, String>,
    /// Names matched by the manifest's `clients` globs (and, for runner
    /// agents, the repos in DevSpace's clients).
    pub clients: Vec<String>,
    /// `clients` as a picker shows them: each repo in DevSpace's clients with
    /// its client as its group, the rest without one. Same order as `clients`.
    pub client_options: Vec<crate::clients::ClientOption>,
}

/// Every manifest file under `root`, without following symlinks, skipping
/// dependency and hidden folders and any folder a manifest marks `private`.
///
/// Folders are walked a level at a time, and every manifest on a level is read
/// before the next level is listed. So a private folder is never listed as long
/// as the manifest declaring it is shallower than the folder, which holds for a
/// manifest beside its tool and for a `manifests/` folder next to the tools.
pub fn find_manifests(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut private: Vec<PathBuf> = Vec::new();
    // Canonical, so it compares with the canonical private folders.
    let mut level = vec![fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf())];

    for depth in 0..=MAX_DEPTH {
        let mut next = Vec::new();
        for dir in &level {
            if private.iter().any(|p| dir.starts_with(p)) {
                continue;
            }
            let Ok(entries) = fs::read_dir(dir) else {
                continue;
            };
            let mut manifests = Vec::new();
            let mut subdirs = Vec::new();
            for entry in entries.flatten() {
                // file_type() doesn't follow symlinks, so linked folders are skipped.
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if kind.is_file() && is_manifest_name(&name) {
                    manifests.push(entry.path());
                } else if kind.is_dir()
                    && depth < MAX_DEPTH
                    && !name.starts_with('.')
                    && !SKIP_DIRS.contains(&name.as_ref())
                {
                    subdirs.push(entry.path());
                }
            }
            manifests.sort();
            subdirs.sort();
            for manifest in manifests {
                private.extend(private_dirs(&manifest));
                found.push(manifest);
            }
            next.extend(subdirs);
        }
        level = next;
    }
    found
}

/// The tool folder a manifest describes: its `root` (relative to the manifest,
/// `~/…` or absolute), or the manifest's own folder. Resolved through symlinks
/// and `..` when it exists.
pub fn resolve_root(manifest_path: &Path, root: Option<&str>) -> PathBuf {
    let dir = manifest_path.parent().unwrap_or(Path::new("/"));
    let path = match root {
        None => dir.to_path_buf(),
        Some("~") => home_dir(),
        Some(r) => match r.strip_prefix("~/") {
            Some(rest) => home_dir().join(rest),
            None => dir.join(r),
        },
    };
    fs::canonicalize(&path).unwrap_or(path)
}

/// The `private` folders a manifest declares, read leniently so even a manifest
/// with other errors keeps its private folders out of the scan.
fn private_dirs(manifest: &Path) -> Vec<PathBuf> {
    let value: serde_json::Value = fs::read_to_string(manifest)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    let root = resolve_root(manifest, value["root"].as_str());
    value["private"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str())
        .filter(|p| !p.is_empty() && !p.starts_with('/') && !p.contains(".."))
        .map(|p| root.join(p))
        .collect()
}

pub fn load_project(manifest_path: &Path, workspace_id: u32) -> Project {
    let mut errors = Vec::new();
    let mut agent_problems = Vec::new();
    let mut agent_variants = std::collections::BTreeMap::new();

    let manifest = match read_manifest(manifest_path) {
        Ok(text) => match validate::parse(&text) {
            Ok(mut m) => {
                // Runner agents become tools before validation checks them.
                if m.agents.is_some() {
                    let root = resolve_root(manifest_path, m.root.as_deref());
                    let exe = std::env::current_exe().unwrap_or_default();
                    (agent_problems, agent_variants) =
                        crate::agents::add_tools(&mut m, &root, manifest_path, &exe);
                }
                errors.extend(validate::validate(&m));
                Some(m)
            }
            Err(err) => {
                errors.push(err);
                None
            }
        },
        Err(err) => {
            errors.push(err);
            None
        }
    };

    let root = resolve_root(
        manifest_path,
        manifest.as_ref().and_then(|m| m.root.as_deref()),
    );
    let mut clients = Vec::new();
    let mut client_options: Vec<crate::clients::ClientOption> = Vec::new();
    if let Some(m) = &manifest {
        if root.is_dir() {
            errors.extend(validate::check_files(m, &root));
            clients = validate::resolve_clients(m, &root);
            // Runner agents read DevSpace's clients first, and a script that
            // takes values from them (`envFromClients`) reads its repo's, so
            // their pickers offer those too, each name once whatever its
            // case, under the client each repo belongs to.
            let reads_store =
                m.agents.is_some() || m.tools.iter().any(|t| !t.env_from_clients.is_empty());
            let store = if reads_store {
                crate::clients::Store::user().options()
            } else {
                Vec::new()
            };
            for option in &store {
                if !clients.iter().any(|c| c.eq_ignore_ascii_case(&option.name)) {
                    clients.push(option.name.clone());
                }
            }
            if reads_store {
                clients.sort_by_key(|c| c.to_lowercase());
            }
            client_options = clients
                .iter()
                .map(|name| crate::clients::ClientOption {
                    name: name.clone(),
                    group: store
                        .iter()
                        .find(|o| o.name.eq_ignore_ascii_case(name))
                        .and_then(|o| o.group.clone()),
                })
                .collect();
        } else {
            errors.push(format!(
                "root: folder `{}` not found",
                m.root.as_deref().unwrap_or(".")
            ));
        }
    }

    let mut manifest = manifest;
    if let Some(m) = manifest.as_mut() {
        pick_only_repo(m, &client_options);
    }

    Project {
        id: manifest
            .as_ref()
            .map(|m| m.id.clone())
            .unwrap_or_else(|| manifest_path.display().to_string()),
        name: manifest
            .as_ref()
            .map(|m| m.name.clone())
            .unwrap_or_else(|| fallback_name(manifest_path)),
        manifest_path: manifest_path.display().to_string(),
        display_manifest_path: tilde(manifest_path),
        dir: root.display().to_string(),
        display_dir: tilde(&root),
        workspace_id,
        manifest,
        errors,
        agent_problems,
        agent_variants,
        clients,
        client_options,
    }
}

/// A tool marked `for` clients that leave just one repo picks it: its
/// client param defaults to that repo, unless the manifest gives a default.
fn pick_only_repo(m: &mut Manifest, options: &[crate::clients::ClientOption]) {
    for tool in &mut m.tools {
        let Some(only) = &tool.only else { continue };
        let mut allowed = options
            .iter()
            .filter(|o| only.allows(&o.name, o.group.as_deref()));
        let (Some(one), None) = (allowed.next(), allowed.next()) else {
            continue;
        };
        for p in tool.params.iter_mut().chain(tool.env.iter_mut()) {
            if p.kind == ParamType::Client && p.default.is_none() {
                p.default = Some(DefaultValue::One(Scalar::Text(one.name.clone())));
            }
        }
    }
}

/// `jira-pickup` for `jira-pickup.devspace.json`, the folder name for `devspace.json`.
fn fallback_name(manifest_path: &Path) -> String {
    let file = manifest_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    match file.strip_suffix(MANIFEST_SUFFIX) {
        Some(stem) if !stem.is_empty() => stem.to_string(),
        _ => manifest_path
            .parent()
            .and_then(|d| d.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
    }
}

fn read_manifest(path: &Path) -> Result<String, String> {
    let meta = fs::metadata(path).map_err(|e| format!("couldn't read the file: {e}"))?;
    if meta.len() > MAX_MANIFEST_BYTES {
        return Err("the file is larger than 1 MB".into());
    }
    fs::read_to_string(path).map_err(|e| format!("couldn't read the file: {e}"))
}

/// Loads every manifest in every workspace. A manifest reachable from two
/// workspaces is loaded once; two manifests with the same id both get an error.
pub fn scan_all(workspaces: &[Workspace]) -> Vec<Project> {
    let mut seen = HashSet::new();
    let mut projects = Vec::new();
    for ws in workspaces {
        for path in find_manifests(Path::new(&ws.path)) {
            let path = fs::canonicalize(&path).unwrap_or(path);
            if seen.insert(path.clone()) {
                projects.push(load_project(&path, ws.id));
            }
        }
    }

    let mut by_id: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, p) in projects.iter().enumerate() {
        if p.manifest.is_some() {
            by_id.entry(p.id.clone()).or_default().push(i);
        }
    }
    for (id, indexes) in by_id.into_iter().filter(|(_, v)| v.len() > 1) {
        let paths: Vec<String> = indexes
            .iter()
            .map(|&i| tilde(Path::new(&projects[i].manifest_path)))
            .collect();
        for &i in &indexes {
            let others: Vec<&str> = paths
                .iter()
                .filter(|p| **p != tilde(Path::new(&projects[i].manifest_path)))
                .map(String::as_str)
                .collect();
            projects[i]
                .errors
                .push(format!("id: `{id}` is also used by {}", others.join(", ")));
        }
    }

    projects.sort_by_key(|p| p.name.to_lowercase());
    projects
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tool_for_one_repo_picks_it() {
        let mut m: Manifest = serde_json::from_value(serde_json::json!({
            "id": "p", "name": "P",
            "tools": [
                { "id": "one", "name": "One", "kind": "agent", "command": ["x", "{client}"],
                  "params": [{ "name": "client", "type": "client" }],
                  "for": { "clients": ["chill"] } },
                { "id": "two", "name": "Two", "kind": "agent", "command": ["x", "{client}"],
                  "params": [{ "name": "client", "type": "client" }],
                  "for": { "clients": ["Fortnum"] } },
                { "id": "all", "name": "All", "kind": "agent", "command": ["x", "{client}"],
                  "params": [{ "name": "client", "type": "client" }] }
            ]
        }))
        .unwrap();
        let option = |name: &str, group: &str| crate::clients::ClientOption {
            name: name.into(),
            group: Some(group.into()),
        };
        pick_only_repo(
            &mut m,
            &[
                option("CHILL_FE", "Chill"),
                option("FP_BAU", "Fortnum"),
                option("FP_WEB", "Fortnum"),
            ],
        );
        let default = |i: usize| m.tools[i].params[0].default.clone();
        assert_eq!(
            default(0),
            Some(DefaultValue::One(Scalar::Text("CHILL_FE".into())))
        );
        assert_eq!(default(1), None);
        assert_eq!(default(2), None);
    }

    fn write(root: &Path, rel: &str, content: &str) {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn manifest_json(id: &str) -> String {
        format!(
            r#"{{"id":"{id}","name":"{id}","tools":[{{"id":"run","name":"Run","kind":"script","command":["node"]}}]}}"#
        )
    }

    fn rel(root: &Path, paths: Vec<PathBuf>) -> Vec<String> {
        let root = root.canonicalize().unwrap();
        paths
            .iter()
            .map(|p| p.strip_prefix(&root).unwrap().display().to_string())
            .collect()
    }

    fn workspace(id: u32, path: &Path) -> Workspace {
        Workspace {
            id,
            path: path.display().to_string(),
            display_path: tilde(path),
            added_at: String::new(),
        }
    }

    #[test]
    fn finds_manifests_and_skips_dependency_hidden_and_deep_folders() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(
            root,
            "Workflows/fp-bau/devspace.json",
            &manifest_json("fp-bau"),
        );
        write(
            root,
            "Agents/jira-pickup/devspace.json",
            &manifest_json("pickup"),
        );
        write(
            root,
            "app/node_modules/pkg/devspace.json",
            &manifest_json("dep"),
        );
        write(
            root,
            "Agents/jira-pickup/worktrees/x/devspace.json",
            &manifest_json("wt"),
        );
        write(root, ".hidden/devspace.json", &manifest_json("hidden"));
        write(root, "a/b/c/d/devspace.json", &manifest_json("depth4"));
        write(root, "a/b/c/d/e/devspace.json", &manifest_json("depth5"));

        assert_eq!(
            rel(root, find_manifests(root)),
            [
                "Agents/jira-pickup/devspace.json",
                "Workflows/fp-bau/devspace.json",
                "a/b/c/d/devspace.json",
            ]
        );
    }

    #[test]
    fn skips_private_folders_of_a_manifest() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(
            root,
            "tool/devspace.json",
            r#"{"id":"tool","name":"Tool","tools":[],"private":["accounts","deep/secret"]}"#,
        );
        write(root, "tool/accounts/devspace.json", &manifest_json("leak"));
        write(
            root,
            "tool/deep/secret/devspace.json",
            &manifest_json("leak2"),
        );
        write(root, "tool/deep/open/devspace.json", &manifest_json("open"));

        assert_eq!(
            rel(root, find_manifests(root)),
            ["tool/devspace.json", "tool/deep/open/devspace.json"]
        );
    }

    #[test]
    fn does_not_follow_symlinked_folders() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        write(outside.path(), "devspace.json", &manifest_json("outside"));
        std::os::unix::fs::symlink(outside.path(), dir.path().join("link")).unwrap();

        assert!(find_manifests(dir.path()).is_empty());
    }

    #[test]
    fn lists_broken_manifests_with_their_error() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "broken/devspace.json", "{ not json");

        let projects = scan_all(&[workspace(1, dir.path())]);
        assert_eq!(projects.len(), 1);
        assert_eq!(projects[0].name, "broken");
        assert!(projects[0].manifest.is_none());
        assert!(
            projects[0].errors[0].contains("key must be a string"),
            "{:?}",
            projects[0].errors
        );
    }

    #[test]
    fn flags_duplicate_ids_on_both_manifests() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "one/devspace.json", &manifest_json("same"));
        write(dir.path(), "two/devspace.json", &manifest_json("same"));

        let projects = scan_all(&[workspace(1, dir.path())]);
        assert_eq!(projects.len(), 2);
        for p in &projects {
            assert_eq!(p.errors.len(), 1);
            assert!(
                p.errors[0].starts_with("id: `same` is also used by"),
                "{:?}",
                p.errors
            );
        }
        assert!(projects[0].errors[0].ends_with("two/devspace.json"));
        assert!(projects[1].errors[0].ends_with("one/devspace.json"));
    }

    #[test]
    fn loads_a_manifest_reachable_from_two_workspaces_once() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "inner/tool/devspace.json",
            &manifest_json("tool"),
        );

        let projects = scan_all(&[
            workspace(1, dir.path()),
            workspace(2, &dir.path().join("inner")),
        ]);
        assert_eq!(projects.len(), 1);
        assert_eq!(projects[0].workspace_id, 1);
        assert!(projects[0].errors.is_empty(), "{:?}", projects[0].errors);
    }

    #[test]
    fn recognises_both_manifest_names() {
        assert!(is_manifest_name("devspace.json"));
        assert!(is_manifest_name("jira-pickup.devspace.json"));
        assert!(!is_manifest_name(".devspace.json"));
        assert!(!is_manifest_name("devspace.json.bak"));
    }

    #[test]
    fn central_manifests_resolve_paths_against_their_root() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, "tools/pickup/clients/fp.env", "");
        write(root, "tools/pickup/run.sh", "echo hi");
        std::fs::set_permissions(
            root.join("tools/pickup/run.sh"),
            std::os::unix::fs::PermissionsExt::from_mode(0o755),
        )
        .unwrap();
        write(
            root,
            "manifests/pickup.devspace.json",
            r#"{"id":"pickup","name":"Pickup","root":"../tools/pickup","clients":["clients/*.env"],
                "tools":[{"id":"run","name":"Run","kind":"agent","command":["./run.sh","{client}"],
                          "params":[{"name":"client","type":"client"}]}]}"#,
        );

        let projects = scan_all(&[workspace(1, root)]);
        assert_eq!(projects.len(), 1);
        let p = &projects[0];
        assert!(p.errors.is_empty(), "{:?}", p.errors);
        assert_eq!(
            p.dir,
            root.join("tools/pickup")
                .canonicalize()
                .unwrap()
                .display()
                .to_string()
        );
        assert!(p.manifest_path.ends_with("manifests/pickup.devspace.json"));
        assert_eq!(p.clients, ["fp"]);
    }

    #[test]
    fn runner_agents_pickers_add_devspaces_clients_once_each() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, "tools/pickup/clients/Acme.env", "");
        write(root, "tools/pickup/clients/zeta.env", "");
        write(root, "data/clients/Old/ACME.env", "");
        write(root, "data/clients/Old/beta.env", "");
        // Phase 16's flat files are never offered.
        write(root, "data/clients/shared.env", "");
        write(root, "data/clients/Stray.env", "");
        write(root, "data/clients/Gamma/client.env", "");
        write(root, "data/clients/Gamma/Gamma_Web.env", "");
        write(root, "data/clients/Zeta/ZETA.env", "");
        crate::clients::use_test_store(&root.join("data/clients"));
        write(
            root,
            "manifests/agents.devspace.json",
            r#"{"id":"agents","name":"Agents","root":"../agents","agents":"*/agent.json",
                "clients":["../tools/pickup/clients/*.env"]}"#,
        );
        write(root, "agents/.keep", "");
        write(
            root,
            "manifests/pickup.devspace.json",
            r#"{"id":"pickup","name":"Pickup","root":"../tools/pickup","clients":["clients/*.env"],
                "tools":[{"id":"run","name":"Run","kind":"script","command":["true"]}]}"#,
        );
        let projects = scan_all(&[workspace(1, root)]);
        let clients = |id: &str| {
            projects
                .iter()
                .find(|p| p.id == id)
                .unwrap()
                .clients
                .clone()
        };
        assert_eq!(clients("agents"), ["Acme", "beta", "Gamma_Web", "zeta"]);
        // Pickers show each repo under its client.
        let options = |id: &str| {
            projects
                .iter()
                .find(|p| p.id == id)
                .unwrap()
                .client_options
                .iter()
                .map(|o| (o.name.clone(), o.group.clone()))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            options("agents"),
            [
                ("Acme".to_string(), Some("Old".to_string())),
                ("beta".to_string(), Some("Old".to_string())),
                ("Gamma_Web".to_string(), Some("Gamma".to_string())),
                ("zeta".to_string(), Some("Zeta".to_string())),
            ]
        );
        // Hand-written tools read their own files only.
        assert_eq!(clients("pickup"), ["Acme", "zeta"]);
        assert!(options("pickup").iter().all(|(_, group)| group.is_none()));
    }

    #[test]
    fn reports_a_missing_root() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "manifests/gone.devspace.json",
            r#"{"id":"gone","name":"Gone","root":"../nope",
                "tools":[{"id":"run","name":"Run","kind":"script","command":["./run.sh"]}]}"#,
        );

        let projects = scan_all(&[workspace(1, dir.path())]);
        assert_eq!(projects[0].errors, ["root: folder `../nope` not found"]);
    }

    #[test]
    fn skips_private_folders_of_a_central_manifest() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, "tool/run.sh", "");
        write(
            root,
            "manifests/tool.devspace.json",
            r#"{"id":"tool","name":"Tool","root":"../tool","tools":[],"private":["accounts"]}"#,
        );
        write(root, "tool/accounts/devspace.json", &manifest_json("leak"));
        write(
            root,
            "tool/accounts/x.devspace.json",
            &manifest_json("leak2"),
        );

        assert_eq!(
            rel(root, find_manifests(root)),
            ["manifests/tool.devspace.json"]
        );
    }

    #[test]
    fn names_a_broken_central_manifest_after_its_file() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "manifests/broken.devspace.json", "{");

        let projects = scan_all(&[workspace(1, dir.path())]);
        assert_eq!(projects[0].name, "broken");
    }
}
