//! Plugins for the user's own Claude Code (Phase 28).
//!
//! A plugin switched on **In Claude Code** is installed in the user's own
//! Claude Code (their default config: the desktop app's Code tab and `claude`
//! in a terminal) from a local marketplace DevSpace keeps in its data folder
//! (`marketplace/`, named `devspace`):
//!
//! - DevSpace builds each plugin's copy there as a run's copy is built
//!   (`plugins::build_for_claude_code`: skills, sub-agents and commands; hooks
//!   and servers only when the user lets them in, for that commit), with a
//!   version naming the pinned commit and one `SessionStart` hook of its own
//!   that says the plugin loaded.
//! - Claude Code's own CLI installs, updates and uninstalls it, at user scope,
//!   after `claude plugin validate`. DevSpace never writes to `~/.claude`
//!   itself and never runs anything in a plugin.
//! - Whether a plugin is on is what `claude plugin list --json` says, so one
//!   removed in Claude Code shows as off.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use specta::Type;

use super::plugins::{self, Pin};
use crate::runs::redact::{Redactor, secrets_from_env};

/// The marketplace's name in Claude Code: plugins are `<name>@devspace`.
pub const MARKETPLACE: &str = "devspace";

/// The folder in DevSpace's data folder.
pub const MARKETPLACE_DIR: &str = "marketplace";

/// The setting holding the plugins whose hooks and servers are let in, each
/// with the commit they were let in at (`{ "kit": "<commit>" }`).
pub const LET_IN_KEY: &str = "claudeCodeLetIn";

/// Whether copies get DevSpace's session-start line.
pub const SESSION_LINE: bool = true;

/// Longest a CLI call may take.
const CALL_TIMEOUT: Duration = Duration::from_secs(120);

/// DevSpace's marketplace folder.
pub struct Marketplace {
    pub dir: PathBuf,
}

impl Marketplace {
    pub fn in_data_dir(data_dir: &Path) -> Marketplace {
        Marketplace {
            dir: data_dir.join(MARKETPLACE_DIR),
        }
    }

    fn plugins(&self) -> PathBuf {
        self.dir.join("plugins")
    }

    pub fn plugin_dir(&self, name: &str) -> PathBuf {
        self.plugins().join(name)
    }

    /// Builds `pin`'s copy (in a hidden folder first, then in place of the old
    /// one) and rewrites the catalog.
    pub fn build(&self, store: &Path, pin: &Pin, let_in: bool) -> Result<(), String> {
        let tmp = self.plugins().join(format!(".{}.new", pin.name));
        let _ = fs::remove_dir_all(&tmp);
        plugins::build_for_claude_code(store, pin, &tmp, let_in, SESSION_LINE)?;
        let dest = self.plugin_dir(&pin.name);
        let _ = fs::remove_dir_all(&dest);
        fs::rename(&tmp, &dest).map_err(|e| e.to_string())?;
        self.write_catalog().map_err(|e| e.to_string())
    }

    /// Takes a plugin's copy out of the marketplace.
    pub fn remove(&self, name: &str) -> io::Result<()> {
        let dir = self.plugin_dir(name);
        if dir.exists() {
            fs::remove_dir_all(dir)?;
        }
        self.write_catalog()
    }

    /// `.claude-plugin/marketplace.json`, listing every copy in `plugins/`.
    pub fn write_catalog(&self) -> io::Result<()> {
        let mut entries = Vec::new();
        if let Ok(list) = fs::read_dir(self.plugins()) {
            let mut names: Vec<String> = list
                .flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                .filter_map(|e| e.file_name().to_str().map(String::from))
                .filter(|n| !n.starts_with('.'))
                .collect();
            names.sort();
            for name in names {
                let manifest: Value =
                    fs::read_to_string(self.plugin_dir(&name).join(".claude-plugin/plugin.json"))
                        .ok()
                        .and_then(|t| serde_json::from_str(&t).ok())
                        .unwrap_or(Value::Null);
                if manifest.is_null() {
                    continue;
                }
                entries.push(json!({
                    "name": name,
                    "source": format!("./plugins/{name}"),
                    "description": manifest["description"].as_str().unwrap_or(""),
                    "version": manifest["version"],
                }));
            }
        }
        let catalog = json!({
            "name": MARKETPLACE,
            "owner": { "name": "DevSpace" },
            "description": "Plugins from DevSpace's library, each pinned to one commit.",
            "plugins": entries,
        });
        fs::create_dir_all(self.dir.join(".claude-plugin"))?;
        crate::envfile::write_atomic(
            &self.dir.join(".claude-plugin/marketplace.json"),
            &format!(
                "{}\n",
                serde_json::to_string_pretty(&catalog).map_err(io::Error::other)?
            ),
            0o644,
        )
    }
}

