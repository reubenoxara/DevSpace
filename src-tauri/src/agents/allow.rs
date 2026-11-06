//! What Allow offers for a runner agent's refused calls: a rule for its
//! extra tools, or the reason it stays refused. Reading secret files, the
//! web, timers and anything that deletes, escalates or reaches the network
//! stay padlocked whatever is allowed.

use std::fs;
use std::io::Read;
use std::path::Path;
use std::sync::OnceLock;

use regex::Regex;
use serde::Serialize;
use serde_json::Value;
use specta::Type;

use super::run::{DENIED_TOOLS, EDIT_TOOLS, READ_ONLY_TOOLS, RUN_REFUSALS};
use super::{AgentDef, Permissions, Workspace};

/// Largest `refusals.json` read.
const MAX_FILE: u64 = 1024 * 1024;

/// Programs Allow never offers: they delete, escalate, or reach the network.
const NEVER: &[&str] = &[
    "sudo",
    "su",
    "rm",
    "rmdir",
    "curl",
    "wget",
    "ssh",
    "scp",
    "sftp",
    "rsync",
    "nc",
    "ncat",
    "telnet",
    "osascript",
    "security",
    "open",
    "launchctl",
    "chmod",
    "chown",
    "dd",
];

/// git commands Allow never offers.
const NEVER_GIT: &[&str] = &[
    "push", "remote", "config", "clean", "reset", "fetch", "pull",
];

/// Programs that run whatever code they're given (still inside the sandbox).
const ANY_CODE: &[&str] = &[
    "python", "python3", "node", "ruby", "perl", "bash", "sh", "zsh", "deno", "bun", "npx", "eval",
    "xargs", "php",
];

/// A refused call of a run, with what Allow offers for it.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Refused {
    pub tool: String,
    /// The command or path it was refused, shortened.
    pub detail: Option<String>,
    /// How many times it was refused in the run.
    pub count: u32,
    /// Which agents made it: `main`, or a sub-agent's role
    /// (`devspace-agent:research`), each once.
    pub agents: Vec<String>,
    /// Rules Allow would add to the agent's extra tools.
    pub offers: Vec<Offer>,
    /// A plugin's script it ran, which ticking in Plugins allows by its path.
    pub script: Option<RefusedScript>,
    /// Why it stays refused, when nothing can be offered.
    pub locked: Option<String>,
}

/// A plugin script a refused call ran.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RefusedScript {
    pub plugin: String,
    /// `skills/security-audit/validate-findings.cjs`.
    pub id: String,
    /// Already ticked in the agent's Plugins (allowed since the run).
    pub ticked: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Offer {
    /// A Claude Code permission rule, e.g. `Bash(wc:*)`.
    pub rule: String,
    /// Already in the agent's extra tools (allowed since the run).
    pub allowed: bool,
    /// Something to know before allowing it.
    pub caution: Option<String>,
}

/// A run's refused calls, for its page.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RunRefusals {
    pub project_id: String,
    pub agent_id: String,
    pub agent_name: String,
    pub refused: Vec<Refused>,
}

