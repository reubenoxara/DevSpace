//! Runner agents: DevSpace's own agents, each a folder with `agent.json`,
//! `SKILL.md` and named sub-agents, run by DevSpace's runner (`run.rs`) with
//! every guardrail the hand-written agents carry in Bash.
//!
//! A manifest names its agents with `agents` (e.g. `"*/agent.json"`), and
//! each agent becomes a tool of that project whose command is DevSpace's own
//! binary in agent mode: `DevSpace __agent <id> --manifest <path> --client
//! <client> [--target <KEY|prN>]`. So an agent run is an ordinary run: in
//! Runs, stoppable, schedulable, notified, with its output masked.
//!
//! An agent's folder (in this repo's `agents/`) holds `agent.json`,
//! `SKILL.md`, `subagents/<name>.md` (named sub-agents) and `skills/<name>.md`
//! (extra skills); its `out/` holds client data (tickets, reports, pulls,
//! inputs, logs) and is git-ignored. Beside the agents are the custom tool
//! library (`tools/`, `tools.rs`), the shared skills (`skills/<name>.md`,
//! which every agent's run gets as `devspace-agent:<name>` unless it has its
//! own of that name, e.g. `tone`, the user's voice) and the plugin library
//! (`plugins.json`, `plugins.rs`). No agent may take either folder's name
//! ([`is_reserved_folder`]). Runner agents are DevSpace's own, so DevSpace creates and
//! edits them (`edit.rs`); jira-pickup and code-review's hand-written scripts
//! stay in their own repos.

pub mod allow;
pub mod claude_code;
pub mod connect;
pub mod connectors;
pub mod edit;
pub mod evaluate;
pub mod google;
pub mod guard;
pub mod lastrun;
pub mod pi;
pub mod plugins;
pub mod pull;
pub mod reads;
pub mod run;
pub mod sandbox;
pub mod sigrid;
pub mod tools;
pub mod versions;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::manifest::types::{CommandPart, Manifest, Param, ParamType, Tool, ToolKind};

/// The binary argument for agent mode.
pub const AGENT_ARG: &str = "__agent";

/// Env inputs a pull request agent's tool has (`Workspace::PullRequest`):
/// review the whole PR, not just the commits since the last review; and fold
/// the notes into the existing report without reviewing again.
pub const FULL_ENV: &str = "FULL";
pub const REVISE_ENV: &str = "REVISE";

/// Env inputs every runner agent's tool has: the Claude account, model and
/// effort for one run, each empty for the agent's, account's or Claude
/// Code's own. Agent mode reads them; fail-over sets the account.
pub const ACCOUNT_ENV: &str = "CLAUDE_ACCOUNT";
pub const MODEL_ENV: &str = "CLAUDE_MODEL";
pub const EFFORT_ENV: &str = "CLAUDE_EFFORT";

