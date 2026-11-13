//! A plugin's skills for Claude chat (the Claude app's Chat and claude.ai).
//!
//! Chat doesn't read Claude Code's plugins, and DevSpace never talks to
//! claude.ai, so a plugin switched on **In Claude chat** is exported: each of
//! its skills as a zip of its folder (`chat-skills/<plugin>/<skill>.zip` in
//! DevSpace's data folder), which the user uploads in claude.ai's Settings ›
//! Capabilities › Skills. Sub-agents and commands stay in Claude Code; chat
//! takes skills only.
//!
//! - A copy of each skill's folder is zipped with macOS's `ditto` (real files
//!   only, never a symbolic link), so the zip holds `<skill>/SKILL.md` and the
//!   files beside it.
//! - Skills claude.ai would refuse (no description, a name it doesn't take)
//!   are listed with why, not exported. A missing `name` is filled in from the
//!   folder's name, as Claude Code does.
//! - When the pin moves, the zips are made again for the new commit
//!   (`export.json` says which), and the page says to upload them again.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};
use specta::Type;

use super::plugins::{self, Pin};

/// The setting naming the plugins switched on for chat, each with the commit
/// exported (`{ "agent_skills": "<commit>" }`).
pub const CHAT_KEY: &str = "claudeChatPlugins";

/// The folder in DevSpace's data folder.
pub const EXPORT_DIR: &str = "chat-skills";

/// claude.ai's limits on a skill's front matter.
const MAX_NAME: usize = 64;
const MAX_DESCRIPTION: usize = 1024;

/// One skill of a plugin, as chat would get it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChatSkill {
    pub name: String,
    /// Its zip's file name, when it was exported.
    pub file: Option<String>,
    /// Why claude.ai would refuse it, so it wasn't exported.
    pub problem: Option<String>,
}

/// What was exported for a plugin, kept as `export.json` beside the zips.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChatExport {
    pub commit: String,
    pub skills: Vec<ChatSkill>,
}

/// One library plugin's chat side, for its page.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeChatPlugin {
    pub name: String,
    /// Switched on for chat.
    pub on: bool,
    /// The zips' folder, e.g. `~/Library/Application Support/DevSpace/chat-skills/kit`.
    pub folder: String,
    pub export: Option<ChatExport>,
    /// The last export that failed, e.g. after an update.
    pub error: Option<String>,
}

/// Why claude.ai would refuse a skill with this name and description.
pub fn problem(name: &str, description: Option<&str>) -> Option<String> {
    let valid_name = !name.is_empty()
        && name.len() <= MAX_NAME
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if !valid_name {
        return Some(format!(
            "claude.ai takes names of up to {MAX_NAME} lowercase letters, digits and hyphens."
        ));
    }
    if ["claude", "anthropic"].iter().any(|w| name.contains(w)) {
        return Some("claude.ai refuses names with \"claude\" or \"anthropic\" in them.".into());
    }
    match description.map(str::trim) {
        None | Some("") => Some("It has no description, which claude.ai needs.".into()),
        Some(d) if d.chars().count() > MAX_DESCRIPTION => Some(format!(
            "Its description is longer than claude.ai's {MAX_DESCRIPTION} characters."
        )),
        Some(d) if d.contains('<') && d.contains('>') => {
            Some("claude.ai refuses descriptions with tags in them.".into())
        }
        _ => None,
    }
}

/// `SKILL.md` with a `name` line, taken from the folder, when it has none.
fn with_name(text: &str, name: &str) -> String {
    if plugins::front_matter(text, "name").is_some() {
        return text.to_string();
    }
    match text.strip_prefix("---") {
        Some(rest) if rest.contains("\n---") => format!("---\nname: {name}{rest}"),
        _ => format!("---\nname: {name}\n---\n\n{text}"),
    }
}

/// The zips' folder for a plugin.
pub fn folder(root: &Path, name: &str) -> PathBuf {
    root.join(name)
}

/// Exports `pin`'s skills as zips into `root/<plugin>/`, replacing what was
/// there, and writes `export.json`.
pub fn export(store: &Path, pin: &Pin, root: &Path) -> Result<ChatExport, String> {
    let skills = plugins::skill_folders(store, pin)?;
    let io = |e: std::io::Error| e.to_string();
    let dest = folder(root, &pin.name);
    let staging = root.join(format!(".{}.staging", pin.name));
    let _ = fs::remove_dir_all(&staging);
    let fresh = root.join(format!(".{}.new", pin.name));
    let _ = fs::remove_dir_all(&fresh);
    fs::create_dir_all(&fresh).map_err(io)?;

    let mut out = Vec::new();
    for (folder_name, dir) in &skills {
        let text = fs::read_to_string(dir.join("SKILL.md")).unwrap_or_default();
        let name = plugins::front_matter(&text, "name").unwrap_or_else(|| folder_name.clone());
        let description = plugins::front_matter(&text, "description");
        if let Some(problem) = problem(&name, description.as_deref()) {
            out.push(ChatSkill {
                name,
                file: None,
                problem: Some(problem),
            });
            continue;
        }
        // A clean copy named as the skill, with real files only.
        let copy = staging.join(&name);
        plugins::copy_tree(dir, &copy, 0).map_err(io)?;
        fs::write(copy.join("SKILL.md"), with_name(&text, &name)).map_err(io)?;
        let file = format!("{name}.zip");
        let status = Command::new("/usr/bin/ditto")
            .args(["-c", "-k", "--norsrc", "--keepParent"])
            .arg(&copy)
            .arg(fresh.join(&file))
            .env_clear()
            .status()
            .map_err(|e| format!("Couldn't run ditto: {e}"))?;
        if !status.success() {
            let _ = fs::remove_dir_all(&staging);
            return Err(format!("Couldn't zip {name} ({status})."));
        }
        out.push(ChatSkill {
            name,
            file: Some(file),
            problem: None,
        });
    }
    let _ = fs::remove_dir_all(&staging);
    let export = ChatExport {
        commit: pin.commit.clone(),
        skills: out,
    };
    fs::write(
        fresh.join("export.json"),
        serde_json::to_string_pretty(&export).map_err(|e| e.to_string())?,
    )
    .map_err(io)?;
    let _ = fs::remove_dir_all(&dest);
    fs::rename(&fresh, &dest).map_err(io)?;
    Ok(export)
}

