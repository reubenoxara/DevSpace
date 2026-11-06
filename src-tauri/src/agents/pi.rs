//! The pi harness: runs a runner agent with pi (`pi --print --mode json`)
//! instead of Claude Code, its model requests going through Claude Code on the
//! user's subscription (`pi-claude-code`, provider `claude-code`), so no API
//! key ever enters the agent's process.
//!
//! pi has no sandbox or permissions of its own, so each run gets a DevSpace
//! extension that, before every tool call, runs `bash` commands inside
//! DevSpace's sandbox profile (`sandbox.rs`) without any secret-looking
//! variable in their environment (the Claude account's token among them),
//! refuses reading the deny list, and refuses writing outside the agent's own
//! folders. pi itself and its
//! Claude Code child stay outside the sandbox, since the child reads the
//! login.
//!
//! pi's JSON events are translated into Claude Code's `stream-json` shape as
//! they arrive, so the Agent view, Spend, Allow and the canvas read pi runs
//! the same way.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::AgentDef;

/// Where `pi install https://github.com/earendil-works/pi-claude-code` puts it.
pub fn claude_code_extension(home: &Path) -> PathBuf {
    home.join(".pi/agent/git/github.com/earendil-works/pi-claude-code/src/index.ts")
}

/// Variables taken out of every command's environment even when their names
/// don't look secret.
pub const ALWAYS_UNSET: &[&str] = &[
    "CLAUDE_CODE_OAUTH_TOKEN",
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_AUTH_TOKEN",
];

/// The reason a refused call carries, which the translator turns into a
/// refusal Allow can offer.
pub const REFUSED: &str = "DevSpace refused this:";

