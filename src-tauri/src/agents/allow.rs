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
    /// Rules Allow would add to the agent's extra tools.
    pub offers: Vec<Offer>,
    /// Why it stays refused, when nothing can be offered.
    pub locked: Option<String>,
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
    for part in split.split(command) {
        let mut words = part
            .split_whitespace()
            .map(|w| {
                w.trim_start_matches(['(', '{', '!'])
                    .trim_matches(['"', '\''])
            })
            .filter(|w| !w.is_empty())
            .skip_while(|w| assign.is_match(w) || ["time", "env", "nohup"].contains(w));
        let Some(program) = words.next() else {
            continue;
        };
        if program == "cd" || !name.is_match(program) {
            continue;
        }
        let program = if program == "git" {
            match words.find(|w| !w.starts_with('-')) {
                Some(sub) if name.is_match(sub) => format!("git {sub}"),
                _ => continue,
            }
        } else {
            program.to_string()
        };
        if !found.contains(&program) {
            found.push(program);
        }
    }
    found
}

/// What Allow offers for each refused call, given the agent's settings and
/// the files it may never read.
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
        let mut item = Refused {
            tool: tool.clone(),
            detail: input["command"]
                .as_str()
                .or(path)
                .or_else(|| input["pattern"].as_str())
                .map(shorten),
            offers: Vec::new(),
            locked: None,
        };
        match tool.as_str() {
            t if DENIED_TOOLS.contains(&t) => {
                item.locked = Some("The web and timers are never allowed.".into());
            }
            "Bash" => {
                let command = input["command"].as_str().unwrap_or_default();
                let mut never = Vec::new();
                for p in programs(command) {
                    let rule = format!("Bash({p}:*)");
                    if base.contains(&rule.as_str()) {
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
                    item.locked = Some(if never.is_empty() {
                        "Nothing in it can be allowed on its own: try telling the skill to use Read, Grep or Glob.".into()
                    } else {
                        format!(
                            "{} deletes, escalates or reaches the network, so it's never allowed.",
                            never.join(", ")
                        )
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
        // One entry per command or tool, however often it was tried.
        if !out
            .iter()
            .any(|o| o.tool == item.tool && o.detail == item.detail)
        {
            out.push(item);
        }
    }
    out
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
