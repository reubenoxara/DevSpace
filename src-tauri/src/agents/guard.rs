//! How Claude Code is started for everything DevSpace runs on the user's
//! behalf: runner agents (`run.rs`) and App chats (`apps/chat.rs`). The fixed
//! guardrails live here once, so a new one reaches both:
//!
//! - DevSpace's settings (deny list, sandbox, attribution off) and only the
//!   user's own settings besides them (`--setting-sources user`), never a
//!   worktree's `.claude/settings*` (a repo or a PR under review could add
//!   allow rules or hooks)
//! - no MCP servers but the ones DevSpace names (`--strict-mcp-config`), and
//!   no claude.ai connectors
//! - Claude Code's built-in deny list (`DENIED_TOOLS`: timers, the web,
//!   find's writing options) whatever else the caller refuses
//! - `stream-json` out, so every call is seen
//! - an environment where commands never see the token or a secret
//!   (`CLAUDE_CODE_SUBPROCESS_ENV_SCRUB`), node doesn't touch the keychain,
//!   and the Claude login is the one chosen
//!
//! Callers say only what differs: the prompt or session to resume, model and
//! effort, plugins and connectors, the permission mode, tools, extra folders,
//! a system prompt and the turn limit.

use std::collections::BTreeMap;
use std::path::PathBuf;

use super::run::{DENIED_TOOLS, Login, SCRUB_ENV};

/// The account's token, as Claude Code reads it.
const TOKEN_ENV: &str = crate::clients::accounts::TOKEN_KEY;
/// A run's own choices, which only agent mode reads: never passed on.
const RUN_CHOICE_ENV: [&str; 3] = [super::ACCOUNT_ENV, super::MODEL_ENV, super::EFFORT_ENV];

/// What Claude Code may do without asking. Nothing is ever asked: `claude -p`
/// has no one to ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Edits in the working folder go ahead (runner agents; their tools and
    /// sandbox still decide what's possible).
    AcceptEdits,
    /// Anything not allowed is refused (read-only chats).
    DontAsk,
}

impl Mode {
    fn flag(self) -> &'static str {
        match self {
            Mode::AcceptEdits => "acceptEdits",
            Mode::DontAsk => "dontAsk",
        }
    }
}

/// One `claude -p`, with what the caller chooses.
#[derive(Debug, Clone)]
pub struct Launch {
    pub prompt: String,
    /// A session to continue, with `prompt` as the next message.
    pub resume: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    /// DevSpace's settings for this run, as a file path or inline JSON.
    pub settings: String,
    /// The connectors' MCP config, the only MCP servers it gets.
    pub mcp: Option<PathBuf>,
    pub plugins: Vec<PathBuf>,
    pub mode: Mode,
    /// Claude Code's `--tools`: the only built-in tools it has at all.
    pub tools: Option<String>,
    pub add_dirs: Vec<PathBuf>,
    pub allowed: String,
    /// Refused beyond `DENIED_TOOLS`, which are always added.
    pub disallowed: String,
    pub system_prompt: Option<String>,
    /// `--max-turns`; none for a chat, which the user can stop.
    pub max_turns: Option<u32>,
    /// Text as it's written, for a chat that shows it streaming.
    pub partial_messages: bool,
}

impl Launch {
    /// The command line, with every fixed guardrail.
    pub fn args(&self) -> Vec<String> {
        let mut a: Vec<String> = Vec::new();
        if let Some(session) = &self.resume {
            a.extend(["--resume".into(), session.clone()]);
        }
        a.extend(["-p".into(), self.prompt.clone()]);
        if let Some(m) = &self.model {
            a.extend(["--model".into(), m.clone()]);
        }
        if let Some(e) = &self.effort {
            a.extend(["--effort".into(), e.clone()]);
        }
        if let Some(m) = &self.mcp {
            a.extend(["--mcp-config".into(), m.to_string_lossy().into_owned()]);
        }
        for p in &self.plugins {
            a.extend(["--plugin-dir".into(), p.to_string_lossy().into_owned()]);
        }
        a.extend([
            "--settings".into(),
            self.settings.clone(),
            // Never the worktree's own `.claude/settings*.json`: a repo (or a
            // PR under review) could otherwise add allow rules or hooks.
            "--setting-sources".into(),
            "user".into(),
            // Only the MCP config above, if any: no other MCP servers, and no
            // claude.ai connectors (see `env`).
            "--strict-mcp-config".into(),
            "--permission-mode".into(),
            self.mode.flag().into(),
        ]);
        if let Some(t) = &self.tools {
            a.extend(["--tools".into(), t.clone()]);
        }
        for d in &self.add_dirs {
            a.extend(["--add-dir".into(), d.to_string_lossy().into_owned()]);
        }
        a.extend([
            "--allowedTools".into(),
            self.allowed.clone(),
            "--disallowedTools".into(),
            with_denied(&self.disallowed),
        ]);
        if let Some(s) = &self.system_prompt {
            a.extend(["--append-system-prompt".into(), s.clone()]);
        }
        if let Some(n) = self.max_turns {
            a.extend(["--max-turns".into(), n.to_string()]);
        }
        a.extend([
            "--output-format".into(),
            "stream-json".into(),
            "--verbose".into(),
        ]);
        if self.partial_messages {
            a.push("--include-partial-messages".into());
        }
        a
    }
}