/// A plugin Claude Code has installed, from `claude plugin list --json`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Installed {
    /// `name@marketplace`.
    pub id: String,
    pub version: Option<String>,
    pub scope: Option<String>,
    pub enabled: bool,
    /// The project it's installed for, at project or local scope.
    pub project_path: Option<String>,
}

impl Installed {
    fn split(&self) -> (&str, &str) {
        self.id.rsplit_once('@').unwrap_or((&self.id, ""))
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct KnownMarketplace {
    name: String,
    path: Option<String>,
    install_location: Option<String>,
}

/// Claude Code's CLI, run with the login-shell environment.
pub struct Cli {
    pub program: PathBuf,
    pub env: BTreeMap<String, String>,
    pub timeout: Duration,
}

impl Cli {
    /// `claude` from the login-shell `PATH`, with the user's own config: a
    /// `CLAUDE_CONFIG_DIR` pointing into DevSpace's data folder (an account's)
    /// is dropped.
    pub fn new(mut env: BTreeMap<String, String>, data_dir: &Path) -> Cli {
        if env
            .get("CLAUDE_CONFIG_DIR")
            .is_some_and(|d| Path::new(d).starts_with(data_dir))
        {
            env.remove("CLAUDE_CONFIG_DIR");
        }
        env.remove("CLAUDE_CODE_OAUTH_TOKEN");
        Cli {
            program: "claude".into(),
            env,
            timeout: CALL_TIMEOUT,
        }
    }

    fn mask(&self, text: &str) -> String {
        Redactor::new(secrets_from_env(self.env.clone())).mask_text(text)
    }

    /// The command's stdout, or Claude Code's own message, secrets masked.
    fn call(&self, args: &[&str]) -> Result<String, String> {
        let mut cmd = Command::new(&self.program);
        cmd.args(args)
            .env_clear()
            .envs(&self.env)
            .env("NO_COLOR", "1")
            .env("CI", "1");
        match crate::apps::github::output_within(&mut cmd, self.timeout) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Err(
                "Claude Code isn't on your login shell's PATH: install it, or check the PATH in Settings."
                    .into(),
            ),
            Err(e) => Err(format!("Couldn't run Claude Code: {e}")),
            Ok(None) => Err(format!(
                "`claude {}` didn't finish within {} seconds.",
                args.first().copied().unwrap_or_default(),
                self.timeout.as_secs()
            )),
            Ok(Some(out)) if out.status.success() => {
                Ok(String::from_utf8_lossy(&out.stdout).into_owned())
            }
            Ok(Some(out)) => Err(self.mask(&failure(&out))),
        }
    }

    /// Plugins Claude Code has installed.
    pub fn list(&self) -> Result<Vec<Installed>, String> {
        let out = self.call(&["plugin", "list", "--json"])?;
        serde_json::from_str(out.trim())
            .map_err(|e| format!("Couldn't read `claude plugin list --json`: {e}"))
    }

    fn marketplaces(&self) -> Result<Vec<KnownMarketplace>, String> {
        let out = self.call(&["plugin", "marketplace", "list", "--json"])?;
        serde_json::from_str(out.trim())
            .map_err(|e| format!("Couldn't read `claude plugin marketplace list --json`: {e}"))
    }

    /// Checks the marketplace and one plugin's copy with Claude Code's own
    /// validator.
    pub fn validate(&self, market: &Marketplace, name: &str) -> Result<(), String> {
        for dir in [market.dir.clone(), market.plugin_dir(name)] {
            let path = dir.to_string_lossy().into_owned();
            let out = self.call(&["plugin", "validate", &path, "--json"])?;
            let report: Value = serde_json::from_str(out.trim()).unwrap_or(Value::Null);
            if report["success"] == json!(false) {
                let errors: Vec<String> = report["manifest"]["errors"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|e| {
                        format!(
                            "{}: {}",
                            e["path"].as_str().unwrap_or(""),
                            e["message"].as_str().unwrap_or("")
                        )
                    })
                    .collect();
                return Err(self.mask(&format!(
                    "Claude Code says the copy of `{name}` isn't valid: {}",
                    if errors.is_empty() {
                        "no reason given".into()
                    } else {
                        errors.join("; ")
                    }
                )));
            }
        }
        Ok(())
    }

    /// Whether Claude Code has DevSpace's marketplace, refusing one called
    /// `devspace` that's another folder.
    fn has_marketplace(&self, market: &Marketplace) -> Result<bool, String> {
        let ours = fs::canonicalize(&market.dir).unwrap_or_else(|_| market.dir.clone());
        for m in self.marketplaces()? {
            if m.name != MARKETPLACE {
                continue;
            }
            let theirs = m.path.or(m.install_location).map(PathBuf::from);
            return match theirs {
                Some(p) if fs::canonicalize(&p).unwrap_or(p.clone()) != ours => Err(format!(
                    "Claude Code already has a marketplace called `{MARKETPLACE}`, from {}. Remove it in Claude Code (`claude plugin marketplace remove {MARKETPLACE}`) to use DevSpace's.",
                    p.display()
                )),
                _ => Ok(true),
            };
        }
        Ok(false)
    }

    /// Installs a plugin from DevSpace's marketplace at user scope, adding
    /// the marketplace the first time.
    pub fn install(&self, market: &Marketplace, name: &str) -> Result<(), String> {
        if self.has_marketplace(market)? {
            self.call(&["plugin", "marketplace", "update", MARKETPLACE])?;
            let id = format!("{name}@{MARKETPLACE}");
            self.call(&["plugin", "install", &id, "--scope", "user", "--json"])?;
        } else {
            let dir = market.dir.to_string_lossy().into_owned();
            self.call(&[
                "plugin",
                "install",
                name,
                "--marketplace",
                &dir,
                "--scope",
                "user",
                "--json",
            ])?;
        }
        Ok(())
    }

    /// Gives Claude Code the copy just built of a plugin it has.
    pub fn update(&self, name: &str) -> Result<(), String> {
        self.call(&["plugin", "marketplace", "update", MARKETPLACE])?;
        let id = format!("{name}@{MARKETPLACE}");
        self.call(&["plugin", "update", &id, "--scope", "user", "--json"])?;
        Ok(())
    }

    pub fn uninstall(&self, name: &str) -> Result<(), String> {
        let id = format!("{name}@{MARKETPLACE}");
        self.call(&["plugin", "uninstall", &id, "--scope", "user", "--json"])?;
        Ok(())
    }
}

/// Claude Code's message for a failed call: the `--json` line's `error` or
/// `message`, else its stderr, else its stdout.
fn failure(out: &Output) -> String {
    let stdout = String::from_utf8_lossy(&out.stdout);
    let from_json = stdout.lines().rev().find_map(|l| {
        let v: Value = serde_json::from_str(l.trim()).ok()?;
        ["error", "message"].iter().find_map(|k| match &v[*k] {
            Value::String(s) => Some(s.clone()),
            Value::Object(o) => o.get("message").and_then(Value::as_str).map(String::from),
            _ => None,
        })
    });
    let stderr = String::from_utf8_lossy(&out.stderr);
    from_json
        .or_else(|| Some(stderr.trim().to_string()).filter(|s| !s.is_empty()))
        .or_else(|| Some(stdout.trim().to_string()).filter(|s| !s.is_empty()))
        .unwrap_or_else(|| format!("Claude Code failed ({}).", out.status))
}

/// One library plugin as Claude Code has it.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeCodePlugin {
    pub name: String,
    /// Installed at user scope from DevSpace's marketplace.
    pub on: bool,
    /// Installed and turned on in Claude Code (it can be turned off there).
    pub enabled: bool,
    /// The short commit Claude Code has, from its version.
    pub commit: Option<String>,
    /// Plugins of this name Claude Code has from other marketplaces. One at
    /// user scope (or a scope DevSpace doesn't know) stops DevSpace's being
    /// installed; one for a single project doesn't.
    pub other: Vec<OtherInstall>,
    /// Its hooks and servers are let in, for this commit (full).
    pub let_in: Option<String>,
    /// The last thing that failed for it, in Claude Code's words.
    pub error: Option<String>,
}

