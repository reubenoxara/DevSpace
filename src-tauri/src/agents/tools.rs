//! Custom tools: a library of scripts beside the agents (`tools/` next to
//! their folders, committed), which agents tick in `agent.json`'s `tools` and
//! run with Bash. For each run, the ticked ones are copied into the run's
//! plugin, made executable and allowed by their exact path (never a broader
//! Bash rule), and the agent's skill gets a list of them. They run inside the
//! sandbox like any command: no secrets, writes only to the worktree, the
//! agent's network only.
//!
//! A tool says what it's for in a comment near the top:
//!
//! ```sh
//! #!/bin/sh
//! # description: Lists the routes the app defines.
//! # usage: [path]
//! ```

use std::fs;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use serde::Serialize;
use specta::Type;

use super::Found;
use super::edit::EditError;

/// The library's folder, beside the agents' folders.
pub const TOOLS_DIR: &str = "tools";

/// The languages a tool may be written in, by extension.
pub const EXTENSIONS: &[&str] = &["sh", "bash", "zsh", "js", "mjs", "cjs", "py", "rb", "pl"];

/// Largest tool DevSpace reads or writes.
const MAX_FILE: u64 = 1024 * 1024;

/// `<slug>.<ext>`, with a known extension.
pub fn is_tool_file(file: &str) -> bool {
    file.rsplit_once('.')
        .is_some_and(|(stem, ext)| super::is_slug(stem) && EXTENSIONS.contains(&ext))
}

/// `description:` and `usage:` from a tool's leading comments.
pub fn header(text: &str) -> (Option<String>, Option<String>) {
    let (mut description, mut usage) = (None, None);
    for line in text.lines().take(20) {
        let line = line
            .trim()
            .trim_start_matches(['#', '/', ';', '*', '-'])
            .trim();
        let value = |key: &str| {
            line.strip_prefix(key)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        description = description.or_else(|| value("description:"));
        usage = usage.or_else(|| value("usage:"));
    }
    (description, usage)
}

/// The library's tools, real files only, by name.
pub fn listed(root: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(root.join(TOOLS_DIR)) else {
        return Vec::new();
    };
    let mut files: Vec<String> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| e.file_name().to_str().map(String::from))
        .filter(|f| is_tool_file(f))
        .collect();
    files.sort();
    files
}

/// One tool in the library, for the Agents page and the Agent tab.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ToolInfo {
    /// `routes.sh`: how agents name it.
    pub file: String,
    pub description: Option<String>,
    pub usage: Option<String>,
    pub text: String,
    /// What a save checks against, as for the Agent tab's files.
    pub version: String,
    /// The agents that tick it.
    pub used_by: Vec<String>,
    /// Why a run would skip it, e.g. no `#!` line.
    pub problem: Option<String>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ToolLibrary {
    /// Where the tools are, e.g. `~/Workspace/oxara/DevSpace/agents/tools`.
    pub display_dir: String,
    pub tools: Vec<ToolInfo>,
}

fn problem(text: &str) -> Option<String> {
    (!text.starts_with("#!")).then(|| {
        "It needs a #! line (e.g. #!/bin/sh) to run: runs skip it until it has one.".to_string()
    })
}

/// The library, with which agents use each tool.
pub fn library(root: &Path, agents: &[Found]) -> Result<ToolLibrary, EditError> {
    let dir = root.join(TOOLS_DIR);
    let mut tools = Vec::new();
    for file in listed(root) {
        let path = dir.join(&file);
        let mut text = String::new();
        fs::File::open(&path)?
            .take(MAX_FILE)
            .read_to_string(&mut text)
            .map_err(|_| EditError::Invalid(format!("{file} isn't text.")))?;
        let (description, usage) = header(&text);
        tools.push(ToolInfo {
            used_by: agents
                .iter()
                .filter(|a| a.def.tools.contains(&file))
                .map(|a| a.id.clone())
                .collect(),
            problem: problem(&text),
            version: crate::config::version(&path),
            description,
            usage,
            text,
            file,
        });
    }
    Ok(ToolLibrary {
        display_dir: crate::paths::tilde(&dir),
        tools,
    })
}

