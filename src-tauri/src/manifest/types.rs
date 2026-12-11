//! The `devspace.json` format. `schemas/devspace.schema.json` is generated from
//! these types (`pnpm bindings`), and doc comments become its descriptions.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

/// A `devspace.json` file: one project, a folder of related tools that share
/// clients, config files and outputs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Manifest {
    /// Path or URL of this schema, for editor completion. Ignored by DevSpace.
    #[serde(rename = "$schema", default)]
    pub schema: Option<String>,
    /// Unique id across every workspace, lowercase letters, digits and dashes, e.g. `jira-pickup`.
    pub id: String,
    /// Display name, e.g. `Jira pickup`.
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    /// The tool folder every other path is relative to: relative to this file,
    /// `~/…` or absolute, e.g. `../../Agents/jira-pickup`. Defaults to this
    /// file's folder, for a `devspace.json` kept beside its tool.
    #[serde(default)]
    pub root: Option<String>,
    /// The commands this project offers. At least one.
    #[serde(default)]
    pub tools: Vec<Tool>,
    /// Globs, relative to `root`, whose matching file names (without extension)
    /// are the client names offered by `client` params, e.g. `clients/*.env`.
    #[serde(default)]
    pub clients: Vec<String>,
    /// Files the Config tab may edit.
    #[serde(default)]
    pub config_files: Vec<ConfigFile>,
    /// Files the tools produce, shown in the Outputs tab.
    #[serde(default)]
    pub outputs: Vec<Output>,
    /// The folders an agent keeps its git worktrees in, as one `*` in the last
    /// part of a path relative to `root`, e.g. `worktrees/*`. DevSpace only
    /// reads them: branch, commits ahead of the base, and the diff.
    #[serde(default)]
    pub worktrees: Option<String>,
    /// Claude Code's `stream-json` logs of the agent's sessions (written with
    /// `--output-format stream-json --verbose`), as a glob relative to `root`,
    /// e.g. `logs/*.jsonl`. Shown in the Agent view, matched to the runs that
    /// wrote them.
    #[serde(default)]
    pub agent_logs: Option<String>,
    /// DevSpace's own runner agents, as a glob of `agent.json` files relative
    /// to `root`, e.g. `*/agent.json`. Each becomes a tool run by DevSpace's
    /// runner, named after its folder.
    #[serde(default)]
    pub agents: Option<String>,
    /// DevSpace's Apps, as a glob of `app.json` files relative to `root`,
    /// e.g. `../apps/*/app.json`: each names an App (its UI is built into
    /// DevSpace), the runner agents of this project it runs and the tools it
    /// uses, and keeps its data in its folder's `out/`.
    #[serde(default)]
    pub apps: Option<String>,
    /// A folder of pipelines, one `<id>.json` each, relative to `root`, e.g.
    /// `../pipelines`. New pipelines go in the folder of the first project
    /// (by id) that has one.
    #[serde(default)]
    pub pipelines: Option<String>,
    /// Paths, relative to `root`, that DevSpace must never open, list or index,
    /// e.g. `accounts`.
    #[serde(default)]
    pub private: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum ToolKind {
    Script,
    Agent,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Tool {
    /// Unique within the project, lowercase letters, digits and dashes.
    pub id: String,
    pub name: String,
    pub kind: ToolKind,
    #[serde(default)]
    pub description: Option<String>,
    /// The program and its arguments, run without a shell. `{name}` is replaced by
    /// that param's value. An array inside the command is a group, e.g.
    /// `["--only", "{only}"]`, dropped when a param in it has no value and
    /// repeated for each value of a `multiple` param.
    pub command: Vec<CommandPart>,
    /// Working directory, relative to `root`. Defaults to `root`.
    #[serde(default)]
    pub cwd: Option<String>,
    /// Inputs that fill the command's placeholders.
    #[serde(default)]
    pub params: Vec<Param>,
    /// Inputs passed as environment variables; `name` is the variable name.
    /// A boolean is set to `1` when on and left unset when off.
    #[serde(default)]
    pub env: Vec<Param>,
    /// Fixed environment variables set on every run.
    #[serde(default)]
    pub set_env: BTreeMap<String, String>,
    /// Variables to take from DevSpace's clients (Settings › Clients) at run
    /// time, e.g. `["JIRA_EMAIL", "JIRA_API_TOKEN", "FIGMA_TOKEN"]`: each is
    /// set from your logins, then from the run's client when the tool has a
    /// `client` param and that client is in DevSpace's clients. Only
    /// keys with a value there are set, so the tool's own `.env` still
    /// applies to the rest. Values are read by the runner when the run starts:
    /// they never reach the database, the app's window or a schedule's plist,
    /// and secret ones are masked in the run's output. Env inputs and
    /// `setEnv` win over them.
    #[serde(default)]
    pub env_from_clients: Vec<String>,
    /// The tool asks questions while it runs, so it needs the terminal.
    #[serde(default)]
    pub interactive: bool,
    /// When set, DevSpace shows this warning and asks before every run.
    #[serde(default)]
    pub confirm: Option<String>,
    /// The tool pushes, opens PRs or writes to Jira or GitHub. In a pipeline
    /// it always waits for Continue on the pipeline run's page.
    #[serde(default)]
    pub publishes: bool,
    /// A JSON file, relative to `root`, listing what this tool would publish,
    /// written by its own dry run (e.g. an earlier pipeline step). While the
    /// tool waits for Continue, the pipeline run's page shows it beside the
    /// earlier steps' reports, and a finished run's page shows it in a
    /// Preview tab; a dry-run tool that writes the file names it too, so its
    /// runs show it. See `outputs::preview` for its layout.
    #[serde(default)]
    pub preview: Option<String>,
    /// Runs that share a key never overlap: a later one waits, queued, until
    /// the earlier one ends, across every tool that names the same key.
    #[serde(default)]
    pub concurrency: Option<Concurrency>,
    /// The clients (all their repos) and repos it's for, from DevSpace's
    /// clients; every client when absent. Its pickers list only those, and a
    /// run on any other repo is refused.
    #[serde(rename = "for", default, skip_serializing_if = "Option::is_none")]
    pub only: Option<ClientScope>,
}

/// The clients and repos an agent, pipeline or tool is for, by name as
/// DevSpace's clients spell them (matched ignoring case). A client means
/// every repo in it; a repo means just that repo.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ClientScope {
    /// Clients, e.g. `Chill`: every repo in each.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clients: Vec<String>,
    /// Repos, e.g. `Fortnum_Web`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repos: Vec<String>,
}