/// A plugin of the same name that Claude Code has from another marketplace.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OtherInstall {
    /// `name@marketplace`.
    pub id: String,
    /// Claude Code's scope: `user`, `project`, `local`, or `unknown`.
    pub scope: String,
    /// The project it's installed for, at project or local scope.
    pub project: Option<String>,
    /// Whether it stops DevSpace's copy being installed: anything but a
    /// one-project install (project or local scope) would load beside it in
    /// every session.
    pub blocks: bool,
}

impl OtherInstall {
    fn from(i: &Installed) -> OtherInstall {
        let scope = i.scope.clone().unwrap_or_else(|| "unknown".into());
        let one_project = matches!(scope.as_str(), "project" | "local");
        OtherInstall {
            id: i.id.clone(),
            project: i.project_path.clone().filter(|_| one_project),
            blocks: !one_project,
            scope,
        }
    }

    /// Where it is, for messages: `user scope`, `project scope in /path`.
    fn place(&self) -> String {
        match &self.project {
            Some(p) => format!("{} scope in {p}", self.scope),
            None => format!("{} scope", self.scope),
        }
    }
}

/// Claude Code's side of the plugin library.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeCodeStatus {
    /// Why DevSpace couldn't ask Claude Code (not installed, not on the PATH).
    pub problem: Option<String>,
    /// DevSpace's marketplace folder, for the page.
    pub marketplace: String,
    pub plugins: Vec<ClaudeCodePlugin>,
}