/// Creates, changes (`text`) or deletes (`None`) a tool, checked against the
/// version it was opened at (`missing` for a new one). Saved executable.
pub fn save(root: &Path, file: &str, version: &str, text: Option<&str>) -> Result<(), EditError> {
    if !is_tool_file(file) {
        return Err(EditError::Invalid(format!(
            "Name tools with lowercase letters, digits and dashes and one of .{}, not `{file}`.",
            EXTENSIONS.join(", .")
        )));
    }
    let dir = root.join(TOOLS_DIR);
    if fs::symlink_metadata(&dir).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(EditError::Invalid(
            "The tools folder is a symbolic link; DevSpace only edits real folders.".into(),
        ));
    }
    let path = dir.join(file);
    if fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(EditError::Invalid(format!(
            "{file} is a symbolic link; DevSpace only edits real files."
        )));
    }
    if crate::config::version(&path) != version {
        return Err(EditError::Conflict(file.to_string()));
    }
    match text {
        Some(t) if t.len() as u64 > MAX_FILE => {
            Err(EditError::Invalid(format!("{file} is over 1 MB.")))
        }
        Some(t) => {
            fs::create_dir_all(&dir)?;
            crate::envfile::write_atomic(&path, t, 0o755)?;
            Ok(())
        }
        None => match fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        },
    }
}

/// A tool as a run gets it.
#[derive(Debug, Clone, PartialEq)]
pub struct Installed {
    pub file: String,
    /// Its absolute path in the run's plugin: the only way it's allowed.
    pub path: PathBuf,
    pub description: Option<String>,
    pub usage: Option<String>,
}

impl Installed {
    /// The Bash rule that allows exactly this script.
    pub fn rule(&self) -> String {
        format!("Bash({}:*)", self.path.display())
    }
}

/// Copies the ticked tools from the library into `plugin/tools/`,
/// executable. One that isn't in the library stops the run; one without a
/// `#!` line can't run on its own, so it's skipped with a warning.
pub fn install(
    root: &Path,
    ticked: &[String],
    plugin: &Path,
) -> Result<(Vec<Installed>, Vec<String>), String> {
    let io = |e: std::io::Error| e.to_string();
    let available = listed(root);
    let mut installed = Vec::new();
    let mut warnings = Vec::new();
    for file in ticked {
        if !available.contains(file) {
            return Err(format!(
                "Tool `{file}` isn't in the library: add it on the Agents page, or untick it."
            ));
        }
        let text = fs::read_to_string(root.join(TOOLS_DIR).join(file)).map_err(io)?;
        if problem(&text).is_some() {
            warnings.push(format!(
                "{file} has no #! line (e.g. #!/bin/sh), so it can't run: skipped."
            ));
            continue;
        }
        let dest = plugin.join(TOOLS_DIR).join(file);
        fs::create_dir_all(dest.parent().unwrap_or(plugin)).map_err(io)?;
        fs::write(&dest, &text).map_err(io)?;
        fs::set_permissions(&dest, fs::Permissions::from_mode(0o755)).map_err(io)?;
        let (description, usage) = header(&text);
        installed.push(Installed {
            file: file.clone(),
            path: dest,
            description,
            usage,
        });
    }
    Ok((installed, warnings))
}