/// The caller's refusals with `DENIED_TOOLS` added where missing.
fn with_denied(disallowed: &str) -> String {
    let mut rules: Vec<&str> = disallowed.split(',').filter(|r| !r.is_empty()).collect();
    for d in DENIED_TOOLS {
        if !rules.contains(d) {
            rules.push(d);
        }
    }
    rules.join(",")
}

/// The environment Claude Code runs with: `base` (the login shell's) with the
/// fixed changes and the chosen login.
pub fn env(
    base: impl IntoIterator<Item = (String, String)>,
    login: &Login,
) -> BTreeMap<String, String> {
    let mut env: BTreeMap<String, String> = base.into_iter().collect();
    // node reads the macOS keychain on start when this is set, which the
    // sandbox blocks.
    env.remove("NODE_USE_SYSTEM_CA");
    for k in RUN_CHOICE_ENV {
        env.remove(k);
    }
    env.insert("ENABLE_CLAUDEAI_MCP_SERVERS".into(), "false".into());
    // No command it runs sees the token or any other secret-looking variable.
    env.insert(SCRUB_ENV.into(), "1".into());
    match login {
        Login::DevSpace { token, config, .. } => {
            // The account's token, not an API key the user's shell may have.
            env.insert(TOKEN_ENV.into(), token.clone());
            env.insert(
                "CLAUDE_CONFIG_DIR".into(),
                config.to_string_lossy().into_owned(),
            );
            env.remove("ANTHROPIC_API_KEY");
            env.remove("ANTHROPIC_AUTH_TOKEN");
        }
        Login::Folder { dir, .. } => {
            env.insert(
                "CLAUDE_CONFIG_DIR".into(),
                dir.to_string_lossy().into_owned(),
            );
        }
        Login::Normal => {}
    }
    env
}

#[cfg(test)]
mod tests {
    use super::*;

    fn launch(mode: Mode) -> Launch {
        Launch {
            prompt: "hello".into(),
            resume: None,
            model: None,
            effort: None,
            settings: "{}".into(),
            mcp: None,
            plugins: Vec::new(),
            mode,
            tools: None,
            add_dirs: Vec::new(),
            allowed: "Read".into(),
            disallowed: String::new(),
            system_prompt: None,
            max_turns: Some(3),
            partial_messages: false,
        }
    }

    fn after(a: &[String], flag: &str) -> String {
        let i = a.iter().position(|x| x == flag).unwrap();
        a[i + 1].clone()
    }

    /// Whatever the caller chooses, the fixed guardrails are on the line.
    #[test]
    fn every_launch_carries_the_fixed_guardrails() {
        for mode in [Mode::AcceptEdits, Mode::DontAsk] {
            let mut l = launch(mode);
            l.resume = Some("s-1".into());
            l.disallowed = "Write,Bash(rm:*)".into();
            let a = l.args();
            assert_eq!(&a[..4], ["--resume", "s-1", "-p", "hello"]);
            assert_eq!(after(&a, "--setting-sources"), "user");
            assert!(a.contains(&"--strict-mcp-config".to_string()));
            assert_eq!(after(&a, "--output-format"), "stream-json");
            let refused = after(&a, "--disallowedTools");
            assert!(refused.starts_with("Write,Bash(rm:*),"));
            for d in DENIED_TOOLS {
                assert_eq!(refused.split(',').filter(|r| r == d).count(), 1, "{d}");
            }
        }
        // A caller that already lists them doesn't get them twice.
        let mut l = launch(Mode::DontAsk);
        l.disallowed = DENIED_TOOLS.join(",");
        assert_eq!(
            after(&l.args(), "--disallowedTools"),
            DENIED_TOOLS.join(",")
        );
    }

    #[test]
    fn the_environment_scrubs_and_logs_in_as_chosen() {
        let base = [
            ("PATH", "/bin"),
            ("NODE_USE_SYSTEM_CA", "1"),
            ("CLAUDE_ACCOUNT", "work"),
            ("ANTHROPIC_API_KEY", "sk-shell"),
        ]
        .map(|(k, v)| (k.to_string(), v.to_string()));
        let devspace = Login::DevSpace {
            name: "work".into(),
            token: "tok".into(),
            config: PathBuf::from("/cfg/work"),
        };
        let env = env(base.clone(), &devspace);
        assert_eq!(env.get("PATH").map(String::as_str), Some("/bin"));
        assert_eq!(env.get(SCRUB_ENV).map(String::as_str), Some("1"));
        assert_eq!(
            env.get("ENABLE_CLAUDEAI_MCP_SERVERS").map(String::as_str),
            Some("false")
        );
        assert_eq!(env.get(TOKEN_ENV).map(String::as_str), Some("tok"));
        assert_eq!(
            env.get("CLAUDE_CONFIG_DIR").map(String::as_str),
            Some("/cfg/work")
        );
        for gone in ["NODE_USE_SYSTEM_CA", "CLAUDE_ACCOUNT", "ANTHROPIC_API_KEY"] {
            assert!(!env.contains_key(gone), "{gone}");
        }
        // The normal login keeps the shell's own key, and still scrubs.
        let normal = super::env(base, &Login::Normal);
        assert_eq!(
            normal.get("ANTHROPIC_API_KEY").map(String::as_str),
            Some("sk-shell")
        );
        assert_eq!(normal.get(SCRUB_ENV).map(String::as_str), Some("1"));
        assert!(!normal.contains_key(TOKEN_ENV));
    }
}