/// The extension that holds pi's tools to the guardrails, as TypeScript.
pub fn extension(profile_file: &Path, deny: &[String], writable: &[PathBuf], cwd: &Path) -> String {
    let config = json!({
        "profile": profile_file,
        "deny": deny.iter().map(|d| json!({
            "re": super::sandbox::path_regex(d),
            "dir": super::sandbox::literal_dir(d),
        })).collect::<Vec<_>>(),
        "writable": writable,
        "cwd": cwd,
        "sandboxExec": super::sandbox::SANDBOX_EXEC,
        "refused": REFUSED,
        "secretWords": crate::runs::redact::SECRET_WORDS,
        "alwaysUnset": ALWAYS_UNSET,
    });
    format!(
        r#"// Written by DevSpace for one run. Holds pi's tools to the guardrails.
import {{ resolve }} from "node:path";

const CONFIG = {config};

const quote = (s: string) => "'" + s.replace(/'/g, "'\\''") + "'";
// Every secret-looking variable pi has (its Claude account's token among
// them), as DevSpace masks them, is taken out of each command's environment.
const SECRET = new RegExp(CONFIG.secretWords.join("|"), "i");
const unset = () =>
  [...new Set([...CONFIG.alwaysUnset, ...Object.keys(process.env).filter((k) => SECRET.test(k))])]
    .filter((k) => /^[A-Za-z_][A-Za-z0-9_]*$/.test(k))
    .map((k) => `-u ${{k}}`)
    .join(" ");
const inside = (p: string, dir: string) => p === dir || p.startsWith(dir.endsWith("/") ? dir : dir + "/");
const full = (p: unknown) => resolve(CONFIG.cwd, typeof p === "string" ? p : ".");

export default function (pi: any) {{
  pi.on("tool_call", async (event: any) => {{
    const input = event.input ?? {{}};
    const name = String(event.toolName);
    if (name === "bash") {{
      input.command = `/usr/bin/env ${{unset()}} ${{CONFIG.sandboxExec}} -f ${{quote(CONFIG.profile)}} /bin/bash -c ${{quote(String(input.command ?? ""))}}`;
      return;
    }}
    const path = full(input.path ?? input.file_path);
    if (["read", "grep", "find", "ls"].includes(name)) {{
      if (CONFIG.deny.some((d: any) => new RegExp(d.re).test(path))) {{
        return {{ block: true, reason: `${{CONFIG.refused}} secret files are never readable.` }};
      }}
      // grep reads every file under its folder, outside the sandbox.
      if (name === "grep" && CONFIG.deny.some((d: any) => inside(d.dir, path))) {{
        return {{ block: true, reason: `${{CONFIG.refused}} this folder holds secret files; search a folder inside it, or use bash.` }};
      }}
      return;
    }}
    if (["edit", "write"].includes(name)) {{
      if (!CONFIG.writable.some((d: string) => inside(path, d))) {{
        return {{ block: true, reason: `${{CONFIG.refused}} writes go only to the agent's own folders.` }};
      }}
      return;
    }}
    return {{ block: true, reason: `${{CONFIG.refused}} ${{name}} isn't one of this agent's tools.` }};
  }});
}}
"#
    )
}

/// The model pi asks Claude Code for when nothing names one.
pub const DEFAULT_MODEL: &str = "opus";

/// pi's command line for a run, with the model and effort it chose.
pub fn args(
    def: &AgentDef,
    model: &str,
    effort: Option<&str>,
    extensions: &[PathBuf],
    skills: &[PathBuf],
    prompt: &str,
) -> Vec<String> {
    let mut a: Vec<String> = vec![
        "--print".into(),
        "--mode".into(),
        "json".into(),
        "--no-session".into(),
        // Nothing of the user's own pi setup: only what DevSpace names.
        "--no-extensions".into(),
        "--no-skills".into(),
        "--no-prompt-templates".into(),
        "--no-context-files".into(),
        "--no-mcp".into(),
        "--no-approve".into(),
        "--provider".into(),
        "claude-code".into(),
        "--model".into(),
        model.to_string(),
    ];
    if let Some(e) = effort {
        a.extend(["--thinking".into(), e.to_string()]);
    }
    let tools = if def.permissions == super::Permissions::Edit {
        "read,bash,edit,write,grep,find,ls"
    } else {
        // Write stays, for the report; the extension keeps it to the
        // agent's own folders.
        "read,bash,write,grep,find,ls"
    };
    a.extend(["--tools".into(), tools.into()]);
    for e in extensions {
        a.extend(["--extension".into(), e.to_string_lossy().into_owned()]);
    }
    for s in skills {
        a.extend(["--skill".into(), s.to_string_lossy().into_owned()]);
    }
    a.push("--".into());
    a.push(prompt.into());
    a
}

/// Turns pi's JSON events into Claude Code `stream-json` lines.
#[derive(Default)]
pub struct Translator {
    session: Option<String>,
    turns: u64,
    cost: f64,
    errored: bool,
    /// Tool calls by id, for refusals.
    calls: std::collections::HashMap<String, (String, Value)>,
    refusals: Vec<Value>,
}

fn iso(ms: Option<i64>) -> Option<String> {
    ms.map(|m| super::connect::iso_utc(m / 1000))
}

fn text_of(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|p| p["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

impl Translator {
    /// The Claude Code lines for one pi event (none for most).
    pub fn line(&mut self, event: &Value) -> Vec<Value> {
        match event["type"].as_str().unwrap_or_default() {
            "session" => {
                self.session = event["id"].as_str().map(String::from);
                vec![json!({
                    "type": "system", "subtype": "init",
                    "session_id": self.session, "timestamp": event["timestamp"],
                    "harness": "pi",
                })]
            }
            "message_end" => {
                let m = &event["message"];
                let at = iso(m["timestamp"].as_i64());
                match m["role"].as_str() {
                    Some("assistant") => {
                        self.turns += 1;
                        let u = &m["usage"];
                        self.cost += u["cost"]["total"].as_f64().unwrap_or(0.0);
                        if m["stopReason"] == "error" {
                            self.errored = true;
                        }
                        let content: Vec<Value> = m["content"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|b| match b["type"].as_str() {
                                Some("text") => Some(json!({ "type": "text", "text": b["text"] })),
                                Some("toolCall") => {
                                    let id = b["id"].as_str().unwrap_or_default().to_string();
                                    let name = b["name"].as_str().unwrap_or_default().to_string();
                                    self.calls
                                        .insert(id.clone(), (name.clone(), b["arguments"].clone()));
                                    Some(json!({
                                        "type": "tool_use", "id": id,
                                        "name": claude_name(&name), "input": b["arguments"],
                                    }))
                                }
                                _ => None,
                            })
                            .collect();
                        vec![json!({
                            "type": "assistant",
                            "parent_tool_use_id": null,
                            "timestamp": at,
                            "message": {
                                "id": m["responseId"].as_str().map(String::from)
                                    .unwrap_or_else(|| format!("pi-{}", self.turns)),
                                "model": m["model"],
                                "content": content,
                                "usage": {
                                    "input_tokens": u["input"],
                                    "output_tokens": u["output"],
                                    "cache_read_input_tokens": u["cacheRead"],
                                    "cache_creation_input_tokens": u["cacheWrite"],
                                },
                            },
                        })]
                    }
                    Some("toolResult") => {
                        let id = m["toolCallId"].as_str().unwrap_or_default().to_string();
                        let text = text_of(&m["content"]);
                        if text.contains(REFUSED)
                            && let Some((name, input)) = self.calls.get(&id)
                        {
                            self.refusals.push(json!({
                                "tool_name": claude_name(name),
                                "tool_use_id": id,
                                "tool_input": input,
                            }));
                        }
                        vec![json!({
                            "type": "user",
                            "timestamp": at,
                            "message": { "role": "user", "content": [{
                                "type": "tool_result", "tool_use_id": id,
                                "content": text, "is_error": m["isError"],
                            }]},
                        })]
                    }
                    _ => Vec::new(),
                }
            }
            "agent_settled" => {
                if event["aborted"] == true {
                    self.errored = true;
                }
                vec![self.result()]
            }
            _ => Vec::new(),
        }
    }

    /// The closing `result` line, with cost, turns and refusals.
    pub fn result(&self) -> Value {
        json!({
            "type": "result",
            "subtype": if self.errored { "error" } else { "success" },
            "is_error": self.errored,
            "num_turns": self.turns,
            "total_cost_usd": self.cost,
            "session_id": self.session,
            "permission_denials": self.refusals,
        })
    }
}

/// pi's tool names as Claude Code's, so the Agent view groups them alike.
fn claude_name(pi: &str) -> String {
    match pi {
        "read" => "Read",
        "bash" => "Bash",
        "edit" => "Edit",
        "write" => "Write",
        "grep" => "Grep",
        "find" => "Glob",
        "ls" => "LS",
        other => other,
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translates_pi_events_into_claude_code_lines() {
        let mut t = Translator::default();
        let events = [
            json!({"type":"session","version":3,"id":"s1","timestamp":"2026-11-05T10:00:00.000Z"}),
            json!({"type":"agent_start"}),
            json!({"type":"message_end","message":{"role":"assistant","model":"claude-opus-5-5","timestamp":1_762_336_800_000_i64,
                "usage":{"input":10,"output":5,"cacheRead":0,"cacheWrite":0,"totalTokens":15,"cost":{"total":0.25}},
                "stopReason":"toolUse",
                "content":[{"type":"text","text":"Looking"},{"type":"toolCall","id":"c1","name":"read","arguments":{"path":"src/a.ts"}},
                           {"type":"toolCall","id":"c2","name":"read","arguments":{"path":"/x/acme.env"}}]}}),
            json!({"type":"message_end","message":{"role":"toolResult","toolCallId":"c1","isError":false,"content":[{"type":"text","text":"code"}],"timestamp":1_762_336_801_000_i64}}),
            json!({"type":"message_end","message":{"role":"toolResult","toolCallId":"c2","isError":true,"content":"DevSpace refused this: secret files are never readable.","timestamp":1_762_336_801_000_i64}}),
            json!({"type":"message_end","message":{"role":"assistant","model":"claude-opus-5-5","timestamp":1_762_336_802_000_i64,
                "usage":{"input":10,"output":5,"cacheRead":0,"cacheWrite":0,"totalTokens":15,"cost":{"total":0.5}},
                "stopReason":"stop","content":[{"type":"text","text":"Done"}]}}),
            json!({"type":"agent_settled","aborted":false}),
        ];
        let lines: Vec<Value> = events.iter().flat_map(|e| t.line(e)).collect();
        assert_eq!(lines[0]["type"], "system");
        assert_eq!(lines[1]["message"]["content"][1]["name"], "Read");
        assert_eq!(lines[1]["timestamp"], "2025-11-05T10:00:00Z");
        let result = lines.last().unwrap();
        assert_eq!(result["type"], "result");
        assert_eq!(result["num_turns"], 2);
        assert!((result["total_cost_usd"].as_f64().unwrap() - 0.75).abs() < 1e-9);
        assert_eq!(result["permission_denials"][0]["tool_name"], "Read");
        assert_eq!(
            result["permission_denials"][0]["tool_input"]["path"],
            "/x/acme.env"
        );

        // The translated log reads like a Claude Code one.
        let log: String = lines.iter().map(|l| format!("{l}\n")).collect();
        let session = crate::agentlogs::parse(&log);
        assert_eq!(session.agents[0].tools.len(), 2);
        assert_eq!(session.refusals.len(), 1);
        assert!(session.result.is_some());
    }

    #[test]
    fn runs_pi_with_only_what_devspace_names() {
        let def: AgentDef = serde_json::from_str(r#"{"name":"T","effort":"high"}"#).unwrap();
        let a = args(
            &def,
            DEFAULT_MODEL,
            def.effort.as_deref(),
            &[PathBuf::from("/e/devspace.ts")],
            &[PathBuf::from("/p/skills")],
            "/skill:t go",
        );
        for flag in [
            "--no-extensions",
            "--no-skills",
            "--no-mcp",
            "--no-context-files",
            "--no-session",
        ] {
            assert!(a.contains(&flag.to_string()), "{flag}");
        }
        let after = |f: &str| a[a.iter().position(|x| x == f).unwrap() + 1].clone();
        assert_eq!(after("--provider"), "claude-code");
        assert_eq!(after("--model"), "opus");
        assert_eq!(after("--thinking"), "high");
        assert_eq!(after("--tools"), "read,bash,write,grep,find,ls");
        assert_eq!(after("--extension"), "/e/devspace.ts");
        assert_eq!(a.last().unwrap(), "/skill:t go");
    }

    /// What a command sees of pi's environment through DevSpace's wrapping,
    /// inside a real sandbox profile: the token and every secret-looking
    /// variable are gone, the rest stay.
    fn assert_scrubbed(command: &str, label: &str) {
        let out = std::process::Command::new("/bin/bash")
            .arg("-c")
            .arg(command)
            .env("CLAUDE_CODE_OAUTH_TOKEN", "sk-ant-oat01-probe-token")
            .env("DEVSPACE_PROBE_TOKEN", "probe-token-value")
            .env("DEVSPACE_PROBE_PLAIN", "probe-plain-value")
            .env("DATABASE_URL", "postgres://u:probe-pw@db/x")
            .env("my_api_key", "probe-lowercase-key")
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success(),
            "{label}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        for secret in [
            "probe-token",
            "probe-token-value",
            "probe-pw",
            "probe-lowercase-key",
        ] {
            assert!(!text.contains(secret), "{label}: {secret} in {text}");
        }
        assert!(
            text.contains("DEVSPACE_PROBE_PLAIN=probe-plain-value"),
            "{label}: {text}"
        );
    }

    fn sandbox_profile(dir: &Path) -> PathBuf {
        let file = dir.join("profile.sb");
        std::fs::write(
            &file,
            super::super::sandbox::profile(&[], &[dir.to_path_buf()], &dir.join("home")),
        )
        .unwrap();
        file
    }

    #[test]
    fn commands_never_see_the_token_or_other_secrets() {
        let tmp = tempfile::tempdir().unwrap();
        let profile = sandbox_profile(tmp.path());
        let names = [
            "CLAUDE_CODE_OAUTH_TOKEN",
            "DEVSPACE_PROBE_TOKEN",
            "DEVSPACE_PROBE_PLAIN",
            "DATABASE_URL",
            "my_api_key",
        ];
        assert_scrubbed(
            &super::super::sandbox::wrap_scrubbed("env", &profile, names),
            "the Rust mirror",
        );
    }

    /// The extension itself, run by node (24 strips TypeScript's types), on
    /// a bash call, with pi's environment holding the token; the command it
    /// returns is then run as pi would. Skipped where node can't load it.
    #[test]
    fn the_extension_strips_secrets_from_the_commands_it_wraps() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().canonicalize().unwrap();
        let profile = sandbox_profile(&dir);
        let ext = dir.join("devspace.ts");
        std::fs::write(
            &ext,
            extension(&profile, &[], std::slice::from_ref(&dir), &dir),
        )
        .unwrap();
        let driver = dir.join("drive.mjs");
        std::fs::write(
            &driver,
            format!(
                r#"const mod = await import({});
let handler;
mod.default({{ on: (name, fn) => {{ if (name === "tool_call") handler = fn; }} }});
const input = {{ command: "env" }};
const result = await handler({{ toolName: "bash", input }});
if (result) throw new Error("refused: " + JSON.stringify(result));
process.stdout.write(input.command);
"#,
                serde_json::to_string(&format!("file://{}", ext.display())).unwrap()
            ),
        )
        .unwrap();
        let node = std::process::Command::new("node")
            .arg(&driver)
            .env("CLAUDE_CODE_OAUTH_TOKEN", "sk-ant-oat01-probe-token")
            .env("DEVSPACE_PROBE_TOKEN", "probe-token-value")
            .env("DEVSPACE_PROBE_PLAIN", "probe-plain-value")
            .env("DATABASE_URL", "postgres://u:probe-pw@db/x")
            .env("my_api_key", "probe-lowercase-key")
            .output();
        let Some(node) = node.ok().filter(|o| o.status.success()) else {
            eprintln!("skipped: node couldn't run the extension");
            return;
        };
        let command = String::from_utf8(node.stdout).unwrap();
        assert!(
            command.starts_with("/usr/bin/env -u CLAUDE_CODE_OAUTH_TOKEN "),
            "{command}"
        );
        assert!(command.contains("-u my_api_key"), "{command}");
        assert!(!command.contains("probe-"), "names only: {command}");
        assert_scrubbed(&command, "the extension");
    }

    #[test]
    fn the_extension_carries_its_guardrails() {
        let src = extension(
            Path::new("/w/p.sb"),
            &["/x/clients/*.env".into()],
            &[PathBuf::from("/w/tree")],
            Path::new("/w/tree"),
        );
        assert!(src.contains(r#""profile":"/w/p.sb""#));
        assert!(src.contains(r#""dir":"/x/clients""#));
        assert!(src.contains(r#""re":"^/x/clients/[^/]*\\.env(/.*)?$""#));
        assert!(src.contains("pi.on(\"tool_call\""));
        assert!(src.contains(r#""alwaysUnset":["CLAUDE_CODE_OAUTH_TOKEN""#));
        assert!(src.contains("/usr/bin/env ${unset()}"));
        assert!(src.contains("/usr/bin/sandbox-exec"));
    }
}