/// Each library plugin's state, from what Claude Code has installed.
pub fn states(
    pins: &[Pin],
    installed: &[Installed],
    let_in: &BTreeMap<String, String>,
    errors: &BTreeMap<String, String>,
) -> Vec<ClaudeCodePlugin> {
    pins.iter()
        .map(|pin| {
            let ours = installed.iter().find(|i| {
                let (name, market) = i.split();
                name == pin.name && market == MARKETPLACE && i.scope.as_deref() == Some("user")
            });
            let other = installed
                .iter()
                .filter(|i| {
                    let (name, market) = i.split();
                    name == pin.name
                        && market != MARKETPLACE
                        && i.scope.as_deref() != Some("synced")
                })
                .map(OtherInstall::from)
                .collect();
            ClaudeCodePlugin {
                name: pin.name.clone(),
                on: ours.is_some(),
                enabled: ours.is_some_and(|i| i.enabled),
                commit: ours
                    .and_then(|i| i.version.as_deref())
                    .and_then(plugins::commit_from_version),
                other,
                let_in: let_in.get(&pin.name).cloned(),
                error: errors.get(&pin.name).cloned(),
            }
        })
        .collect()
}

/// The app's side: the last error per plugin, and one change at a time (the
/// catalog is shared).
#[derive(Default)]
pub struct ClaudeCodeState {
    pub errors: std::sync::Mutex<BTreeMap<String, String>>,
    pub busy: std::sync::Mutex<()>,
}

impl ClaudeCodeState {
    pub fn errors(&self) -> BTreeMap<String, String> {
        self.errors.lock().map(|e| e.clone()).unwrap_or_default()
    }

    /// Keeps `result`'s error for the plugin's page, or clears the last one.
    pub fn record<T>(&self, name: &str, result: &Result<T, String>) {
        if let Ok(mut errors) = self.errors.lock() {
            match result {
                Ok(_) => errors.remove(name),
                Err(e) => errors.insert(name.to_string(), e.clone()),
            };
        }
    }
}

/// Whether `pin`'s hooks and servers are let in at its current commit.
pub fn is_let_in(let_in: &BTreeMap<String, String>, pin: &Pin) -> bool {
    let_in.get(&pin.name) == Some(&pin.commit)
}