/// The refused calls a run kept (`refusals.json` in its folder): none when
/// it kept none. Never read through a symbolic link.
pub fn read_kept(run_dir: &Path) -> std::io::Result<Vec<Value>> {
    let path = run_dir.join(RUN_REFUSALS);
    match fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_file() => {
            let mut text = String::new();
            fs::File::open(&path)?
                .take(MAX_FILE)
                .read_to_string(&mut text)?;
            Ok(serde_json::from_str::<Vec<Value>>(&text).unwrap_or_default())
        }
        Ok(_) => Ok(Vec::new()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

fn shorten(s: &str) -> String {
    let s = s.trim();
    match s.char_indices().nth(300) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s.to_string(),
    }
}

/// The programs a shell command runs, e.g. `cd x; wc -l *` → `wc`, and
/// `git` with its command: `git ls-files`.
pub fn programs(command: &str) -> Vec<String> {
    static SPLIT: OnceLock<Regex> = OnceLock::new();
    static NAME: OnceLock<Regex> = OnceLock::new();
    static ASSIGN: OnceLock<Regex> = OnceLock::new();
    let split = SPLIT.get_or_init(|| Regex::new(r"&&|\|\||[;|\n]").expect("valid regex"));
    let name = NAME.get_or_init(|| Regex::new(r"^[A-Za-z0-9._+-]+$").expect("valid regex"));
    let assign =
        ASSIGN.get_or_init(|| Regex::new(r"^[A-Za-z_][A-Za-z0-9_]*=").expect("valid regex"));
    let mut found: Vec<String> = Vec::new();
    let tidy = |w: &str| {
        w.trim_start_matches(['(', '{', '!'])
            .trim_matches(['"', '\''])
            .to_string()
    };
    for part in split.split(command) {
        let mut words = part
            .split_whitespace()
            .filter(|w| !tidy(w).is_empty())
            .skip_while(|w| {
                let w = tidy(w);
                assign.is_match(&w) || ["time", "env", "nohup"].contains(&w.as_str())
            });
        let Some(program) = words.next().map(tidy) else {
            continue;
        };
        if program == "cd" || !name.is_match(&program) {
            continue;
        }
        let program = if program == "git" {
            match git_command(words) {
                Some(sub) if name.is_match(&sub) => format!("git {sub}"),
                _ => continue,
            }
        } else {
            program
        };
        if !found.contains(&program) {
            found.push(program);
        }
    }
    found
}

/// git's command among its words, past its own options: `-C <folder>` and
/// `-c <key=value>` take a value, which may be quoted with spaces in it
/// (`git -C "/a b/wt" log` → `log`).
fn git_command<'a>(words: impl Iterator<Item = &'a str>) -> Option<String> {
    let mut value = false;
    let mut quote: Option<char> = None;
    for w in words {
        if let Some(q) = quote {
            if w.ends_with(q) {
                quote = None;
            }
            continue;
        }
        if value {
            value = false;
            if let Some(q) = w.chars().next().filter(|c| matches!(c, '"' | '\''))
                && (w.len() == 1 || !w.ends_with(q))
            {
                quote = Some(q);
            }
            continue;
        }
        if w == "-C" || w == "-c" {
            value = true;
        } else if !w.starts_with('-') {
            return Some(w.trim_matches(['"', '\'']).to_string());
        }
    }
    None
}

/// A plugin script a command runs from a run's copy of its plugin
/// (`…/out/.plugins-<pid>/<plugin>/skills/x/check.cjs`), as (plugin, id).
pub(super) fn plugin_script(command: &str) -> Option<(String, String)> {
    let at = command.find("/.plugins-")?;
    let rest = &command[at + "/.plugins-".len()..];
    let rest = rest.trim_start_matches(|c: char| c.is_ascii_digit());
    let rest = rest.strip_prefix('/')?;
    let path = rest
        .split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '`' | ';' | '|' | '&'))
        .next()?;
    let (plugin, id) = path.split_once('/')?;
    let ext = id.rsplit_once('.').map(|(_, e)| e)?;
    let ok = id.starts_with("skills/")
        && !id.split('/').any(|p| p.is_empty() || p == ".." || p == ".")
        && super::tools::EXTENSIONS.contains(&ext);
    ok.then(|| (plugin.to_string(), id.to_string()))
}