/// An agent's `agent.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AgentDef {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    /// The agent this is a variant of, made with Duplicate as variant to try
    /// another model, skill or plugins beside it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant_of: Option<String>,
    /// Where it works: no repository, a read-only worktree of the client's
    /// default branch, a worktree on its own branch for the ticket, or a
    /// detached worktree at a pull request's head (reviews).
    #[serde(default)]
    pub workspace: Workspace,
    /// What the runner fetches for it before it starts.
    #[serde(default)]
    pub context: Context,
    /// What the user tells it before each run (notes, a choice, a file),
    /// given to it as `inputs.json`.
    #[serde(default)]
    pub inputs: Vec<AgentInput>,
    /// Which tools it may use: read-only, or edit (and run the project's npm
    /// scripts) in its worktree.
    #[serde(default)]
    pub permissions: Permissions,
    /// Tools it may use beyond its permissions, e.g. `Bash(composer:*)`.
    #[serde(default)]
    pub extra_tools: Vec<String>,
    /// Read-only Jira, GitHub and Figma reads, each fetched by DevSpace before
    /// the run (from what the ticket links) or called by the agent during it,
    /// with the client's logins (the agent never holds a token). The old list
    /// form, `["jiraIssue"]`, still reads, as During.
    #[serde(default, deserialize_with = "connectors_either")]
    #[specta(type = BTreeMap<Connector, When>)]
    pub connectors: BTreeMap<Connector, When>,
    /// Custom tools from the library beside the agents (`tools/`), by file
    /// name, e.g. `routes.sh`: each allowed by its exact path in a run.
    #[serde(default)]
    pub tools: Vec<String>,
    /// Plugins from the library (`plugins.json`) it may use: their skills,
    /// sub-agents and commands, never their hooks or MCP servers.
    #[serde(default)]
    pub plugins: Vec<plugins::PluginUse>,
    /// Hand work only to named sub-agents (its own and its plugins'): Claude
    /// Code's built-in ones (general-purpose, Explore, Plan…) are refused,
    /// unless allowed one by one in its extra tools, e.g. `Agent(Explore)`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub only_named_subagents: bool,
    /// Claude Code's `--model` and `--effort`; Claude Code's defaults when empty.
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
    #[serde(default = "default_max_turns")]
    pub max_turns: u32,
    /// What runs it: Claude Code (the default) or pi.
    #[serde(default, skip_serializing_if = "Harness::is_claude_code")]
    pub harness: Harness,
    /// A Claude account: one of DevSpace's (Settings › Claude accounts),
    /// else a login made with jira-pickup's `login.sh`. The run's own choice
    /// wins over it; the client's `CLAUDE_ACCOUNT`, else the normal login,
    /// when empty.
    #[serde(default)]
    pub account: Option<String>,
    /// Fields its report must start with, e.g. `size` and `cause`, written as
    /// `field: value` lines at the top of the report.
    #[serde(default)]
    pub report_fields: Vec<String>,
    /// Runs that share a key never overlap (`runs::concurrency`), e.g.
    /// `{client}/{target}` so two runs on one ticket wait for each other,
    /// across agents and tools that name the same key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concurrency: Option<crate::manifest::types::Concurrency>,
    /// The clients (every repo in each) and repos it's for, e.g.
    /// `{ "clients": ["Chill"] }`; every client when absent. Its picker lists
    /// only those, and a run on any other repo is refused.
    #[serde(rename = "for", default, skip_serializing_if = "Option::is_none")]
    pub only: Option<crate::manifest::types::ClientScope>,
}

fn default_max_turns() -> u32 {
    40
}

/// Variables a pipeline's coordinator sets to resume a step's session.
pub const RESUME_SESSION_ENV: &str = "DEVSPACE_RESUME_SESSION";
pub const RESUME_MESSAGE_ENV: &str = "DEVSPACE_RESUME_MESSAGE";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[serde(rename = "AgentWorkspace")]
pub enum Workspace {
    None,
    #[default]
    ReadOnly,
    Ticket,
    /// A worktree at a pull request's head, with the PR, its threads and its
    /// diff fetched for the agent; the target names a ticket, a PR (`pr456`)
    /// or both. Read-only agents get it detached and reset after every run;
    /// an `edit` agent gets it on its own branch, `agent/<id>/<name>`, and
    /// keeps its commits for a publish step (`AgentDef::fixes_pull_request`).
    PullRequest,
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

/// Something the user tells an agent before a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AgentInput {
    /// Its key in `inputs.json`: lowercase letters, digits and `_`.
    pub name: String,
    pub label: String,
    #[serde(default)]
    pub kind: InputKind,
    /// Shown under the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The choices, for `choice`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub required: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
}