/// Switches a plugin on: builds its copy, validates it and installs it (or,
/// when Claude Code has it already, gives it the new copy). Refused when
/// Claude Code has a plugin of the same name from another marketplace for
/// more than one project (one project's own install is left beside it).
pub fn switch_on(
    cli: &Cli,
    market: &Marketplace,
    store: &Path,
    pin: &Pin,
    let_in: bool,
) -> Result<(), String> {
    let installed = cli.list()?;
    let mine = states(
        std::slice::from_ref(pin),
        &installed,
        &BTreeMap::new(),
        &BTreeMap::new(),
    )
    .remove(0);
    if let Some(other) = mine.other.iter().find(|o| o.blocks) {
        return Err(format!(
            "Claude Code already has `{}` at {}, a plugin of the same name from another marketplace. Uninstall it there first to use DevSpace's.",
            other.id,
            other.place()
        ));
    }
    market.build(store, pin, let_in)?;
    cli.validate(market, &pin.name)?;
    if mine.on {
        cli.update(&pin.name)
    } else {
        cli.install(market, &pin.name)
    }
}

/// Switches a plugin off: uninstalls it from Claude Code, then takes its copy
/// out of the marketplace.
pub fn switch_off(cli: &Cli, market: &Marketplace, name: &str) -> Result<(), String> {
    let on = cli.list()?.iter().any(|i| {
        let (n, m) = i.split();
        n == name && m == MARKETPLACE
    });
    if on {
        cli.uninstall(name)?;
    }
    market.remove(name).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn pin(name: &str) -> Pin {
        Pin {
            name: name.into(),
            repo: "acme/kit".into(),
            path: ".".into(),
            commit: "7c6715c29548a3b39d4a9545c698ee4fd17a7213".into(),
        }
    }

    /// A downloaded plugin with a skill, a sub-agent, hooks and an MCP server.
    fn stored(store: &Path, pin: &Pin) {
        let dir = plugins::store_dir(store, pin);
        write(
            &dir.join(".claude-plugin/plugin.json"),
            r#"{"name":"kit","version":"1.2.0","description":"A kit","hooks":"./hooks/hooks.json","mcpServers":{"x":{"command":"node","args":["server.js"]}}}"#,
        );
        write(
            &dir.join("skills/tdd/SKILL.md"),
            "---\nname: tdd\ndescription: Test first.\n---\nWrite a test.\n",
        );
        write(
            &dir.join("agents/reviewer.md"),
            "---\nname: reviewer\n---\n",
        );
        write(
            &dir.join("hooks/hooks.json"),
            r#"{"hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"command","command":"bash ${CLAUDE_PLUGIN_ROOT}/hooks/check.sh"}]}]}}"#,
        );
        write(&dir.join("hooks/check.sh"), "echo hi");
        write(&dir.join("server.js"), "1");
    }

    fn manifest(dir: &Path) -> Value {
        serde_json::from_str(&fs::read_to_string(dir.join(".claude-plugin/plugin.json")).unwrap())
            .unwrap()
    }

    #[test]
    fn versions_name_the_commit() {
        let c = "7c6715c29548a3b39d4a9545c698ee4fd17a7213";
        assert_eq!(
            plugins::claude_code_version(Some("1.2.0"), c),
            "1.2.0-devspace-7c6715c.2"
        );
        assert_eq!(
            plugins::claude_code_version(Some("2.0.1-beta"), c),
            "2.0.1-devspace-7c6715c.2"
        );
        assert_eq!(
            plugins::claude_code_version(None, c),
            "0.0.0-devspace-7c6715c.2"
        );
        assert_eq!(
            plugins::commit_from_version("1.2.0-devspace-7c6715c").as_deref(),
            Some("7c6715c")
        );
        assert_eq!(
            plugins::commit_from_version("1.2.0-devspace-7c6715c.2").as_deref(),
            Some("7c6715c")
        );
        assert_eq!(plugins::commit_from_version("2.2.157"), None);
    }

    #[test]
    fn builds_a_copy_without_hooks_or_servers_but_with_the_session_line() {
        let tmp = tempfile::tempdir().unwrap();
        let store = tmp.path().join("store");
        let p = pin("kit");
        stored(&store, &p);
        let market = Marketplace::in_data_dir(tmp.path());
        market.build(&store, &p, false).unwrap();

        let dir = market.plugin_dir("kit");
        assert!(dir.join("skills/tdd/SKILL.md").is_file());
        assert!(dir.join("agents/reviewer.md").is_file());
        assert!(!dir.join("hooks").exists());
        assert!(!dir.join("server.js").exists());
        let m = manifest(&dir);
        assert_eq!(m["name"], "kit");
        assert_eq!(m["version"], "1.2.0-devspace-7c6715c.2");
        assert!(m["mcpServers"].is_null());
        assert_eq!(m["hooks"], "./devspace/session-hook.json");
        let hook = fs::read_to_string(dir.join("devspace/session-hook.json")).unwrap();
        let hook: Value = serde_json::from_str(&hook).unwrap();
        let command = hook["hooks"]["SessionStart"][0]["hooks"][0]["command"]
            .as_str()
            .unwrap();
        for shell in ["/bin/sh", "/bin/bash", "/bin/zsh"] {
            let out = std::process::Command::new(shell)
                .args(["-c", command])
                .output()
                .unwrap();
            let printed: Value = serde_json::from_slice(&out.stdout).unwrap();
            assert_eq!(
                printed["systemMessage"],
                "\x1b[96mkit\x1b[39m (7c6715c) loaded from \x1b[94mDevSpace\x1b[39m",
                "{shell}"
            );
        }

        let catalog: Value = serde_json::from_str(
            &fs::read_to_string(market.dir.join(".claude-plugin/marketplace.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(catalog["name"], "devspace");
        assert_eq!(catalog["plugins"][0]["name"], "kit");
        assert_eq!(catalog["plugins"][0]["source"], "./plugins/kit");
        assert_eq!(catalog["plugins"][0]["version"], "1.2.0-devspace-7c6715c.2");
    }

    #[test]
    fn letting_in_keeps_the_plugins_hooks_and_servers() {
        let tmp = tempfile::tempdir().unwrap();
        let store = tmp.path().join("store");
        let p = pin("kit");
        stored(&store, &p);
        let market = Marketplace::in_data_dir(tmp.path());
        market.build(&store, &p, true).unwrap();
        let dir = market.plugin_dir("kit");
        assert!(dir.join("hooks/check.sh").is_file());
        let m = manifest(&dir);
        assert_eq!(m["mcpServers"]["x"]["command"], "node");
        assert_eq!(
            m["hooks"],
            json!(["./hooks/hooks.json", "./devspace/session-hook.json"])
        );
    }

    #[test]
    fn lists_what_hooks_and_servers_run() {
        let tmp = tempfile::tempdir().unwrap();
        let p = pin("kit");
        stored(tmp.path(), &p);
        let c = plugins::contents(&plugins::store_dir(tmp.path(), &p), false);
        assert_eq!(
            c.extras.hooks,
            ["PreToolUse (Bash): bash ${CLAUDE_PLUGIN_ROOT}/hooks/check.sh"]
        );
        assert_eq!(c.extras.mcp_servers, ["x: node server.js"]);
        assert!(c.extras.lsp_servers.is_empty());
    }

    #[test]
    fn removing_takes_it_out_of_the_catalog() {
        let tmp = tempfile::tempdir().unwrap();
        let store = tmp.path().join("store");
        let p = pin("kit");
        stored(&store, &p);
        let market = Marketplace::in_data_dir(tmp.path());
        market.build(&store, &p, false).unwrap();
        market.remove("kit").unwrap();
        assert!(!market.plugin_dir("kit").exists());
        let catalog =
            fs::read_to_string(market.dir.join(".claude-plugin/marketplace.json")).unwrap();
        assert!(!catalog.contains("\"kit\""));
    }

    #[test]
    fn states_come_from_what_claude_code_has() {
        let installed = vec![
            Installed {
                id: "kit@devspace".into(),
                version: Some("1.2.0-devspace-7c6715c".into()),
                scope: Some("user".into()),
                enabled: true,
                ..Default::default()
            },
            Installed {
                id: "figma@claude-plugins-official".into(),
                version: Some("2.2.157".into()),
                scope: Some("user".into()),
                enabled: true,
                ..Default::default()
            },
            Installed {
                id: "other@synced".into(),
                scope: Some("synced".into()),
                ..Default::default()
            },
            Installed {
                id: "tdd@claude-plugins-official".into(),
                scope: Some("project".into()),
                project_path: Some("/Users/me/JobHunter".into()),
                ..Default::default()
            },
        ];
        let pins = [pin("kit"), pin("figma"), pin("other"), pin("tdd")];
        let let_in = BTreeMap::from([("kit".to_string(), pins[0].commit.clone())]);
        let errors = BTreeMap::from([("other".to_string(), "boom".to_string())]);
        let s = states(&pins, &installed, &let_in, &errors);
        assert!(s[0].on && s[0].enabled);
        assert_eq!(s[0].commit.as_deref(), Some("7c6715c"));
        assert!(is_let_in(&let_in, &pins[0]));
        assert!(!s[1].on);
        assert_eq!(
            s[1].other,
            [OtherInstall {
                id: "figma@claude-plugins-official".into(),
                scope: "user".into(),
                project: None,
                blocks: true,
            }]
        );
        assert_eq!(s[1].other[0].place(), "user scope");
        assert!(!s[2].on && s[2].other.is_empty());
        assert_eq!(
            s[3].other,
            [OtherInstall {
                id: "tdd@claude-plugins-official".into(),
                scope: "project".into(),
                project: Some("/Users/me/JobHunter".into()),
                blocks: false,
            }]
        );
        assert_eq!(
            s[3].other[0].place(),
            "project scope in /Users/me/JobHunter"
        );
        assert_eq!(s[2].error.as_deref(), Some("boom"));
    }

    /// A stand-in `claude` that logs its arguments and answers `list` from a
    /// file, so tests never touch the real Claude Code.
    fn fake_claude(dir: &Path) -> (Cli, PathBuf) {
        let log = dir.join("calls.log");
        let script = dir.join("claude");
        write(
            &script,
            &format!(
                r#"#!/bin/sh
echo "$@" >> '{log}'
case "$1 $2" in
  "plugin list") cat '{dir}/installed.json' 2>/dev/null || echo '[]' ;;
  "plugin marketplace")
    if [ "$3" = list ]; then cat '{dir}/markets.json' 2>/dev/null || echo '[]'; fi ;;
  "plugin validate") echo '{{"success":true}}' ;;
  "plugin install")
    if [ -f '{dir}/fail' ]; then echo '{{"success":false,"error":"Nope: token sk-ant-secret-value-123"}}'; exit 1; fi
    echo '{{"success":true}}' ;;
  *) echo '{{"success":true}}' ;;
esac
"#,
                log = log.display(),
                dir = dir.display()
            ),
        );
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        let env = BTreeMap::from([
            ("PATH".to_string(), "/usr/bin:/bin".to_string()),
            (
                "ANTHROPIC_API_KEY".to_string(),
                "sk-ant-secret-value-123".to_string(),
            ),
        ]);
        let mut cli = Cli::new(env, &dir.join("data"));
        cli.program = script;
        (cli, log)
    }

    #[test]
    fn switching_on_adds_the_marketplace_then_switching_off_uninstalls() {
        let tmp = tempfile::tempdir().unwrap();
        let store = tmp.path().join("store");
        let p = pin("kit");
        stored(&store, &p);
        let (cli, log) = fake_claude(tmp.path());
        let market = Marketplace::in_data_dir(&tmp.path().join("data"));

        switch_on(&cli, &market, &store, &p, false).unwrap();
        let calls = fs::read_to_string(&log).unwrap();
        assert!(calls.contains("plugin validate"));
        assert!(
            calls.contains(&format!(
                "plugin install kit --marketplace {} --scope user --json",
                market.dir.display()
            )),
            "{calls}"
        );

        // Now Claude Code has the marketplace and the plugin.
        write(
            &tmp.path().join("markets.json"),
            &json!([{ "name": "devspace", "source": "directory", "path": market.dir }]).to_string(),
        );
        write(
            &tmp.path().join("installed.json"),
            r#"[{"id":"kit@devspace","version":"1.2.0-devspace-7c6715c","scope":"user","enabled":true}]"#,
        );
        fs::remove_file(&log).unwrap();
        switch_on(&cli, &market, &store, &p, false).unwrap();
        let calls = fs::read_to_string(&log).unwrap();
        assert!(calls.contains("plugin marketplace update devspace"));
        assert!(
            calls.contains("plugin update kit@devspace --scope user --json"),
            "{calls}"
        );

        fs::remove_file(&log).unwrap();
        switch_off(&cli, &market, "kit").unwrap();
        let calls = fs::read_to_string(&log).unwrap();
        assert!(calls.contains("plugin uninstall kit@devspace --scope user --json"));
        assert!(!market.plugin_dir("kit").exists());
    }

    #[test]
    fn refuses_a_plugin_of_the_same_name_from_elsewhere_and_masks_errors() {
        let tmp = tempfile::tempdir().unwrap();
        let store = tmp.path().join("store");
        let p = pin("kit");
        stored(&store, &p);
        let (cli, log) = fake_claude(tmp.path());
        let market = Marketplace::in_data_dir(&tmp.path().join("data"));

        write(
            &tmp.path().join("installed.json"),
            r#"[{"id":"kit@someone-else","version":"1.0.0","scope":"user","enabled":true}]"#,
        );
        let err = switch_on(&cli, &market, &store, &p, false).unwrap_err();
        assert!(err.contains("`kit@someone-else` at user scope"), "{err}");
        assert!(!fs::read_to_string(&log).unwrap().contains("install"));

        // One project's own install stays beside DevSpace's.
        write(
            &tmp.path().join("installed.json"),
            r#"[{"id":"kit@someone-else","version":"1.0.0","scope":"project","enabled":false,"projectPath":"/Users/me/JobHunter"}]"#,
        );
        switch_on(&cli, &market, &store, &p, false).unwrap();
        let calls = fs::read_to_string(&log).unwrap();
        assert!(
            calls.contains("plugin install kit --marketplace"),
            "{calls}"
        );

        fs::remove_file(tmp.path().join("installed.json")).unwrap();
        write(&tmp.path().join("fail"), "");
        let err = switch_on(&cli, &market, &store, &p, false).unwrap_err();
        assert!(err.starts_with("Nope"), "{err}");
        assert!(!err.contains("sk-ant-secret-value-123"), "{err}");
    }

    #[test]
    fn refuses_another_marketplace_called_devspace() {
        let tmp = tempfile::tempdir().unwrap();
        let store = tmp.path().join("store");
        let p = pin("kit");
        stored(&store, &p);
        let (cli, _) = fake_claude(tmp.path());
        let market = Marketplace::in_data_dir(&tmp.path().join("data"));
        write(
            &tmp.path().join("markets.json"),
            r#"[{"name":"devspace","source":"directory","path":"/somewhere/else"}]"#,
        );
        let err = switch_on(&cli, &market, &store, &p, false).unwrap_err();
        assert!(err.contains("/somewhere/else"), "{err}");
    }

    #[test]
    fn drops_an_accounts_config_dir() {
        let data = Path::new("/data");
        let env = BTreeMap::from([
            (
                "CLAUDE_CONFIG_DIR".to_string(),
                "/data/claude-config/work".to_string(),
            ),
            ("CLAUDE_CODE_OAUTH_TOKEN".to_string(), "x".to_string()),
        ]);
        let cli = Cli::new(env, data);
        assert!(cli.env.is_empty());
        let mine = BTreeMap::from([(
            "CLAUDE_CONFIG_DIR".to_string(),
            "/me/.claude-alt".to_string(),
        )]);
        assert_eq!(Cli::new(mine, data).env.len(), 1);
    }

    /// Builds every downloaded plugin in the library into a temporary
    /// marketplace and runs the real `claude plugin validate` on it (it only
    /// reads): `cargo test --manifest-path src-tauri/Cargo.toml real_claude -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real_claude_validates_the_librarys_copies() {
        let home = std::env::var("HOME").unwrap();
        let store = Path::new(&home).join("Library/Application Support/DevSpace/plugins");
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../agents");
        let env: BTreeMap<String, String> = std::env::vars().collect();
        let tmp = tempfile::tempdir().unwrap();
        let market = Marketplace::in_data_dir(tmp.path());
        let cli = Cli::new(env, tmp.path());
        for pin in plugins::read_pins(&root).unwrap() {
            if !plugins::store_dir(&store, &pin).is_dir() {
                println!("{}: not downloaded", pin.name);
                continue;
            }
            for let_in in [false, true] {
                market.build(&store, &pin, let_in).unwrap();
                let result = cli.validate(&market, &pin.name);
                println!("{} (let in: {let_in}): {result:?}", pin.name);
                assert!(result.is_ok());
            }
        }
    }
}