/// What Allow offers for each refused call, given the agent's settings and
/// the files it may never read. Calls with the same command are one entry,
/// with how often they were refused and which agents made them.
pub fn offers(def: &AgentDef, refusals: &[Value], deny: &[String]) -> Vec<Refused> {
    let mut base: Vec<&str> = READ_ONLY_TOOLS.to_vec();
    if def.permissions == Permissions::Edit {
        base.extend(EDIT_TOOLS);
    }
    let allowed = |rule: &str| def.extra_tools.iter().any(|t| t == rule);
    let read_only =
        def.workspace == Workspace::ReadOnly || def.permissions == Permissions::ReadOnly;
    let mut out: Vec<Refused> = Vec::new();

    for r in refusals {
        let tool = r["tool"].as_str().unwrap_or_default().to_string();
        let input = &r["input"];
        let path = input["file_path"]
            .as_str()
            .or_else(|| input["path"].as_str())
            .or_else(|| input["notebook_path"].as_str());
        let agent = r["agent"].as_str().unwrap_or("main").to_string();
        let mut item = Refused {
            tool: tool.clone(),
            detail: input["command"]
                .as_str()
                .or(path)
                .or_else(|| input["pattern"].as_str())
                .map(shorten),
            count: 1,
            agents: vec![agent],
            offers: Vec::new(),
            script: None,
            locked: None,
        };
        match tool.as_str() {
            t if DENIED_TOOLS.contains(&t) => {
                item.locked = Some("The web and timers are never allowed.".into());
            }
            "Bash" => {
                let command = input["command"].as_str().unwrap_or_default();
                // A plugin's script: ticked in Plugins, it's allowed by its
                // path in every run, so nothing broader is offered for it.
                if let Some((plugin, id)) = plugin_script(command)
                    && def.plugins.iter().any(|u| u.name == plugin)
                {
                    let ticked = def
                        .plugins
                        .iter()
                        .any(|u| u.name == plugin && u.tools.contains(&id));
                    item.script = Some(RefusedScript { plugin, id, ticked });
                    push(&mut out, item);
                    continue;
                }
                let mut never = Vec::new();
                let mut already = Vec::new();
                for p in programs(command) {
                    let rule = format!("Bash({p}:*)");
                    if base.contains(&rule.as_str()) {
                        already.push(p);
                        continue;
                    }
                    let first = p.split(' ').next().unwrap_or_default();
                    let git_sub = p.strip_prefix("git ");
                    if NEVER.contains(&first) || git_sub.is_some_and(|s| NEVER_GIT.contains(&s)) {
                        never.push(p);
                        continue;
                    }
                    item.offers.push(Offer {
                        allowed: allowed(&rule),
                        caution: ANY_CODE.contains(&first).then(|| {
                            format!("{first} runs whatever code it's given, though still inside the sandbox. Often Read or Grep would do.")
                        }),
                        rule,
                    });
                }
                if item.offers.is_empty() {
                    item.locked = Some(if !never.is_empty() {
                        format!(
                            "{} deletes, escalates or reaches the network, so it's never allowed.",
                            never.join(", ")
                        )
                    } else if !already.is_empty() && command.contains("git -C") {
                        format!(
                            "{} is allowed; naming the worktree with `git -C` is too, from the next run.",
                            already.join(", ")
                        )
                    } else if !already.is_empty() {
                        format!(
                            "{} is already allowed: it was refused for something else in the command, e.g. a folder outside the worktree.",
                            already.join(", ")
                        )
                    } else {
                        "Nothing in it can be allowed on its own: try telling the skill to use Read, Grep or Glob.".into()
                    });
                }
            }
            "Read" | "Glob" | "Grep" | "LS" | "NotebookRead" => {
                let secret = path.is_some_and(|p| {
                    let p = p.trim_end_matches('/');
                    deny.iter()
                        .any(|d| p == d || p.starts_with(&format!("{d}/")))
                });
                item.locked = Some(if secret {
                    "Secret files are never readable, whatever is allowed.".into()
                } else {
                    "Reads outside the worktree and the agent's folders stay refused.".into()
                });
            }
            "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => {
                item.locked = Some(if read_only {
                    "This agent changes nothing. To let it edit, set Workspace and Permissions in Settings.".into()
                } else {
                    "Writes outside its worktree stay refused.".into()
                });
            }
            t if t.starts_with("mcp__devspace__") => {
                item.locked = Some("Tick that read under Settings › Connectors.".into());
            }
            t if t.starts_with("mcp__") => {
                item.locked = Some("Only DevSpace's connectors load: no other MCP servers.".into());
            }
            // A built-in sub-agent refused because the agent hands work only
            // to named ones.
            "Agent" => match input["subagent_type"].as_str().filter(|t| !t.is_empty()) {
                Some(t) => {
                    item.detail = Some(shorten(t));
                    let rule = format!("Agent({t})");
                    item.offers.push(Offer {
                        allowed: allowed(&rule),
                        caution: Some(format!(
                            "{t} is one of Claude Code's own sub-agents, so its work shows under its own name rather than a role of this agent's. A named sub-agent for the job is often better."
                        )),
                        rule,
                    });
                }
                None => item.locked = Some("The log doesn't name the sub-agent.".into()),
            },
            "" => item.locked = Some("The log doesn't name the tool.".into()),
            t => item.offers.push(Offer {
                rule: t.to_string(),
                allowed: allowed(t),
                caution: None,
            }),
        }
        push(&mut out, item);
    }
    out
}

