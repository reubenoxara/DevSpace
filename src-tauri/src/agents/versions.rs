//! Versions of an agent: everything that decides how it behaves (its own
//! files, the shared skills it gets, the library tools it ticks and the
//! commits its plugins are pinned to), hashed, with a snapshot kept in DevSpace's data folder
//! (`agent-versions/<agent>/<hash>/`). Every save and every run makes one if
//! it's new, and each run keeps the hash it ran as `version.txt` in its run
//! folder, so results can be compared version by version.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use specta::Type;

use super::Found;

/// The file in a run's folder naming the version it ran.
pub const RUN_VERSION: &str = "version.txt";

/// One version, as the Agent tab lists it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Version {
    /// 12 hex characters.
    pub hash: String,
    /// When it was first seen, as an ISO time.
    pub created_at: String,
    /// What it holds, by path: `agent.json`, `tools/routes.sh`, `plugins.lock`…
    pub files: Vec<String>,
}

/// One file of a version.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct VersionFile {
    pub path: String,
    pub text: String,
}

/// FNV-1a, 64 bits: stable across Rust versions and machines, unlike the
/// standard hasher.
fn fnv(bytes: impl IntoIterator<Item = u8>, mut h: u64) -> u64 {
    for b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    h
}

fn md_files(dir: &Path, sub: &str) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir.join(sub)) else {
        return Vec::new();
    };
    let mut files: Vec<String> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| e.file_name().to_str().map(|n| format!("{sub}/{n}")))
        .filter(|p| p.ends_with(".md"))
        .collect();
    files.sort();
    files
}

/// What decides how the agent behaves, by path, in a fixed order.
pub fn contents(agent: &Found, root: &Path) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let read = |p: &Path| fs::read_to_string(p).unwrap_or_default();
    for rel in ["agent.json", "SKILL.md"] {
        out.push((rel.to_string(), read(&agent.dir.join(rel))));
    }
    for sub in ["subagents", "skills"] {
        for rel in md_files(&agent.dir, sub) {
            let text = read(&agent.dir.join(&rel));
            out.push((rel, text));
        }
    }
    // The shared skills its runs get: those it has none of its own of.
    for rel in md_files(root, super::SHARED_SKILLS_DIR) {
        let name = rel.rsplit('/').next().unwrap_or_default();
        let stem = name.trim_end_matches(".md");
        if super::is_slug(stem)
            && stem != agent.id
            && !agent.dir.join("skills").join(name).is_file()
        {
            let text = read(&root.join(&rel));
            out.push((format!("shared-{rel}"), text));
        }
    }
    let mut tools = agent.def.tools.clone();
    tools.sort();
    for file in tools {
        if super::tools::is_tool_file(&file) {
            let text = read(&root.join(super::tools::TOOLS_DIR).join(&file));
            out.push((format!("tools/{file}"), text));
        }
    }
    if !agent.def.plugins.is_empty() {
        let pins = super::plugins::read_pins(root).unwrap_or_default();
        let mut lines: Vec<String> = agent
            .def
            .plugins
            .iter()
            .map(|u| {
                let pin = pins.iter().find(|p| p.name == u.name);
                format!(
                    "{} {} {}{}",
                    u.name,
                    pin.map(|p| p.repo.as_str()).unwrap_or("?"),
                    pin.map(|p| p.commit.as_str()).unwrap_or("?"),
                    u.only
                        .as_ref()
                        .map(|o| format!(" only {}", o.join(",")))
                        .unwrap_or_default()
                )
            })
            .collect();
        lines.sort();
        out.push(("plugins.lock".into(), lines.join("\n") + "\n"));
    }
    out
}

/// The version's hash: 12 hex characters of FNV-1a over every path and text.
pub fn hash(contents: &[(String, String)]) -> String {
    let mut h = 0xcbf2_9ce4_8422_2325;
    for (path, text) in contents {
        h = fnv(path.bytes(), h);
        h = fnv([0u8], h);
        h = fnv(text.bytes(), h);
        h = fnv([0u8], h);
    }
    format!("{h:016x}")[..12].to_string()
}

fn now_iso() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    crate::agents::connect::iso_utc(secs)
}

fn agent_store(store: &Path, agent_id: &str) -> PathBuf {
    store.join(agent_id)
}

/// Keeps the agent as it is now as a version, if it's new, and returns its
/// hash.
pub fn snapshot(store: &Path, agent: &Found, root: &Path) -> Result<String, String> {
    let files = contents(agent, root);
    let h = hash(&files);
    let dir = agent_store(store, &agent.id).join(&h);
    if dir.join("version.json").is_file() {
        return Ok(h);
    }
    let io = |e: std::io::Error| e.to_string();
    let tmp = agent_store(store, &agent.id).join(format!(".{h}.part"));
    let _ = fs::remove_dir_all(&tmp);
    for (rel, text) in &files {
        let path = tmp.join(rel);
        fs::create_dir_all(path.parent().unwrap_or(&tmp)).map_err(io)?;
        fs::write(&path, text).map_err(io)?;
    }
    let meta = Version {
        hash: h.clone(),
        created_at: now_iso(),
        files: files.iter().map(|(p, _)| p.clone()).collect(),
    };
    fs::create_dir_all(&tmp).map_err(io)?;
    fs::write(
        tmp.join("version.json"),
        serde_json::to_string_pretty(&meta).unwrap_or_default(),
    )
    .map_err(io)?;
    match fs::rename(&tmp, &dir) {
        // Another run made it at the same moment: theirs is the same.
        Err(_) if dir.join("version.json").is_file() => {
            let _ = fs::remove_dir_all(&tmp);
            Ok(h)
        }
        r => r.map(|_| h).map_err(io),
    }
}

