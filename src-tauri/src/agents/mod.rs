//! Runner agents: DevSpace's own agents, each a folder with `agent.json`,
//! `SKILL.md` and named sub-agents, run by DevSpace's runner (`run.rs`) with
//! every guardrail the hand-written agents carry in Bash.
//!
//! A manifest names its agents with `agents` (e.g. `"*/agent.json"`), and
//! each agent becomes a tool of that project whose command is DevSpace's own
//! binary in agent mode: `DevSpace __agent <id> --manifest <path> --client
//! <client> [--target <KEY|prN>]`. So an agent run is an ordinary run: in
//! Runs, stoppable, schedulable, notified, with its output masked.

pub mod allow;
pub mod connect;
pub mod edit;
pub mod plugins;
pub mod run;
pub mod tools;

use std::path::{Path, PathBuf};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::manifest::types::{CommandPart, Manifest, Param, ParamType, Tool, ToolKind};

/// The binary argument for agent mode.
pub const AGENT_ARG: &str = "__agent";

/// An agent's `agent.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AgentDef {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    /// Where it works: no repository, a read-only worktree of the client's
    /// default branch, or a worktree on its own branch for the ticket.
    #[serde(default)]
    pub workspace: Workspace,
    /// What the runner fetches for it before it starts.
    #[serde(default)]
    pub context: Context,
    /// Which tools it may use: read-only, or edit (and run the project's npm
    /// scripts) in its worktree.
    #[serde(default)]
    pub permissions: Permissions,
    /// Tools it may use beyond its permissions, e.g. `Bash(composer:*)`.
    #[serde(default)]
    pub extra_tools: Vec<String>,
    /// Read-only Jira, GitHub and Figma reads it may make while it runs,
    /// served by DevSpace with the client's logins (the agent never holds a
    /// token).
    #[serde(default)]
    pub connectors: Vec<Connector>,
    /// Custom tools from the library beside the agents (`tools/`), by file
    /// name, e.g. `routes.sh`: each allowed by its exact path in a run.
    #[serde(default)]
    pub tools: Vec<String>,
    /// Plugins from the library (`plugins.json`) it may use: their skills,
    /// sub-agents and commands, never their hooks or MCP servers.
    #[serde(default)]
    pub plugins: Vec<plugins::PluginUse>,
    /// Claude Code's `--model` and `--effort`; Claude Code's defaults when empty.
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
    #[serde(default = "default_max_turns")]
    pub max_turns: u32,
    /// A Claude login made with jira-pickup's `login.sh`; the client's
    /// `CLAUDE_ACCOUNT`, else the normal login, when empty.
    #[serde(default)]
    pub account: Option<String>,
    /// Fields its report must start with, e.g. `size` and `cause`, written as
    /// `field: value` lines at the top of the report.
    #[serde(default)]
    pub report_fields: Vec<String>,
}