/// The part of the skill that tells the agent about its tools.
pub fn skill_section(tools: &[Installed]) -> String {
    let mut s = String::from(
        "\n\n## Your tools\n\nThese scripts were made for this job. Run them with Bash exactly as written here, by their full path; no other scripts are allowed.\n\n",
    );
    for t in tools {
        let usage = t
            .usage
            .as_deref()
            .map(|u| format!(" {u}"))
            .unwrap_or_default();
        let what = t
            .description
            .as_deref()
            .map(|d| format!(": {d}"))
            .unwrap_or_default();
        s.push_str(&format!("- `{}{usage}`{what}\n", t.path.display()));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_a_tool_by_its_name() {
        for ok in ["routes.sh", "list-pages.js", "x.py"] {
            assert!(is_tool_file(ok), "{ok}");
        }
        for bad in ["routes", "Routes.sh", "a/b.sh", "../x.sh", "x.exe", ".sh"] {
            assert!(!is_tool_file(bad), "{bad}");
        }
    }

    #[test]
    fn reads_what_a_tool_is_for() {
        let (d, u) =
            header("#!/usr/bin/env node\n// description: Lists the routes.\n// usage: [dir]\n");
        assert_eq!(d.as_deref(), Some("Lists the routes."));
        assert_eq!(u.as_deref(), Some("[dir]"));
        assert_eq!(header("#!/bin/sh\necho hi\n"), (None, None));
    }

    #[test]
    fn keeps_a_library_of_tools_saved_executable() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        save(
            root,
            "routes.sh",
            "missing",
            Some("#!/bin/sh\n# description: Lists the routes.\necho ok\n"),
        )
        .unwrap();
        save(root, "broken.py", "missing", Some("print('x')\n")).unwrap();
        assert!(save(root, "run.exe", "missing", Some("x")).is_err());
        assert!(matches!(
            save(root, "routes.sh", "missing", Some("x")),
            Err(EditError::Conflict(_))
        ));
        let path = root.join("tools/routes.sh");
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o755
        );

        let agent = Found {
            id: "triage".into(),
            dir: root.join("triage"),
            def: serde_json::from_str(r#"{"name":"T","tools":["routes.sh"]}"#).unwrap(),
        };
        let lib = library(root, &[agent]).unwrap();
        let files: Vec<_> = lib.tools.iter().map(|t| t.file.as_str()).collect();
        assert_eq!(files, ["broken.py", "routes.sh"]);
        assert!(lib.tools[0].problem.is_some());
        assert_eq!(lib.tools[1].used_by, ["triage"]);
        assert_eq!(
            lib.tools[1].description.as_deref(),
            Some("Lists the routes.")
        );

        let v = lib.tools[0].version.clone();
        save(root, "broken.py", &v, None).unwrap();
        assert!(!root.join("tools/broken.py").exists());
    }

    #[test]
    fn installs_the_ticked_tools_and_lists_them_for_the_skill() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("agents");
        let dir = root.join(TOOLS_DIR);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("routes.sh"),
            "#!/bin/sh\n# description: Lists the routes.\n# usage: [dir]\necho ok\n",
        )
        .unwrap();
        fs::write(dir.join("broken.py"), "print('no shebang')\n").unwrap();
        fs::write(dir.join("unused.sh"), "#!/bin/sh\n").unwrap();
        std::os::unix::fs::symlink("/bin/sh", dir.join("link.sh")).unwrap();

        let plugin = tmp.path().join("plugin");
        let ticked = vec!["routes.sh".to_string(), "broken.py".to_string()];
        let (tools, warnings) = install(&root, &ticked, &plugin).unwrap();
        assert_eq!(tools.len(), 1);
        assert!(warnings[0].starts_with("broken.py"));
        assert!(!plugin.join("tools/unused.sh").exists());
        let path = plugin.join("tools/routes.sh");
        assert_eq!(tools[0].rule(), format!("Bash({}:*)", path.display()));
        let ran = std::process::Command::new(&path).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&ran.stdout), "ok\n");
        assert!(
            skill_section(&tools)
                .contains(&format!("- `{} [dir]`: Lists the routes.", path.display()))
        );

        let err = install(&root, &["link.sh".to_string()], &plugin).unwrap_err();
        assert!(err.contains("isn't in the library"));
    }
}