/// Adds a refused call, or counts it with the entry for the same command or
/// tool, however often it was tried and by whichever agents.
fn push(out: &mut Vec<Refused>, item: Refused) {
    match out
        .iter_mut()
        .find(|o| o.tool == item.tool && o.detail == item.detail)
    {
        Some(o) => {
            o.count += 1;
            for a in item.agents {
                if !o.agents.contains(&a) {
                    o.agents.push(a);
                }
            }
        }
        None => out.push(item),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn def(json: &str) -> AgentDef {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn finds_the_programs_a_command_runs() {
        assert_eq!(
            programs("cd web/app; wc -l *; cat a | head -5"),
            ["wc", "cat", "head"]
        );
        assert_eq!(
            programs("FOO=1 time git --no-pager ls-files src && git log -1"),
            ["git ls-files", "git log"]
        );
        assert_eq!(programs("python3 -I -c \"import json\""), ["python3"]);
        assert_eq!(programs("./run.sh && $(evil)"), Vec::<String>::new());
    }

    #[test]
    fn offers_a_refused_built_in_sub_agent_by_name() {
        let d = def(r#"{"name":"Audit","onlyNamedSubagents":true,"extraTools":["Agent(Plan)"]}"#);
        let refused = offers(
            &d,
            &[
                json!({ "tool": "Agent", "input": { "subagent_type": "Explore" } }),
                json!({ "tool": "Agent", "input": { "subagent_type": "Plan" } }),
                json!({ "tool": "Agent", "input": {} }),
            ],
            &[],
        );
        assert_eq!(refused[0].detail.as_deref(), Some("Explore"));
        assert_eq!(refused[0].offers[0].rule, "Agent(Explore)");
        assert!(!refused[0].offers[0].allowed);
        assert!(refused[0].offers[0].caution.is_some());
        assert!(refused[1].offers[0].allowed, "allowed since the run");
        assert!(refused[2].offers.is_empty() && refused[2].locked.is_some());
    }

    #[test]
    fn offers_rules_and_padlocks_the_rest() {
        let d = def(r#"{"name":"Triage","extraTools":["Bash(head:*)"]}"#);
        let deny = vec!["/Users/me/Agents/jira-pickup/clients/acme.env".to_string()];
        let refused = offers(
            &d,
            &[
                json!({ "tool": "Bash", "input": { "command": "cd src; wc -l *; head a.ts; git log -1" } }),
                json!({ "tool": "Bash", "input": { "command": "cd src; wc -l *; head a.ts; git log -1" } }),
                json!({ "tool": "Bash", "input": { "command": "python3 -c 'x'" } }),
                json!({ "tool": "Bash", "input": { "command": "curl https://x && git push" } }),
                json!({ "tool": "Read", "input": { "file_path": "/Users/me/Agents/jira-pickup/clients/acme.env" } }),
                json!({ "tool": "Edit", "input": { "file_path": "/wt/a.ts" } }),
                json!({ "tool": "WebFetch", "input": { "url": "https://x" } }),
                json!({ "tool": "mcp__devspace__figma_image", "input": {} }),
            ],
            &deny,
        );
        assert_eq!(refused.len(), 7, "the repeated command is listed once");

        let rules: Vec<(&str, bool)> = refused[0]
            .offers
            .iter()
            .map(|o| (o.rule.as_str(), o.allowed))
            .collect();
        // git log is already allowed, head was allowed since the run.
        assert_eq!(rules, [("Bash(wc:*)", false), ("Bash(head:*)", true)]);
        assert!(refused[1].offers[0].caution.is_some());
        assert!(
            refused[2]
                .locked
                .as_deref()
                .unwrap()
                .contains("curl, git push")
        );
        assert!(
            refused[3]
                .locked
                .as_deref()
                .unwrap()
                .starts_with("Secret files")
        );
        assert!(
            refused[4]
                .locked
                .as_deref()
                .unwrap()
                .contains("changes nothing")
        );
        assert!(
            refused[5]
                .locked
                .as_deref()
                .unwrap()
                .contains("never allowed")
        );
        assert!(refused[6].locked.as_deref().unwrap().contains("Connectors"));
    }

    #[test]
    fn finds_git_s_command_past_a_quoted_folder() {
        assert_eq!(
            programs(r#"git -C "/Users/me/Library/Application Support/wt" log --oneline -5"#),
            ["git log"]
        );
        assert_eq!(
            programs("git -C '/a b/c d' --no-pager show HEAD"),
            ["git show"]
        );
        assert_eq!(
            programs("git -C /wt -c core.pager=cat ls-files"),
            ["git ls-files"]
        );
    }

    #[test]
    fn counts_each_command_once_with_the_agents_that_made_it() {
        let d = def(
            r#"{"name":"Audit","plugins":[{"name":"kit","tools":["skills/audit/ledger.cjs"]}]}"#,
        );
        let git = r#"git -C "/data/wt" show --stat HEAD"#;
        let node = "node /a/out/.plugins-42/kit/skills/audit/validate.cjs out.json";
        let refused = offers(
            &d,
            &[
                json!({ "tool": "Bash", "input": { "command": git }, "agent": "devspace-agent:research" }),
                json!({ "tool": "Bash", "input": { "command": git }, "agent": "devspace-agent:general" }),
                json!({ "tool": "Bash", "input": { "command": git }, "agent": "devspace-agent:research" }),
                json!({ "tool": "Bash", "input": { "command": node } }),
                json!({ "tool": "Bash", "input": { "command": node } }),
                json!({ "tool": "Bash", "input": { "command": "node /a/out/.plugins-7/kit/skills/audit/ledger.cjs" } }),
                json!({ "tool": "Bash", "input": { "command": "node /a/out/.plugins-7/other/skills/x/y.cjs" } }),
            ],
            &[],
        );
        assert_eq!(refused.len(), 4);
        assert_eq!(refused.iter().map(|r| r.count).sum::<u32>(), 7);

        // A sub-agent's git read naming the worktree: allowed from now on.
        assert_eq!(refused[0].count, 3);
        assert_eq!(
            refused[0].agents,
            ["devspace-agent:research", "devspace-agent:general"]
        );
        assert!(refused[0].offers.is_empty());
        assert!(refused[0].locked.as_deref().unwrap().contains("git -C"));

        // A plugin's script: tick it, rather than allowing all of node.
        assert_eq!(refused[1].count, 2);
        assert_eq!(refused[1].agents, ["main"]);
        assert_eq!(
            refused[1].script,
            Some(RefusedScript {
                plugin: "kit".into(),
                id: "skills/audit/validate.cjs".into(),
                ticked: false,
            })
        );
        assert!(refused[1].offers.is_empty() && refused[1].locked.is_none());
        assert!(
            refused[2].script.as_ref().unwrap().ticked,
            "ticked since the run"
        );
        // Not one of the agent's plugins: node itself, with its caution.
        assert!(refused[3].script.is_none());
        assert_eq!(refused[3].offers[0].rule, "Bash(node:*)");
        assert_eq!(
            plugin_script("node /x/.plugins-1/kit/skills/../../../etc/x.js"),
            None
        );
    }

    #[test]
    fn reads_what_a_run_kept() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(read_kept(tmp.path()).unwrap().is_empty());
        fs::write(
            tmp.path().join(RUN_REFUSALS),
            r#"[{"tool":"Bash","input":{}}]"#,
        )
        .unwrap();
        assert_eq!(read_kept(tmp.path()).unwrap().len(), 1);
        let other = tmp.path().join("other");
        fs::create_dir(&other).unwrap();
        std::os::unix::fs::symlink(tmp.path().join(RUN_REFUSALS), other.join(RUN_REFUSALS))
            .unwrap();
        assert!(read_kept(&other).unwrap().is_empty());
    }
}