/// The agent's versions, newest first.
pub fn list(store: &Path, agent_id: &str) -> Vec<Version> {
    let Ok(entries) = fs::read_dir(agent_store(store, agent_id)) else {
        return Vec::new();
    };
    let mut versions: Vec<Version> = entries
        .flatten()
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .filter_map(|e| fs::read_to_string(e.path().join("version.json")).ok())
        .filter_map(|t| serde_json::from_str(&t).ok())
        .collect();
    versions.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(a.hash.cmp(&b.hash)));
    versions
}

fn is_hash(h: &str) -> bool {
    h.len() == 12 && h.chars().all(|c| c.is_ascii_hexdigit())
}

/// A version's files, for a diff or a restore.
pub fn files(store: &Path, agent_id: &str, h: &str) -> Result<Vec<VersionFile>, String> {
    if !is_hash(h) || !super::is_slug(agent_id) {
        return Err(format!("`{h}` isn't a version."));
    }
    let dir = agent_store(store, agent_id).join(h);
    let meta: Version = fs::read_to_string(dir.join("version.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .ok_or_else(|| format!("No version {h} of {agent_id}."))?;
    Ok(meta
        .files
        .iter()
        .filter(|p| !p.contains(".."))
        .map(|p| VersionFile {
            path: p.clone(),
            text: fs::read_to_string(dir.join(p)).unwrap_or_default(),
        })
        .collect())
}

/// The version a run ran, if it kept one.
pub fn of_run(run_dir: &Path) -> Option<String> {
    let text = fs::read_to_string(run_dir.join(RUN_VERSION)).ok()?;
    let h = text.trim();
    is_hash(h).then(|| h.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(dir: &Path, json: &str) -> Found {
        fs::create_dir_all(dir.join("subagents")).unwrap();
        fs::write(dir.join("agent.json"), json).unwrap();
        fs::write(dir.join("SKILL.md"), "Find the cause.\n").unwrap();
        fs::write(dir.join("subagents/checker.md"), "Check.\n").unwrap();
        Found {
            id: dir.file_name().unwrap().to_string_lossy().into_owned(),
            dir: dir.to_path_buf(),
            def: serde_json::from_str(json).unwrap(),
        }
    }

    #[test]
    fn a_version_covers_files_tools_and_plugin_pins() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("agents");
        fs::create_dir_all(root.join("tools")).unwrap();
        fs::write(root.join("tools/routes.sh"), "#!/bin/sh\necho one\n").unwrap();
        let a = agent(
            &root.join("triage"),
            r#"{"name":"T","tools":["routes.sh"]}"#,
        );
        let store = tmp.path().join("versions");

        let first = snapshot(&store, &a, &root).unwrap();
        assert_eq!(first.len(), 12);
        assert_eq!(snapshot(&store, &a, &root).unwrap(), first, "unchanged");

        // A tool the agent ticks changing is a new version.
        fs::write(root.join("tools/routes.sh"), "#!/bin/sh\necho two\n").unwrap();
        let second = snapshot(&store, &a, &root).unwrap();
        assert_ne!(second, first);

        // So is a shared skill it gets changing; a README beside them isn't one.
        fs::create_dir_all(root.join("skills")).unwrap();
        fs::write(root.join("skills/README.md"), "how to").unwrap();
        assert_eq!(snapshot(&store, &a, &root).unwrap(), second);
        fs::write(root.join("skills/tone.md"), "short\n").unwrap();
        let third = snapshot(&store, &a, &root).unwrap();
        assert_ne!(third, second);
        assert!(
            files(&store, "triage", &third)
                .unwrap()
                .iter()
                .any(|f| f.path == "shared-skills/tone.md")
        );
        fs::remove_dir_all(root.join("skills")).unwrap();

        let all = list(&store, "triage");
        assert_eq!(all.len(), 3);
        let old = files(&store, "triage", &first).unwrap();
        let tool = old.iter().find(|f| f.path == "tools/routes.sh").unwrap();
        assert!(tool.text.contains("echo one"));
        assert!(old.iter().any(|f| f.path == "subagents/checker.md"));
        assert!(files(&store, "triage", "../../etc").is_err());
    }

    #[test]
    fn reads_the_version_a_run_kept() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(of_run(tmp.path()), None);
        fs::write(tmp.path().join(RUN_VERSION), "0123456789ab\n").unwrap();
        assert_eq!(of_run(tmp.path()).as_deref(), Some("0123456789ab"));
        fs::write(tmp.path().join(RUN_VERSION), "nope").unwrap();
        assert_eq!(of_run(tmp.path()), None);
    }

    #[test]
    fn the_hash_follows_every_path_and_byte() {
        let c = |p: &str, t: &str| vec![(p.to_string(), t.to_string())];
        assert_eq!(hash(&c("agent.json", "{}")), hash(&c("agent.json", "{}")));
        assert_ne!(hash(&c("agent.json", "{}")), hash(&c("SKILL.md", "{}")));
        assert_ne!(hash(&c("a", "bc")), hash(&c("ab", "c")));
    }
}