fn is_false(b: &bool) -> bool {
    !b
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[serde(rename = "AgentInputKind")]
pub enum InputKind {
    #[default]
    Text,
    LongText,
    Choice,
    /// A file on this Mac, copied for the agent to read.
    File,
}

/// Names the agent's own params already use.
/// The shared skills' folder beside the agents.
pub const SHARED_SKILLS_DIR: &str = "skills";

/// A folder beside the agents that isn't an agent: the tool library or the
/// shared skills.
pub fn is_reserved_folder(id: &str) -> bool {
    id == tools::TOOLS_DIR || id == SHARED_SKILLS_DIR
}

const RESERVED_INPUTS: &[&str] = &["client", "target", "dry_run"];

impl AgentInput {
    /// The tool param that carries it, e.g. `in_notes`.
    pub fn param(&self) -> String {
        format!("in_{}", self.name)
    }
}

/// What's wrong with an agent's inputs, if anything.
pub fn check_inputs(inputs: &[AgentInput]) -> Option<String> {
    let mut seen = std::collections::HashSet::new();
    for i in inputs {
        let ok = i.name.len() <= 40
            && i.name.starts_with(|c: char| c.is_ascii_lowercase())
            && i.name
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
        if !ok {
            return Some(format!(
                "Input `{}`: name it with lowercase letters, digits and _.",
                i.name
            ));
        }
        if RESERVED_INPUTS.contains(&i.name.as_str()) {
            return Some(format!(
                "Input `{}`: that name is taken by the run itself.",
                i.name
            ));
        }
        if !seen.insert(i.name.as_str()) {
            return Some(format!("Input `{}` is listed twice.", i.name));
        }
        if i.kind == InputKind::Choice && i.options.is_empty() {
            return Some(format!("Input `{}`: a choice needs options.", i.name));
        }
        if i.kind == InputKind::Choice
            && let Some(d) = &i.default
            && !i.options.contains(d)
        {
            return Some(format!(
                "Input `{}`: its default isn't one of its options.",
                i.name
            ));
        }
        if i.kind == InputKind::File && i.default.is_some() {
            return Some(format!("Input `{}`: a file can't have a default.", i.name));
        }
    }
    None
}

/// What runs an agent.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[serde(rename = "AgentHarness")]
pub enum Harness {
    #[default]
    ClaudeCode,
    /// pi, its model requests through Claude Code on the user's login
    /// (pi-claude-code), its commands in DevSpace's sandbox.
    Pi,
}

impl Harness {
    fn is_claude_code(&self) -> bool {
        *self == Harness::ClaudeCode
    }
}

/// When a connector's read happens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[serde(rename = "ConnectorWhen")]
pub enum When {
    /// DevSpace fetches it before the agent starts, from what the ticket links.
    Before,
    /// The agent calls it while it runs.
    During,
}

fn connectors_either<'de, D>(d: D) -> Result<BTreeMap<Connector, When>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Either {
        List(Vec<Connector>),
        Map(BTreeMap<Connector, When>),
    }
    Ok(match Either::deserialize(d)? {
        Either::List(list) => list.into_iter().map(|c| (c, When::During)).collect(),
        Either::Map(map) => map,
    })
}

impl AgentDef {
    /// A pull request agent that may edit: it fixes the PR on a branch of its
    /// own at the PR's head and commits there, and never pushes.
    pub fn fixes_pull_request(&self) -> bool {
        self.workspace == Workspace::PullRequest && self.permissions == Permissions::Edit
    }

    /// The reads the agent calls while it runs.
    pub fn during(&self) -> Vec<Connector> {
        self.connectors
            .iter()
            .filter(|(_, w)| **w == When::During)
            .map(|(c, _)| *c)
            .collect()
    }

    /// The reads DevSpace fetches before it starts.
    pub fn before(&self) -> Vec<Connector> {
        self.connectors
            .iter()
            .filter(|(_, w)| **w == When::Before)
            .map(|(c, _)| *c)
            .collect()
    }
}

/// What's wrong with an agent's connector choices, if anything.
/// What's wrong with `concurrency`, if anything: its placeholders must be
/// the run's `client`, `target` or one of the agent's inputs.
pub fn check_concurrency(def: &AgentDef) -> Option<String> {
    let c = def.concurrency.as_ref()?;
    let mut names = vec!["client".to_string()];
    if def.context.ticket || def.workspace == Workspace::PullRequest {
        names.push("target".into());
    }
    names.extend(def.inputs.iter().map(AgentInput::param));
    for template in std::iter::once(&c.key).chain(c.when_empty.as_ref()) {
        if template.trim().is_empty() {
            return Some("concurrency: its key can't be empty.".into());
        }
        for p in crate::runs::concurrency::placeholders(template) {
            if !names.contains(&p) {
                return Some(format!(
                    "concurrency: `{{{p}}}` isn't one of this agent's inputs (client, target or its own)."
                ));
            }
        }
    }
    None
}