/// What was last exported for a plugin.
pub fn read(root: &Path, name: &str) -> Option<ChatExport> {
    fs::read_to_string(folder(root, name).join("export.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
}

/// Deletes a plugin's zips.
pub fn remove(root: &Path, name: &str) -> std::io::Result<()> {
    let dir = folder(root, name);
    if dir.exists() {
        fs::remove_dir_all(dir)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn pin() -> Pin {
        Pin {
            name: "kit".into(),
            repo: "acme/kit".into(),
            path: ".".into(),
            commit: "7c6715c29548a3b39d4a9545c698ee4fd17a7213".into(),
        }
    }

    fn unzip_list(zip: &Path) -> String {
        let out = Command::new("/usr/bin/unzip")
            .arg("-l")
            .arg(zip)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    #[test]
    fn checks_what_claude_ai_takes() {
        assert_eq!(problem("socratic-tutor", Some("Teaches.")), None);
        assert!(
            problem("Socratic Tutor", Some("x"))
                .unwrap()
                .contains("lowercase")
        );
        assert!(
            problem("git-guardrails-claude-code", Some("x"))
                .unwrap()
                .contains("claude")
        );
        assert!(problem("tdd", None).unwrap().contains("no description"));
        assert!(
            problem("tdd", Some(&"x".repeat(1025)))
                .unwrap()
                .contains("1024")
        );
    }

    #[test]
    fn fills_in_a_missing_name() {
        assert_eq!(
            with_name("---\ndescription: Watch CI.\n---\nBody\n", "babysit"),
            "---\nname: babysit\ndescription: Watch CI.\n---\nBody\n"
        );
        assert_eq!(
            with_name("Just text", "grill"),
            "---\nname: grill\n---\n\nJust text"
        );
        let named = "---\nname: tdd\ndescription: x\n---\n";
        assert_eq!(with_name(named, "other"), named);
    }

    #[test]
    fn exports_each_skill_as_a_zip_without_links_and_lists_the_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let store = tmp.path().join("store");
        let src = plugins::store_dir(&store, &pin());
        write(
            &src.join(".claude-plugin/plugin.json"),
            r#"{"name":"kit","version":"1.0.0"}"#,
        );
        write(
            &src.join("skills/tdd/SKILL.md"),
            "---\nname: tdd\ndescription: Test first.\n---\nWrite a test.\n",
        );
        write(&src.join("skills/tdd/refs/notes.md"), "notes");
        symlink("/etc/hosts", src.join("skills/tdd/hosts")).unwrap();
        write(
            &src.join("skills/babysit/SKILL.md"),
            "---\ndescription: Watch CI.\n---\nWatch.\n",
        );
        write(&src.join("skills/vague/SKILL.md"), "No front matter.");
        write(
            &src.join("agents/reviewer.md"),
            "---\nname: reviewer\n---\n",
        );

        let root = tmp.path().join("chat-skills");
        let export = export(&store, &pin(), &root).unwrap();
        let by = |n: &str| export.skills.iter().find(|s| s.name == n).unwrap().clone();
        assert_eq!(by("tdd").file.as_deref(), Some("tdd.zip"));
        assert_eq!(by("babysit").file.as_deref(), Some("babysit.zip"));
        assert!(by("vague").problem.unwrap().contains("no description"));
        assert_eq!(export.skills.len(), 3);

        let listing = unzip_list(&folder(&root, "kit").join("tdd.zip"));
        assert!(listing.contains("tdd/SKILL.md"), "{listing}");
        assert!(listing.contains("tdd/refs/notes.md"));
        assert!(!listing.contains("hosts"));
        assert!(!folder(&root, "kit").join("reviewer.zip").exists());
        assert_eq!(read(&root, "kit"), Some(export));

        remove(&root, "kit").unwrap();
        assert!(read(&root, "kit").is_none());
        // Nothing left behind but the root.
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
    }

    /// Exports every downloaded plugin in the library into a temporary folder,
    /// printing what each would give chat: `cargo test --manifest-path
    /// src-tauri/Cargo.toml real_chat -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real_chat_exports_of_the_library() {
        let home = std::env::var("HOME").unwrap();
        let store = Path::new(&home).join("Library/Application Support/DevSpace/plugins");
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../agents");
        let tmp = tempfile::tempdir().unwrap();
        for pin in plugins::read_pins(&root).unwrap() {
            if !plugins::store_dir(&store, &pin).is_dir() {
                continue;
            }
            let e = export(&store, &pin, tmp.path()).unwrap();
            let zips = e.skills.iter().filter(|s| s.file.is_some()).count();
            println!("{}: {zips} of {} skills", pin.name, e.skills.len());
            for s in e.skills.iter().filter(|s| s.problem.is_some()) {
                println!("  {}: {}", s.name, s.problem.as_deref().unwrap_or(""));
            }
        }
    }
}