impl ClientScope {
    /// Whether a repo is in it: named itself, or in a client it names. A
    /// repo outside DevSpace's clients has no client (`None`).
    pub fn allows(&self, repo: &str, client: Option<&str>) -> bool {
        self.repos.iter().any(|r| r.eq_ignore_ascii_case(repo))
            || client.is_some_and(|c| self.clients.iter().any(|x| x.eq_ignore_ascii_case(c)))
    }

    /// The names it lists, clients first, for messages and badges.
    pub fn names(&self) -> Vec<String> {
        self.clients.iter().chain(&self.repos).cloned().collect()
    }

    /// "Chill", "Chill and Fortnum_Web", "Chill, Acme and Fortnum_Web".
    pub fn describe(&self) -> String {
        let names = self.names();
        match names.as_slice() {
            [] => "no client".into(),
            [one] => one.clone(),
            [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
        }
    }

    /// What's wrong with it, if anything, as `<at>.for…: message`.
    pub fn problem(&self, at: &str) -> Option<String> {
        if self.clients.is_empty() && self.repos.is_empty() {
            return Some(format!(
                "{at}for: name a client or a repo, or leave it out for every client."
            ));
        }
        for (list, names) in [("clients", &self.clients), ("repos", &self.repos)] {
            if let Some(bad) = names.iter().find(|n| !crate::clients::valid_name(n)) {
                return Some(format!(
                    "{at}for.{list}: `{bad}` isn't a client or repo name (letters, digits, _ and -)."
                ));
            }
        }
        None
    }

    /// Why a run on `repo` is refused, or `None` when it's allowed.
    /// `what` is "This agent", "This pipeline"…
    pub fn refusal(&self, what: &str, repo: &str, client: Option<&str>) -> Option<String> {
        (!self.allows(repo, client)).then(|| {
            format!(
                "{what} is for {}: {repo} isn't one of its repos.",
                self.describe()
            )
        })
    }
}

/// A run's concurrency keys, from its inputs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Concurrency {
    /// Text with `{name}` placeholders for params and env inputs, e.g.
    /// `{client}/{tickets}`. An input with several values (a `multiple`
    /// param, or text with commas or spaces) gives one key per value, so a
    /// run on `DE-1 DE-2` holds both. Keys ignore case.
    pub key: String,
    /// The key when an input in `key` is empty, e.g. `{client}@pickup` for a
    /// pickup with no tickets named. Without it, such a run holds no key.
    #[serde(default)]
    pub when_empty: Option<String>,
}

/// One argument, or a group of arguments that stay or go together.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(untagged)]
pub enum CommandPart {
    Arg(String),
    Group(Vec<String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum ParamType {
    String,
    Number,
    Boolean,
    Enum,
    /// One of the names found by the project's `clients` globs.
    Client,
    /// A file path; `glob` lists suggestions.
    File,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Param {
    /// Placeholder name for params (`{name}`), variable name for env inputs.
    pub name: String,
    #[serde(rename = "type")]
    pub kind: ParamType,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub required: bool,
    /// Accepts several values. Not for booleans.
    #[serde(default)]
    pub multiple: bool,
    /// Matches the type: a string, number, boolean, or an array when `multiple`.
    #[serde(default)]
    pub default: Option<DefaultValue>,
    /// `enum` only: the allowed values.
    #[serde(default)]
    pub options: Vec<EnumOption>,
    /// `boolean` params only: the argument inserted when on, e.g. `--dry-run`.
    #[serde(default)]
    pub flag: Option<String>,
    /// `file` only: glob relative to the tool's `cwd` listing suggested files.
    #[serde(default)]
    pub glob: Option<String>,
    #[serde(default)]
    pub placeholder: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(untagged)]
pub enum DefaultValue {
    One(Scalar),
    Many(Vec<Scalar>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(untagged)]
pub enum Scalar {
    Bool(bool),
    Number(f64),
    Text(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(untagged)]
pub enum EnumOption {
    Value(String),
    Labelled { value: String, label: String },
}

impl EnumOption {
    pub fn value(&self) -> &str {
        match self {
            EnumOption::Value(v) | EnumOption::Labelled { value: v, .. } => v,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum ConfigFormat {
    Dotenv,
    Json,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConfigFile {
    /// Path or glob relative to `root`, e.g. `clients/*.env`.
    pub path: String,
    #[serde(default)]
    pub label: Option<String>,
    pub format: ConfigFormat,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Output {
    pub label: String,
    /// Glob relative to `root`, e.g. `reports/*.md`.
    pub glob: String,
}