pub fn check_connectors(def: &AgentDef) -> Option<String> {
    for c in def.before() {
        if !c.can_be_before() {
            return Some(format!(
                "Connectors: {} can't be fetched before the run (there's nothing in the ticket to fetch it from), only during it.",
                c.tool()
            ));
        }
        if !def.context.ticket && c.before_needs_ticket() {
            return Some(format!(
                "Connectors: {} is fetched before the run from what the ticket links, so turn on Fetch the ticket.",
                c.tool()
            ));
        }
    }
    None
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
    /// A Confluence page's text, with its space and version.
    ConfluencePage,
    /// Pages matching a Confluence search (CQL or words).
    ConfluenceSearch,
    /// A Slack thread, by its link.
    SlackThread,
    /// A Slack channel's recent messages.
    SlackChannel,
    /// The tables and columns of the client's staging database.
    DbSchema,
    /// One read-only query against the client's staging database.
    DbQuery,
    /// Sigrid's maintainability and architecture ratings for the repo.
    SigridRatings,
    /// Sigrid's quality of new and changed code between two dates.
    SigridChanges,
    /// Sigrid's open security findings.
    SigridSecurity,
    /// Sigrid's open reliability findings.
    SigridReliability,
    /// Dependencies with known vulnerabilities, from Sigrid's open source
    /// health.
    SigridDependencies,
    /// Sigrid's refactoring candidates for one property.
    SigridRefactoring,
    /// A Google Sheet's tabs and cell values.
    GoogleSheet,
    /// A Google Doc's text.
    GoogleDoc,
}