fn default_max_turns() -> u32 {
    40
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[serde(rename = "AgentWorkspace")]
pub enum Workspace {
    None,
    #[default]
    ReadOnly,
    Ticket,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[serde(rename = "AgentContext")]
pub struct Context {
    /// The Jira ticket the run names, saved as JSON for the agent to read.
    #[serde(default = "yes")]
    pub ticket: bool,
    /// The ticket's image attachments (10 MB at most each).
    #[serde(default = "yes")]
    pub images: bool,
}

impl Default for Context {
    fn default() -> Self {
        Context {
            ticket: true,
            images: true,
        }
    }
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[serde(rename = "AgentPermissions")]
pub enum Permissions {
    #[default]
    ReadOnly,
    Edit,
}

/// One read a connector offers. None of them can write.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Type, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
#[serde(rename = "AgentConnector")]
pub enum Connector {
    /// A Jira issue: fields, description, comments, attachments, links.
    JiraIssue,
    /// Issues matching a JQL search.
    JiraSearch,
    /// One of an issue's attachments: an image, or text.
    JiraAttachment,
    /// A pull request with its files, reviews and comments.
    GithubPr,
    /// An issue with its comments.
    GithubIssue,
    /// A file of the client's repository at any branch or commit.
    GithubFile,
    /// Code search in the client's repository.
    GithubSearch,
    /// A Figma file's pages and frames.
    FigmaFile,
    /// One Figma frame or layer: its layers, text and layout.
    FigmaNode,
    /// A Figma frame drawn as a PNG.
    FigmaImage,
}

impl Connector {
    pub const ALL: [Connector; 10] = [
        Connector::JiraIssue,
        Connector::JiraSearch,
        Connector::JiraAttachment,
        Connector::GithubPr,
        Connector::GithubIssue,
        Connector::GithubFile,
        Connector::GithubSearch,
        Connector::FigmaFile,
        Connector::FigmaNode,
        Connector::FigmaImage,
    ];

    /// The tool's name in the connector server, e.g. `jira_issue`.
    pub fn tool(self) -> &'static str {
        match self {
            Connector::JiraIssue => "jira_issue",
            Connector::JiraSearch => "jira_search",
            Connector::JiraAttachment => "jira_attachment",
            Connector::GithubPr => "github_pr",
            Connector::GithubIssue => "github_issue",
            Connector::GithubFile => "github_file",
            Connector::GithubSearch => "github_search",
            Connector::FigmaFile => "figma_file",
            Connector::FigmaNode => "figma_node",
            Connector::FigmaImage => "figma_image",
        }
    }

    /// `jiraIssue`, as written in `agent.json` and on the command line.
    pub fn id(self) -> String {
        serde_json::to_value(self)
            .ok()
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_default()
    }

    pub fn from_id(id: &str) -> Option<Connector> {
        Connector::ALL.into_iter().find(|c| c.id() == id)
    }

    /// The tool as Claude Code names it: `mcp__devspace__jira_issue`.
    pub fn allowed_tool(self) -> String {
        format!("mcp__{}__{}", connect::SERVER, self.tool())
    }

    pub fn service(self) -> Service {
        match self {
            Connector::JiraIssue | Connector::JiraSearch | Connector::JiraAttachment => {
                Service::Jira
            }
            Connector::GithubPr
            | Connector::GithubIssue
            | Connector::GithubFile
            | Connector::GithubSearch => Service::Github,
            Connector::FigmaFile | Connector::FigmaNode | Connector::FigmaImage => Service::Figma,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Service {
    Jira,
    Github,
    Figma,
}

/// An agent found under a manifest's `agents` glob.
#[derive(Debug, Clone)]
pub struct Found {
    pub id: String,
    pub dir: PathBuf,
    pub def: AgentDef,
}

/// An agent that can't be run as it is: listed on the Agents page with the
/// problem, without stopping the project's other agents.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AgentProblem {
    /// The agent's folder name.
    pub id: String,
    pub message: String,
}

/// Reads every `agent.json` the pattern matches under `root`. The folder's
/// name is the agent's id. An invalid pattern finds nothing (validation
/// reports it).
pub fn find(root: &Path, pattern: &str) -> (Vec<Found>, Vec<AgentProblem>) {
    let mut found = Vec::new();
    let mut problems = Vec::new();
    let Ok(paths) = glob::glob(&root.join(pattern).to_string_lossy()) else {
        return (found, problems);
    };
    let mut paths: Vec<PathBuf> = paths.flatten().filter(|p| p.is_file()).collect();
    paths.sort();
    for path in paths {
        let Some(dir) = path.parent() else { continue };
        let id = dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_string();
        let mut problem = |message: String| {
            problems.push(AgentProblem {
                id: id.clone(),
                message,
            })
        };
        if !is_slug(&id) {
            problem("Name its folder with lowercase letters, digits and dashes.".into());
            continue;
        }
        match std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|t| serde_json::from_str::<AgentDef>(&t).map_err(|e| e.to_string()))
        {
            Ok(def) => {
                if !dir.join("SKILL.md").is_file() {
                    problem("SKILL.md is missing.".into());
                }
                found.push(Found {
                    id,
                    dir: dir.to_path_buf(),
                    def,
                });
            }
            Err(e) => problem(format!("agent.json: {e}")),
        }
    }
    (found, problems)
}

fn is_slug(s: &str) -> bool {
    let mut chars = s.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Adds a tool to the manifest for each agent it names, run by `exe` in
/// agent mode. Returns the agents with problems; one whose `agent.json`
/// can't be read gets no tool, but the others are unaffected.
pub fn add_tools(
    m: &mut Manifest,
    root: &Path,
    manifest_path: &Path,
    exe: &Path,
) -> Vec<AgentProblem> {
    let Some(pattern) = m.agents.clone() else {
        return Vec::new();
    };
    let (found, problems) = find(root, &pattern);
    for agent in found {
        m.tools.push(tool_for(&agent, manifest_path, exe));
    }
    problems
}

fn tool_for(agent: &Found, manifest_path: &Path, exe: &Path) -> Tool {
    let arg = |s: &str| CommandPart::Arg(s.to_string());
    let needs_target = agent.def.context.ticket;
    let mut command = vec![
        arg(&exe.to_string_lossy()),
        arg(AGENT_ARG),
        arg(&agent.id),
        arg("--manifest"),
        arg(&manifest_path.to_string_lossy()),
        arg("--client"),
        arg("{client}"),
    ];
    if needs_target {
        command.push(CommandPart::Group(vec![
            "--target".into(),
            "{target}".into(),
        ]));
    }
    let mut params = vec![param("client", ParamType::Client, "Client", true)];
    if needs_target {
        let mut target = param("target", ParamType::String, "Ticket", true);
        target.placeholder = Some("DE-3215".into());
        target.description = Some("The Jira ticket to work on.".into());
        params.push(target);
    }
    let mut dry = param("DRY_RUN", ParamType::Boolean, "Dry run", false);
    dry.description = Some(
        "Fetch the ticket and prepare the worktree and settings, but don't start the agent.".into(),
    );
    Tool {
        id: agent.id.clone(),
        name: agent.def.name.clone(),
        kind: ToolKind::Agent,
        description: agent.def.description.clone(),
        command,
        cwd: None,
        params,
        env: vec![dry],
        set_env: Default::default(),
        interactive: false,
        confirm: None,
    }
}

fn param(name: &str, kind: ParamType, label: &str, required: bool) -> Param {
    Param {
        name: name.into(),
        kind,
        label: Some(label.into()),
        description: None,
        required,
        multiple: false,
        default: None,
        options: Vec::new(),
        flag: None,
        glob: None,
        placeholder: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, id: &str, json: &str, skill: bool) {
        let d = dir.join(id);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("agent.json"), json).unwrap();
        if skill {
            std::fs::write(d.join("SKILL.md"), "# Skill\n").unwrap();
        }
    }

    #[test]
    fn reads_agents_with_defaults_and_reports_problems() {
        let tmp = tempfile::tempdir().unwrap();
        write(
            tmp.path(),
            "bug-triage",
            r#"{"name":"Bug triage","reportFields":["size","cause"]}"#,
            true,
        );
        write(tmp.path(), "no-skill", r#"{"name":"No skill"}"#, false);
        write(
            tmp.path(),
            "bad",
            r#"{"name":"Bad","workspace":"anywhere"}"#,
            true,
        );
        write(tmp.path(), "Caps", r#"{"name":"Caps"}"#, true);

        let (found, problems) = find(tmp.path(), "*/agent.json");
        let ids: Vec<_> = found.iter().map(|f| f.id.as_str()).collect();
        assert_eq!(ids, ["bug-triage", "no-skill"]);
        let errors: Vec<String> = problems
            .iter()
            .map(|p| format!("agents/{}: {}", p.id, p.message))
            .collect();
        let triage = &found[0].def;
        assert_eq!(triage.workspace, Workspace::ReadOnly);
        assert_eq!(triage.permissions, Permissions::ReadOnly);
        assert_eq!(triage.max_turns, 40);
        assert!(triage.context.ticket && triage.context.images);
        assert_eq!(triage.report_fields, ["size", "cause"]);
        assert_eq!(errors.len(), 3, "{errors:?}");
        assert!(errors.iter().any(|e| e.starts_with("agents/Caps:")));
        assert!(
            errors
                .iter()
                .any(|e| e == "agents/no-skill: SKILL.md is missing.")
        );
        assert!(
            errors
                .iter()
                .any(|e| e.starts_with("agents/bad: agent.json: unknown variant `anywhere`"))
        );
    }

    #[test]
    fn a_broken_agent_doesnt_stop_the_others() {
        let tmp = tempfile::tempdir().unwrap();
        write(tmp.path(), "good", r#"{"name":"Good"}"#, true);
        write(
            tmp.path(),
            "broken",
            r#"{"name":"Broken","colour":"red"}"#,
            true,
        );
        let mut m: Manifest = serde_json::from_value(serde_json::json!({
            "id": "agents", "name": "Agents", "agents": "*/agent.json", "clients": ["clients/*.env"]
        }))
        .unwrap();
        let problems = add_tools(&mut m, tmp.path(), Path::new("/m.json"), Path::new("/exe"));
        assert_eq!(
            m.tools.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            ["good"]
        );
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].id, "broken");
        assert!(problems[0].message.contains("colour"));
        let errors = crate::manifest::validate::validate(&m);
        assert!(errors.is_empty(), "{errors:?}");
    }

    #[test]
    fn makes_a_tool_that_runs_devspace_in_agent_mode() {
        let tmp = tempfile::tempdir().unwrap();
        write(tmp.path(), "bug-triage", r#"{"name":"Bug triage"}"#, true);
        let (found, _) = find(tmp.path(), "*/agent.json");
        let tool = tool_for(
            &found[0],
            Path::new("/m/agents.devspace.json"),
            Path::new("/Apps/DevSpace"),
        );
        assert_eq!(tool.id, "bug-triage");
        assert_eq!(tool.kind, ToolKind::Agent);
        let names: Vec<_> = tool.params.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["client", "target"]);
        let inputs = crate::manifest::command::RunInputs {
            params: [
                (
                    "client".to_string(),
                    crate::manifest::command::InputValue::Text("FP_BAU".into()),
                ),
                (
                    "target".to_string(),
                    crate::manifest::command::InputValue::Text("DE-1".into()),
                ),
            ]
            .into(),
            env: Default::default(),
        };
        let built = crate::manifest::command::build(&tool, &["FP_BAU".into()], &inputs).unwrap();
        assert_eq!(
            built.argv,
            [
                "/Apps/DevSpace",
                "__agent",
                "bug-triage",
                "--manifest",
                "/m/agents.devspace.json",
                "--client",
                "FP_BAU",
                "--target",
                "DE-1"
            ]
        );
    }
}

#[cfg(test)]
mod bundled {
    /// The committed Agents manifest loads with every agent in `agents/` as a
    /// tool and no problems.
    #[test]
    fn the_agents_manifest_lists_its_agents() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../manifests");
        let p = crate::manifest::scan::load_project(&dir.join("agents.devspace.json"), 1);
        let ids: Vec<_> = p
            .manifest
            .as_ref()
            .unwrap()
            .tools
            .iter()
            .map(|t| t.id.as_str())
            .collect();
        assert!(ids.contains(&"bug-triage"), "{ids:?}");
        // The tool folders it points at are on this machine only.
        if std::path::Path::new(&p.dir)
            .join("../../Agents/jira-pickup")
            .is_dir()
        {
            assert!(p.errors.is_empty(), "{:?}", p.errors);
            assert!(p.agent_problems.is_empty(), "{:?}", p.agent_problems);
            assert!(!p.clients.is_empty());
        }
    }
}