impl Connector {
    pub const ALL: [Connector; 24] = [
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
        Connector::ConfluencePage,
        Connector::ConfluenceSearch,
        Connector::SlackThread,
        Connector::SlackChannel,
        Connector::DbSchema,
        Connector::DbQuery,
        Connector::SigridRatings,
        Connector::SigridChanges,
        Connector::SigridSecurity,
        Connector::SigridReliability,
        Connector::SigridDependencies,
        Connector::SigridRefactoring,
        Connector::GoogleSheet,
        Connector::GoogleDoc,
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
            Connector::ConfluencePage => "confluence_page",
            Connector::ConfluenceSearch => "confluence_search",
            Connector::SlackThread => "slack_thread",
            Connector::SlackChannel => "slack_channel",
            Connector::DbSchema => "db_schema",
            Connector::DbQuery => "db_query",
            Connector::SigridRatings => "sigrid_ratings",
            Connector::SigridChanges => "sigrid_changes",
            Connector::SigridSecurity => "sigrid_security",
            Connector::SigridReliability => "sigrid_reliability",
            Connector::SigridDependencies => "sigrid_dependencies",
            Connector::SigridRefactoring => "sigrid_refactoring",
            Connector::GoogleSheet => "google_sheet",
            Connector::GoogleDoc => "google_doc",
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

    /// Whether it can be fetched before the run, from what the ticket links:
    /// linked issues, text attachments, pull requests, Figma frames and
    /// Google files.
    pub fn can_be_before(self) -> bool {
        matches!(
            self,
            Connector::JiraIssue
                | Connector::JiraAttachment
                | Connector::GithubPr
                | Connector::FigmaNode
                | Connector::FigmaImage
                | Connector::ConfluencePage
                | Connector::SlackThread
                | Connector::SigridRatings
                | Connector::SigridSecurity
                | Connector::SigridReliability
                | Connector::SigridDependencies
                | Connector::GoogleSheet
                | Connector::GoogleDoc
        )
    }

    /// Whether its Before read comes from what the ticket links. Sigrid's
    /// come from the repo itself (and a pull request's files), so they need
    /// no ticket.
    pub fn before_needs_ticket(self) -> bool {
        self.service() != Service::Sigrid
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
            Connector::ConfluencePage | Connector::ConfluenceSearch => Service::Confluence,
            Connector::SlackThread | Connector::SlackChannel => Service::Slack,
            Connector::DbSchema | Connector::DbQuery => Service::Database,
            Connector::SigridRatings
            | Connector::SigridChanges
            | Connector::SigridSecurity
            | Connector::SigridReliability
            | Connector::SigridDependencies
            | Connector::SigridRefactoring => Service::Sigrid,
            Connector::GoogleSheet | Connector::GoogleDoc => Service::Google,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
#[serde(rename = "ConnectorServiceId")]
pub enum Service {
    Jira,
    Github,
    Figma,
    Confluence,
    Slack,
    Database,
    Sigrid,
    Google,
}

impl Service {
    pub const ALL: [Service; 8] = [
        Service::Jira,
        Service::Github,
        Service::Figma,
        Service::Confluence,
        Service::Slack,
        Service::Database,
        Service::Sigrid,
        Service::Google,
    ];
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
                if let Some(p) = check_inputs(&def.inputs)
                    .or_else(|| check_connectors(&def))
                    .or_else(|| check_concurrency(&def))
                    .or_else(|| def.only.as_ref().and_then(|s| s.problem("")))
                {
                    problem(p);
                    continue;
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
) -> (Vec<AgentProblem>, BTreeMap<String, String>) {
    let Some(pattern) = m.agents.clone() else {
        return (Vec::new(), BTreeMap::new());
    };
    let (found, problems) = find(root, &pattern);
    let mut variants = BTreeMap::new();
    for agent in found {
        if let Some(of) = &agent.def.variant_of {
            variants.insert(agent.id.clone(), of.clone());
        }
        m.tools.push(tool_for(&agent, manifest_path, exe));
    }
    (problems, variants)
}

fn tool_for(agent: &Found, manifest_path: &Path, exe: &Path) -> Tool {
    let arg = |s: &str| CommandPart::Arg(s.to_string());
    let pull_request = agent.def.workspace == Workspace::PullRequest;
    let needs_target = agent.def.context.ticket || pull_request;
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
    if pull_request {
        let mut target = param("target", ParamType::String, "Ticket or PR", true);
        target.placeholder = Some("ABC-123, pr456 or ABC-123 pr456".into());
        target.description = Some(
            "A ticket key (its open PR is found by the key in its title or branch), a PR as pr<n>, or both when the ticket has more than one open PR."
                .into(),
        );
        params.push(target);
    } else if needs_target {
        let mut target = param("target", ParamType::String, "Ticket", true);
        target.placeholder = Some("DE-3215".into());
        target.description = Some("The Jira ticket to work on.".into());
        params.push(target);
    }
    for input in &agent.def.inputs {
        let name = input.param();
        command.push(CommandPart::Group(vec![
            "--input".into(),
            format!("{}={{{name}}}", input.name),
        ]));
        let kind = match input.kind {
            InputKind::Choice => ParamType::Enum,
            InputKind::File => ParamType::File,
            InputKind::Text | InputKind::LongText => ParamType::String,
        };
        let mut p = param(&name, kind, &input.label, input.required);
        p.description = input.description.clone();
        p.options = input
            .options
            .iter()
            .map(|o| crate::manifest::types::EnumOption::Value(o.clone()))
            .collect();
        p.default = input.default.clone().map(|d| {
            crate::manifest::types::DefaultValue::One(crate::manifest::types::Scalar::Text(d))
        });
        params.push(p);
    }
    let mut dry = param("DRY_RUN", ParamType::Boolean, "Dry run", false);
    dry.description = Some(
        "Fetch the ticket and prepare the worktree and settings, but don't start the agent.".into(),
    );
    let mut env = vec![dry];
    if pull_request {
        let mut full = param(FULL_ENV, ParamType::Boolean, "Full review", false);
        full.description =
            Some("Review the whole PR, not just the commits since the last review.".into());
        let mut revise = param(REVISE_ENV, ParamType::Boolean, "Revise", false);
        revise.description =
            Some("Fold the notes into the existing report without reviewing again.".into());
        env.extend([full, revise]);
    }
    env.extend(claude_inputs(
        &crate::clients::Store::user().account_names(),
    ));
    // The session to resume and the message to resume it with: set by a
    // pipeline's coordinator when the user asks for changes. The Run form
    // hides `DEVSPACE_` inputs.
    for name in [RESUME_SESSION_ENV, RESUME_MESSAGE_ENV] {
        env.push(param(name, ParamType::String, name, false));
    }
    Tool {
        id: agent.id.clone(),
        name: agent.def.name.clone(),
        kind: ToolKind::Agent,
        description: agent.def.description.clone(),
        command,
        cwd: None,
        params,
        env,
        set_env: Default::default(),
        env_from_clients: Vec::new(),
        interactive: false,
        confirm: None,
        publishes: false,
        preview: None,
        concurrency: agent.def.concurrency.clone(),
        only: agent.def.only.clone(),
    }
}

/// The account, model and effort for one run: none required, each empty
/// for the agent's own, else the account's, else Claude Code's. The account
/// is one of DevSpace's (at scan time, so adding, renaming or removing one
/// rescans); with none added there's nothing to choose and it's left out.
fn claude_inputs(accounts: &[String]) -> Vec<Param> {
    let option = |v: &str| crate::manifest::types::EnumOption::Value(v.to_string());
    let mut out = Vec::new();
    if !accounts.is_empty() {
        let mut account = param(ACCOUNT_ENV, ParamType::Enum, "Claude account", false);
        account.description = Some(
            "One of the Claude accounts in Settings; the agent's or the client's when empty."
                .into(),
        );
        account.options = accounts.iter().map(|a| option(a)).collect();
        out.push(account);
    }
    let mut model = param(MODEL_ENV, ParamType::Enum, "Model", false);
    model.options = crate::clients::accounts::MODELS
        .iter()
        .map(
            |(value, label)| crate::manifest::types::EnumOption::Labelled {
                value: value.to_string(),
                label: label.to_string(),
            },
        )
        .collect();
    model.description =
        Some("The agent's model, else the account's, else Claude Code's, when empty.".into());
    out.push(model);
    let mut effort = param(EFFORT_ENV, ParamType::Enum, "Effort", false);
    effort.options = crate::clients::accounts::EFFORTS
        .iter()
        .map(|e| option(e))
        .collect();
    effort.description =
        Some("The agent's effort, else the account's, else Claude Code's, when empty.".into());
    out.push(effort);
    out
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
    fn reads_connectors_in_both_forms_and_checks_before_reads() {
        let old: AgentDef =
            serde_json::from_str(r#"{"name":"T","connectors":["jiraIssue","githubPr"]}"#).unwrap();
        assert_eq!(old.during(), [Connector::JiraIssue, Connector::GithubPr]);
        assert!(old.before().is_empty());
        let new: AgentDef = serde_json::from_str(
            r#"{"name":"T","connectors":{"jiraIssue":"before","jiraSearch":"during"}}"#,
        )
        .unwrap();
        assert_eq!(new.before(), [Connector::JiraIssue]);
        assert_eq!(new.during(), [Connector::JiraSearch]);
        assert!(check_connectors(&new).is_none());
        let mut locked = new.clone();
        locked.concurrency = Some(crate::manifest::types::Concurrency {
            key: "{client}/{target}".into(),
            when_empty: Some("{client}@{nope}".into()),
        });
        assert!(
            check_concurrency(&locked).is_some_and(|p| p.contains("`{nope}`")),
            "{:?}",
            check_concurrency(&locked)
        );
        locked.concurrency.as_mut().unwrap().when_empty = None;
        assert_eq!(check_concurrency(&locked), None);
        assert_eq!(
            serde_json::to_value(&new.connectors).unwrap(),
            serde_json::json!({ "jiraIssue": "before", "jiraSearch": "during" })
        );

        let search_before: AgentDef =
            serde_json::from_str(r#"{"name":"T","connectors":{"jiraSearch":"before"}}"#).unwrap();
        assert!(
            check_connectors(&search_before)
                .unwrap()
                .contains("only during")
        );
        let no_ticket: AgentDef = serde_json::from_str(
            r#"{"name":"T","context":{"ticket":false},"connectors":{"githubPr":"before"}}"#,
        )
        .unwrap();
        assert!(
            check_connectors(&no_ticket)
                .unwrap()
                .contains("Fetch the ticket")
        );
    }

    #[test]
    fn inputs_become_the_agents_run_params() {
        let tmp = tempfile::tempdir().unwrap();
        let a = tmp.path().join("triage");
        std::fs::create_dir_all(&a).unwrap();
        std::fs::write(a.join("SKILL.md"), "x").unwrap();
        std::fs::write(
            a.join("agent.json"),
            r#"{"name":"T","inputs":[{"name":"notes","label":"Notes","kind":"longText"},{"name":"focus","label":"Focus","kind":"choice","options":["web","api"],"default":"web","required":true}]}"#,
        )
        .unwrap();
        let (found, problems) = find(tmp.path(), "*/agent.json");
        assert!(problems.is_empty(), "{problems:?}");
        let tool = tool_for(&found[0], Path::new("/m.json"), Path::new("/DevSpace"));
        let names: Vec<&str> = tool.params.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["client", "target", "in_notes", "in_focus"]);
        let focus = &tool.params[3];
        assert_eq!(focus.kind, ParamType::Enum);
        assert!(focus.required);
        assert!(tool.command.contains(&CommandPart::Group(vec![
            "--input".into(),
            "focus={in_focus}".into()
        ])));

        for bad in [
            r#"[{"name":"Notes","label":"N"}]"#,
            r#"[{"name":"client","label":"N"}]"#,
            r#"[{"name":"a","label":"A"},{"name":"a","label":"B"}]"#,
            r#"[{"name":"c","label":"C","kind":"choice"}]"#,
            r#"[{"name":"c","label":"C","kind":"choice","options":["x"],"default":"y"}]"#,
            r#"[{"name":"f","label":"F","kind":"file","default":"/etc/hosts"}]"#,
        ] {
            let inputs: Vec<AgentInput> = serde_json::from_str(bad).unwrap();
            assert!(check_inputs(&inputs).is_some(), "{bad}");
        }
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
        let (problems, _) = add_tools(&mut m, tmp.path(), Path::new("/m.json"), Path::new("/exe"));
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
        let built = crate::manifest::command::build(
            &tool,
            &[crate::clients::ClientOption {
                name: "FP_BAU".into(),
                group: None,
            }],
            &inputs,
        )
        .unwrap();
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
        // No DevSpace accounts: model and effort only, then the hidden
        // session to resume (a pipeline's Request changes).
        let env: Vec<_> = tool.env.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(
            env,
            [
                "DRY_RUN",
                "CLAUDE_MODEL",
                "CLAUDE_EFFORT",
                RESUME_SESSION_ENV,
                RESUME_MESSAGE_ENV
            ]
        );
    }

    #[test]
    fn every_runner_agent_tool_takes_an_account_model_and_effort() {
        let tmp = tempfile::tempdir().unwrap();
        write(tmp.path(), "bug-triage", r#"{"name":"Bug triage"}"#, true);
        let store = crate::clients::Store::in_data_dir(&tmp.path().join("data"));
        crate::clients::use_test_store(&store.dir);
        for name in ["work", "Home"] {
            store
                .add_account(name, "sk-ant-oat01-fixture-1234", "2026-11-06")
                .unwrap();
        }
        let mut m: Manifest = serde_json::from_value(serde_json::json!({
            "id": "agents", "name": "Agents", "agents": "*/agent.json", "clients": ["clients/*.env"]
        }))
        .unwrap();
        add_tools(&mut m, tmp.path(), Path::new("/m.json"), Path::new("/exe"));
        let errors = crate::manifest::validate::validate(&m);
        assert!(errors.is_empty(), "{errors:?}");
        let tool = &m.tools[0];
        let env = |name: &str| tool.env.iter().find(|p| p.name == name).unwrap();
        let values = |p: &Param| {
            p.options
                .iter()
                .map(|o| o.value().to_string())
                .collect::<Vec<_>>()
        };
        let account = env("CLAUDE_ACCOUNT");
        assert_eq!(account.kind, ParamType::Enum);
        assert!(!account.required);
        assert_eq!(values(account), ["Home", "work"]);
        let model = env("CLAUDE_MODEL");
        assert_eq!(model.kind, ParamType::Enum);
        assert_eq!(values(model)[..4], ["fable", "opus", "sonnet", "haiku"]);
        let effort = env("CLAUDE_EFFORT");
        assert_eq!(values(effort), ["low", "medium", "high", "xhigh", "max"]);

        // They reach the run as variables; empty ones aren't set.
        let inputs: crate::manifest::command::RunInputs =
            serde_json::from_value(serde_json::json!({
                "params": { "client": "FP_BAU", "target": "DE-1" },
                "env": { "CLAUDE_ACCOUNT": "work", "CLAUDE_MODEL": "sonnet", "CLAUDE_EFFORT": "" }
            }))
            .unwrap();
        let built = crate::manifest::command::build(
            tool,
            &[crate::clients::ClientOption {
                name: "FP_BAU".into(),
                group: None,
            }],
            &inputs,
        )
        .unwrap();
        assert_eq!(
            built.env.get("CLAUDE_ACCOUNT").map(String::as_str),
            Some("work")
        );
        assert_eq!(
            built.env.get("CLAUDE_MODEL").map(String::as_str),
            Some("sonnet")
        );
        assert!(!built.env.contains_key("CLAUDE_EFFORT"));
        // An account that isn't one of DevSpace's is refused.
        let inputs: crate::manifest::command::RunInputs =
            serde_json::from_value(serde_json::json!({
                "params": { "client": "FP_BAU", "target": "DE-1" },
                "env": { "CLAUDE_ACCOUNT": "gone" }
            }))
            .unwrap();
        assert!(
            crate::manifest::command::build(
                tool,
                &[crate::clients::ClientOption {
                    name: "FP_BAU".into(),
                    group: None
                }],
                &inputs
            )
            .is_err()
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
        assert!(p.errors.is_empty(), "{:?}", p.errors);
        assert!(p.agent_problems.is_empty(), "{:?}", p.agent_problems);
    }
}
