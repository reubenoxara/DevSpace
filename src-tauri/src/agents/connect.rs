//! Connector mode: `DevSpace __connector --manifest <path> --client <name>
//! --reads <ids> [--repo <owner/name>]`, started by Claude Code during a
//! runner agent's run as its only MCP server (JSON-RPC over stdio).
//!
//! It offers only the reads ticked on the agent (`agent.json`'s
//! `connectors`), and none of them can write:
//!
//! - Jira through curl with the client's login on stdin, only on the client's
//!   Jira (`JIRA_URL`).
//! - GitHub through `gh api -X GET` with the user's own gh login, only inside
//!   the client's repository.
//! - Figma through curl with the client's `FIGMA_TOKEN` on stdin: files,
//!   frames and frame images.
//! - Confluence pages and searches, only on the client's Confluence host.
//! - Slack threads and channels' messages, from a fixed list of read methods
//!   with the user's `SLACK_TOKEN`; never a method that posts.
//! - The client's staging Postgres (`DATABASE_URL`): one read-only statement
//!   at a time through `psql`, in a read-only transaction with a timeout, the
//!   login in psql's environment, never argv.
//! - Sigrid through curl with the user's `SIGRID_TOKEN` on stdin, `GET` only,
//!   only the repo's own customer and system (`sigrid`).
//! - Google Sheets and Docs through curl with the user's read-only OAuth
//!   login, `GET` only, and only files the ticket links or the client lists
//!   (`google`).
//!
//! The agent gets results, never a token, and the client's secret values are
//! masked in every result.
//!
//! The same reads are also made by the runner before a run starts, from
//! what the ticket links (and the repo's own Sigrid ratings and findings),
//! saved for the agent and listed in its skill as "Fetched before the run".
//! A repo reads only the services it's connected to (`clients::connections`).

use std::fs;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use base64::Engine;
use regex::Regex;
use serde_json::{Map, Value, json};

use super::Connector;
use super::run::{Client, Setup, curl, curl_quote};
use crate::runs::redact::Redactor;

/// The binary argument for connector mode.
pub const CONNECTOR_ARG: &str = "__connector";

/// The MCP server's name, so its tools are `mcp__devspace__<tool>`.
pub const SERVER: &str = "devspace";

/// Most text one read returns; Claude Code warns past about 25k tokens.
const MAX_TEXT: usize = 80_000;
/// Largest image handed to the model.
const MAX_IMAGE: usize = 5 * 1024 * 1024;
/// Largest Jira attachment downloaded.
const MAX_ATTACHMENT: u64 = 10 * 1024 * 1024;
/// Most rows a query returns to the agent.
const MAX_ROWS: usize = 500;

/// Most of one file's patch shown in a pull request.
const MAX_PATCH: usize = 4_000;

const ISSUE_FIELDS: &str = "summary,description,comment,issuetype,status,priority,labels,components,attachment,subtasks,parent,issuelinks,assignee,reporter,created,updated";

/// Where the reads come from; tests swap in a fake.
pub trait Fetch {
    /// A GET on the client's Jira, e.g. `/rest/api/2/issue/DE-1`.
    fn jira(&self, path: &str, query: &[(&str, String)]) -> Result<Vec<u8>, String>;
    /// An attachment's content, only from the client's Jira.
    fn jira_download(&self, url: &str) -> Result<Vec<u8>, String>;
    /// `gh api -X GET <endpoint>` with `params` as the query.
    fn github(
        &self,
        endpoint: &str,
        params: &[(&str, String)],
        accept: Option<&str>,
    ) -> Result<Vec<u8>, String>;
    /// A GET on Figma's API, e.g. `/v1/files/<key>`.
    fn figma(&self, path: &str, query: &[(&str, String)]) -> Result<Vec<u8>, String>;
    /// A download with no login (Figma's rendered images).
    fn download(&self, url: &str) -> Result<Vec<u8>, String>;
    /// A GET on the client's Confluence, e.g. `/rest/api/content/123`.
    fn confluence(&self, path: &str, query: &[(&str, String)]) -> Result<Vec<u8>, String>;
    /// The client's Confluence host, so only its links are fetched.
    fn confluence_host(&self) -> Option<String>;
    /// A Slack Web API read, e.g. `conversations.replies`.
    fn slack(&self, method: &str, query: &[(&str, String)]) -> Result<Vec<u8>, String>;
    /// One read-only query against the client's database, as CSV.
    fn db(&self, sql: &str) -> Result<String, String>;
    /// A GET on Sigrid's API for the repo's own system:
    /// `/<kind>/<customer>/<system>[/<more>]`.
    fn sigrid(
        &self,
        kind: &str,
        more: &[&str],
        query: &[(&str, String)],
    ) -> Result<Vec<u8>, String>;
    /// The repo's Sigrid subsystem, if it's one part of a system.
    fn sigrid_subsystem(&self) -> Option<String>;
    /// A GET on Google's Sheets or Docs API (`google::SHEETS_API/…`).
    fn google(&self, url: &str, query: &[(&str, String)]) -> Result<Vec<u8>, String>;
    /// The files the client lists in `GOOGLE_FILES`, by id.
    fn google_files(&self) -> Vec<String>;
}

/// Entry point for `DevSpace __connector …`; returns the exit status.
pub fn main(args: &[String]) -> i32 {
    match start(args) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

#[derive(Debug, PartialEq)]
struct Args {
    manifest: PathBuf,
    client: String,
    reads: Vec<Connector>,
    repo: Option<String>,
    /// The Google files the ticket links, by id.
    google_files: Vec<String>,
}

impl Args {
    fn parse(args: &[String]) -> Result<Args, String> {
        let usage = "usage: DevSpace __connector --manifest <path> --client <name> --reads <ids> [--repo <owner/name>] [--google-files <ids>]";
        let mut it = args.iter();
        let (mut manifest, mut client, mut reads, mut repo) = (None, None, None, None);
        let mut google_files = Vec::new();
        while let Some(flag) = it.next() {
            let value = it.next().ok_or(usage)?.clone();
            match flag.as_str() {
                "--manifest" => manifest = Some(PathBuf::from(value)),
                "--client" => client = Some(value),
                "--reads" => {
                    let list = value
                        .split(',')
                        .filter(|s| !s.is_empty())
                        .map(|id| Connector::from_id(id).ok_or(format!("Unknown read `{id}`.")))
                        .collect::<Result<Vec<_>, _>>()?;
                    reads = Some(list);
                }
                "--repo" => {
                    if !is_repo_slug(&value) {
                        return Err(format!("`{value}` isn't a repository like owner/name."));
                    }
                    repo = Some(value);
                }
                "--google-files" => {
                    google_files = value
                        .split(',')
                        .filter(|s| !s.is_empty())
                        .map(|id| {
                            super::google::parse_file(id)
                                .map(|f| f.id)
                                .map_err(|_| format!("`{id}` isn't a Google file id."))
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                }
                _ => return Err(usage.into()),
            }
        }
        Ok(Args {
            manifest: manifest.ok_or(usage)?,
            client: client.ok_or(usage)?,
            reads: reads.ok_or(usage)?,
            repo,
            google_files,
        })
    }
}

fn start(args: &[String]) -> Result<(), String> {
    let args = Args::parse(args)?;
    let project = crate::manifest::scan::load_project(&args.manifest, 0);
    let m = project
        .manifest
        .as_ref()
        .ok_or_else(|| format!("The manifest has problems: {}", project.errors.join("; ")))?;
    let client = Client::load(m, &PathBuf::from(&project.dir), &args.client)?;
    let secrets = client.secrets();
    let setup = Setup::from_env();
    let live = Live {
        setup: &setup,
        client: &client,
    };
    let server =
        Connectors::new(args.reads, args.repo, &live, secrets).with_google_files(args.google_files);
    let stdin = std::io::stdin();
    server.serve(stdin.lock(), &mut std::io::stdout());
    Ok(())
}

/// A Postgres connection string, `postgres://user:password@host:port/db`.
#[derive(Debug, Clone, PartialEq)]
pub struct PgUrl {
    pub host: String,
    pub port: String,
    pub user: String,
    pub password: String,
    pub database: String,
    pub sslmode: Option<String>,
}

impl PgUrl {
    pub fn parse(url: &str) -> Result<PgUrl, String> {
        let bad = || "DATABASE_URL isn't a postgres://user:password@host/database URL.".to_string();
        let rest = url
            .strip_prefix("postgres://")
            .or_else(|| url.strip_prefix("postgresql://"))
            .ok_or_else(bad)?;
        let (rest, query) = rest.split_once('?').unwrap_or((rest, ""));
        let (auth, rest) = rest.rsplit_once('@').ok_or_else(bad)?;
        let (user, password) = auth.split_once(':').unwrap_or((auth, ""));
        let (hostport, database) = rest.split_once('/').ok_or_else(bad)?;
        let (host, port) = match hostport.rsplit_once(':') {
            Some((h, p)) if p.chars().all(|c| c.is_ascii_digit()) => (h, p),
            _ => (hostport, "5432"),
        };
        if user.is_empty() || host.is_empty() || database.is_empty() {
            return Err(bad());
        }
        let sslmode = query
            .split('&')
            .find_map(|kv| kv.strip_prefix("sslmode="))
            .map(String::from);
        Ok(PgUrl {
            host: host.into(),
            port: port.into(),
            user: percent_decode(user),
            password: percent_decode(password),
            database: database.into(),
            sslmode,
        })
    }
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let hex = |b: u8| (b as char).to_digit(16);
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match (
            bytes[i],
            bytes.get(i + 1).copied().and_then(hex),
            bytes.get(i + 2).copied().and_then(hex),
        ) {
            (b'%', Some(hi), Some(lo)) => {
                out.push((hi * 16 + lo) as u8);
                i += 3;
            }
            (b, _, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// psql on this Mac: on the PATH, or where Homebrew's libpq or Postgres.app
/// put it (libpq isn't linked onto the PATH).
pub fn find_psql() -> Option<PathBuf> {
    let on_path = std::env::var_os("PATH")
        .into_iter()
        .flat_map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
        .map(|d| d.join("psql"));
    let known = [
        "/opt/homebrew/opt/libpq/bin/psql",
        "/usr/local/opt/libpq/bin/psql",
        "/Applications/Postgres.app/Contents/Versions/latest/bin/psql",
    ]
    .into_iter()
    .map(PathBuf::from);
    on_path.chain(known).find(|p| p.is_file())
}

/// One statement that only reads: `SELECT`, `WITH`, `EXPLAIN`, `SHOW`,
/// `TABLE` or `VALUES`, with no second statement after a `;`. The
/// read-only transaction refuses writes anyway; this keeps the agent to one
/// statement, so it can't leave that transaction.
pub fn read_only_sql(sql: &str) -> Result<String, String> {
    let sql = sql.trim().trim_end_matches(';').trim();
    // Find a `;` outside quotes and comments.
    let mut chars = sql.chars().peekable();
    let (mut single, mut double, mut line, mut block) = (false, false, false, false);
    while let Some(c) = chars.next() {
        match c {
            '\n' if line => line = false,
            _ if line => {}
            '*' if block && chars.peek() == Some(&'/') => {
                chars.next();
                block = false;
            }
            _ if block => {}
            '\'' if !double => single = !single,
            '"' if !single => double = !double,
            '-' if !single && !double && chars.peek() == Some(&'-') => line = true,
            '/' if !single && !double && chars.peek() == Some(&'*') => {
                chars.next();
                block = true;
            }
            ';' if !single && !double => {
                return Err("One statement at a time.".into());
            }
            _ => {}
        }
    }
    let first = sql
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with("--"))
        .unwrap_or_default()
        .trim_start_matches('(')
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if ["select", "with", "explain", "show", "table", "values"].contains(&first.as_str()) {
        Ok(sql.to_string())
    } else {
        Err(
            "Only SELECT, WITH, EXPLAIN, SHOW, TABLE or VALUES: the database is read-only here."
                .into(),
        )
    }
}

/// `CONFLUENCE_URL`, else Atlassian Cloud's `JIRA_URL` + `/wiki`.
fn confluence_base(client: &Client) -> Result<String, String> {
    match client.var("CONFLUENCE_URL") {
        Ok(url) => Ok(url.trim_end_matches('/').to_string()),
        Err(_) => client
            .var("JIRA_URL")
            .map(|u| format!("{}/wiki", u.trim_end_matches('/')))
            .map_err(|_| "Set CONFLUENCE_URL (or JIRA_URL) in the client's settings.".into()),
    }
}

/// `acme.atlassian.net` from `https://acme.atlassian.net/wiki`.
fn host_of(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    Some(rest.split(['/', '?', '#']).next()?.to_ascii_lowercase())
}

/// The real reads: curl and gh.
pub struct Live<'a> {
    pub setup: &'a Setup,
    pub client: &'a Client,
}

fn query_args(query: &[(&str, String)]) -> Vec<String> {
    let mut args = vec!["-G".to_string()];
    for (k, v) in query {
        args.push("--data-urlencode".into());
        args.push(format!("{k}={v}"));
    }
    args
}

fn refs(args: &[String]) -> Vec<&str> {
    args.iter().map(String::as_str).collect()
}

/// Whether `url` is on the Jira at `base`, so the login is never sent
/// anywhere else.
fn on_jira(url: &str, base: &str) -> bool {
    let base = base.trim_end_matches('/');
    url.strip_prefix(base)
        .is_some_and(|rest| rest.starts_with('/'))
}

impl Fetch for Live<'_> {
    fn jira(&self, path: &str, query: &[(&str, String)]) -> Result<Vec<u8>, String> {
        let base = self.client.var("JIRA_URL")?.trim_end_matches('/');
        let mut args = query_args(query);
        args.extend(["-H".into(), "Accept: application/json".into()]);
        args.push(format!("{base}{path}"));
        self.client.curl(self.setup, &refs(&args))
    }

    fn jira_download(&self, url: &str) -> Result<Vec<u8>, String> {
        if !on_jira(url, self.client.var("JIRA_URL")?) {
            return Err("That attachment isn't on the client's Jira.".into());
        }
        let max = MAX_ATTACHMENT.to_string();
        self.client
            .curl(self.setup, &["-L", "--max-filesize", &max, url])
    }

    fn github(
        &self,
        endpoint: &str,
        params: &[(&str, String)],
        accept: Option<&str>,
    ) -> Result<Vec<u8>, String> {
        let mut cmd = Command::new(&self.setup.gh);
        // -X GET turns every -f into the query: nothing is ever sent as a body.
        cmd.args(["api", "-X", "GET", endpoint]);
        if let Some(a) = accept {
            cmd.arg("-H").arg(format!("Accept: {a}"));
        }
        for (k, v) in params {
            cmd.arg("-f").arg(format!("{k}={v}"));
        }
        let o = cmd.output().map_err(|e| format!("Couldn't run gh: {e}"))?;
        if o.status.success() {
            Ok(o.stdout)
        } else {
            Err(format!(
                "GitHub: {}",
                String::from_utf8_lossy(&o.stderr).trim()
            ))
        }
    }

    fn figma(&self, path: &str, query: &[(&str, String)]) -> Result<Vec<u8>, String> {
        let token = self.client.var("FIGMA_TOKEN")?;
        let config = format!(
            "header = {}\n",
            curl_quote(&format!("X-Figma-Token: {token}"))
        );
        let mut args = query_args(query);
        args.push(format!("https://api.figma.com{path}"));
        curl(self.setup, &config, &refs(&args)).map_err(|e| format!("Figma: {e}"))
    }

    fn confluence(&self, path: &str, query: &[(&str, String)]) -> Result<Vec<u8>, String> {
        let base = confluence_base(self.client)?;
        let mut args = query_args(query);
        args.extend(["-H".into(), "Accept: application/json".into()]);
        args.push(format!("{base}{path}"));
        self.client
            .curl(self.setup, &refs(&args))
            .map_err(|e| format!("Confluence: {e}"))
    }

    fn confluence_host(&self) -> Option<String> {
        confluence_base(self.client).ok().and_then(|b| host_of(&b))
    }

    fn db(&self, sql: &str) -> Result<String, String> {
        let url = PgUrl::parse(self.client.var("DATABASE_URL")?)?;
        let psql = find_psql().ok_or("The database reads need psql: brew install libpq.")?;
        // The login goes in the environment, never argv, and every query runs
        // in a read-only transaction with a timeout.
        let mut cmd = Command::new(psql);
        cmd.args(["-X", "--csv", "-v", "ON_ERROR_STOP=1", "-c", sql])
            .env("PGHOST", &url.host)
            .env("PGPORT", &url.port)
            .env("PGUSER", &url.user)
            .env("PGPASSWORD", &url.password)
            .env("PGDATABASE", &url.database)
            .env(
                "PGOPTIONS",
                "-c default_transaction_read_only=on -c statement_timeout=15000",
            )
            .env("PGCONNECT_TIMEOUT", "10")
            .env("PGAPPNAME", "devspace")
            .env_remove("PGSERVICE")
            .env_remove("PGSERVICEFILE")
            .stdin(std::process::Stdio::null());
        if let Some(mode) = &url.sslmode {
            cmd.env("PGSSLMODE", mode);
        }
        let o = cmd
            .output()
            .map_err(|e| format!("Couldn't run psql: {e}"))?;
        if o.status.success() {
            Ok(String::from_utf8_lossy(&o.stdout).into_owned())
        } else {
            Err(format!(
                "Database: {}",
                String::from_utf8_lossy(&o.stderr).trim()
            ))
        }
    }

    fn slack(&self, method: &str, query: &[(&str, String)]) -> Result<Vec<u8>, String> {
        // Only reads: a fixed list of methods, never one that posts.
        const READS: &[&str] = &[
            "auth.test",
            "conversations.replies",
            "conversations.history",
            "conversations.list",
            "users.info",
        ];
        if !READS.contains(&method) {
            return Err(format!("Slack: `{method}` isn't a read DevSpace makes."));
        }
        let token = self.client.var("SLACK_TOKEN")?;
        let config = format!(
            "header = {}\n",
            curl_quote(&format!("Authorization: Bearer {token}"))
        );
        let mut args = query_args(query);
        args.push(format!("https://slack.com/api/{method}"));
        let body = curl(self.setup, &config, &refs(&args)).map_err(|e| format!("Slack: {e}"))?;
        let v: Value = serde_json::from_slice(&body).map_err(|_| "Slack's answer wasn't JSON.")?;
        if v["ok"].as_bool() == Some(true) {
            Ok(body)
        } else {
            Err(format!(
                "Slack: {}",
                v["error"].as_str().unwrap_or("it refused the read")
            ))
        }
    }

    fn download(&self, url: &str) -> Result<Vec<u8>, String> {
        if !url.starts_with("https://") {
            return Err("Only https downloads.".into());
        }
        let max = MAX_IMAGE.to_string();
        curl(self.setup, "", &["-L", "--max-filesize", &max, url])
    }

    fn sigrid(
        &self,
        kind: &str,
        more: &[&str],
        query: &[(&str, String)],
    ) -> Result<Vec<u8>, String> {
        let (customer, system, _) = super::sigrid::scope(self.client)?;
        let url = super::sigrid::url(kind, &customer, &system, more)?;
        let token = self.client.var("SIGRID_TOKEN")?;
        let config = format!(
            "header = {}\n",
            curl_quote(&format!("Authorization: Bearer {token}"))
        );
        // -G: the query goes in the URL; nothing is ever sent as a body.
        let mut args = query_args(query);
        args.extend(["-H".into(), "Accept: application/json".into(), url]);
        curl(self.setup, &config, &refs(&args)).map_err(|e| {
            if e.contains("401") || e.contains("403") {
                format!("Sigrid: {e} (is SIGRID_TOKEN right, and still in its year?)")
            } else {
                format!("Sigrid: {e}")
            }
        })
    }

    fn sigrid_subsystem(&self) -> Option<String> {
        super::sigrid::scope(self.client).ok().and_then(|s| s.2)
    }

    fn google(&self, url: &str, query: &[(&str, String)]) -> Result<Vec<u8>, String> {
        super::google::get(self.setup, self.client, url, query)
    }

    fn google_files(&self) -> Vec<String> {
        super::google::listed_files(self.client)
    }
}

/// What a read returns.
enum Out {
    Text(String),
    Image {
        note: String,
        png: Vec<u8>,
        mime: String,
    },
}

/// The MCP server: the ticked reads over a `Fetch`.
pub struct Connectors<'a> {
    reads: Vec<Connector>,
    repo: Option<String>,
    fetch: &'a dyn Fetch,
    redactor: Redactor,
    /// The Google files the ticket links: readable beside the client's own
    /// list.
    google_files: Vec<String>,
}

impl<'a> Connectors<'a> {
    pub fn new(
        reads: Vec<Connector>,
        repo: Option<String>,
        fetch: &'a dyn Fetch,
        secrets: Vec<String>,
    ) -> Self {
        Connectors {
            reads,
            repo,
            fetch,
            redactor: Redactor::new(secrets),
            google_files: Vec::new(),
        }
    }

    /// Lets the reads open the Google files the ticket links, by id.
    pub fn with_google_files(mut self, ids: Vec<String>) -> Self {
        self.google_files = ids;
        self
    }

    /// Answers JSON-RPC requests, one per line, until stdin closes.
    pub fn serve(&self, input: impl BufRead, out: &mut dyn Write) {
        for line in input.lines().map_while(Result::ok) {
            if line.trim().is_empty() {
                continue;
            }
            if let Some(reply) = self.handle(&line) {
                let _ = writeln!(out, "{reply}");
                let _ = out.flush();
            }
        }
    }

    /// The reply to one message; notifications get none.
    fn handle(&self, line: &str) -> Option<Value> {
        let Ok(msg) = serde_json::from_str::<Value>(line) else {
            return Some(json!({
                "jsonrpc": "2.0", "id": null,
                "error": { "code": -32700, "message": "Parse error" },
            }));
        };
        let id = msg.get("id").filter(|id| !id.is_null())?.clone();
        let result = match msg["method"].as_str().unwrap_or_default() {
            "initialize" => json!({
                "protocolVersion": msg["params"]["protocolVersion"]
                    .as_str()
                    .unwrap_or("2025-06-18"),
                "capabilities": { "tools": {} },
                "serverInfo": { "name": SERVER, "version": env!("CARGO_PKG_VERSION") },
                "instructions": "Read-only reads of the client's services (Jira, GitHub, Figma, Confluence, Slack, its database, Sigrid, Google Sheets and Docs), made by DevSpace with the client's logins. Nothing here can write.",
            }),
            "ping" => json!({}),
            "tools/list" => json!({ "tools": self.tools() }),
            "tools/call" => self.call(&msg["params"]),
            _ => {
                return Some(json!({
                    "jsonrpc": "2.0", "id": id,
                    "error": { "code": -32601, "message": "Method not found" },
                }));
            }
        };
        Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
    }

    fn tools(&self) -> Vec<Value> {
        self.reads.iter().map(|c| tool_definition(*c)).collect()
    }

    fn call(&self, params: &Value) -> Value {
        let name = params["name"].as_str().unwrap_or_default();
        let args = &params["arguments"];
        let result = match self.reads.iter().find(|c| c.tool() == name) {
            Some(c) => self.read(*c, args),
            None => Err(format!("This agent has no read called `{name}`.")),
        };
        match result {
            Ok(Out::Text(text)) => json!({
                "content": [{ "type": "text", "text": self.redactor.mask_text(&cap(&text, MAX_TEXT)) }],
                "isError": false,
            }),
            Ok(Out::Image { note, png, mime }) => json!({
                "content": [
                    { "type": "text", "text": self.redactor.mask_text(&note) },
                    { "type": "image", "mimeType": mime,
                      "data": base64::engine::general_purpose::STANDARD.encode(png) },
                ],
                "isError": false,
            }),
            Err(e) => json!({
                "content": [{ "type": "text", "text": self.redactor.mask_text(&e) }],
                "isError": true,
            }),
        }
    }

    fn read(&self, c: Connector, args: &Value) -> Result<Out, String> {
        match c {
            Connector::JiraIssue => self.jira_issue(args),
            Connector::JiraSearch => self.jira_search(args),
            Connector::JiraAttachment => self.jira_attachment(args),
            Connector::GithubPr => self.github_pr(args),
            Connector::GithubIssue => self.github_issue(args),
            Connector::GithubFile => self.github_file(args),
            Connector::GithubSearch => self.github_search(args),
            Connector::FigmaFile => self.figma_file(args),
            Connector::FigmaNode => self.figma_node(args),
            Connector::FigmaImage => self.figma_image(args),
            Connector::ConfluencePage => self.confluence_page(args),
            Connector::ConfluenceSearch => self.confluence_search(args),
            Connector::SlackThread => self.slack_thread(args),
            Connector::SlackChannel => self.slack_channel(args),
            Connector::DbSchema => self.db_schema(args),
            Connector::DbQuery => self.db_query(args),
            Connector::SigridRatings => self.sigrid_ratings(),
            Connector::SigridChanges => self.sigrid_changes(args),
            Connector::SigridSecurity => self.sigrid_findings("security", args),
            Connector::SigridReliability => self.sigrid_findings("reliability", args),
            Connector::SigridDependencies => self.sigrid_dependencies(),
            Connector::SigridRefactoring => self.sigrid_refactoring(args),
            Connector::GoogleSheet => self.google_sheet(args),
            Connector::GoogleDoc => self.google_doc(args),
        }
    }

    /// The Google file `args` names, if this run may read it: the ticket
    /// links it or the client lists it.
    fn google_target(
        &self,
        args: &Value,
        want: super::google::Kind,
    ) -> Result<super::google::FileRef, String> {
        let f = super::google::parse_file(text_arg(args, "file", 2_000)?)?;
        if f.kind.is_some_and(|k| k != want) {
            return Err(match want {
                super::google::Kind::Sheet => "That's a Google Doc: read it with google_doc.",
                super::google::Kind::Doc => "That's a Google Sheet: read it with google_sheet.",
            }
            .into());
        }
        if !self.google_files.contains(&f.id) && !self.fetch.google_files().contains(&f.id) {
            return Err(
                "That file isn't linked from the ticket or listed in the client's GOOGLE_FILES, so it can't be read here."
                    .into(),
            );
        }
        Ok(f)
    }

    fn google_sheet(&self, args: &Value) -> Result<Out, String> {
        let f = self.google_target(args, super::google::Kind::Sheet)?;
        let range = args["range"]
            .as_str()
            .map(str::trim)
            .filter(|r| !r.is_empty())
            .map(String::from);
        if range
            .as_ref()
            .is_some_and(|r| r.len() > 200 || r.contains('\n'))
        {
            return Err("`range` should be A1 notation like Chill!A1:H50.".into());
        }
        Ok(Out::Text(self.sheet_text(&f, range)?))
    }

    /// A sheet's tabs and the values of `range`, else of the tab its link
    /// names, else of the first tab.
    fn sheet_text(
        &self,
        f: &super::google::FileRef,
        range: Option<String>,
    ) -> Result<String, String> {
        use super::google::{SHEETS_API, quote_tab, sheet_summary, tabs};
        let meta = parse(self.fetch.google(
            &format!("{SHEETS_API}/{}", f.id),
            &[(
                "fields",
                "properties.title,sheets.properties(sheetId,title,gridProperties(rowCount,columnCount))"
                    .into(),
            )],
        )?)?;
        let range = match range {
            Some(r) => r,
            None => {
                let all = tabs(&meta);
                let tab = f
                    .gid
                    .as_ref()
                    .and_then(|g| all.iter().find(|t| &t.0 == g))
                    .or_else(|| all.first())
                    .ok_or("That spreadsheet has no tabs.")?;
                quote_tab(&tab.1)
            }
        };
        let values = parse(self.fetch.google(
            &format!("{SHEETS_API}/{}/values/{}", f.id, encode(&range)),
            &[("valueRenderOption", "FORMATTED_VALUE".into())],
        )?)?;
        Ok(pretty(&sheet_summary(&meta, &values)))
    }

    fn google_doc(&self, args: &Value) -> Result<Out, String> {
        let f = self.google_target(args, super::google::Kind::Doc)?;
        Ok(Out::Text(self.doc_text(&f)?))
    }

    fn doc_text(&self, f: &super::google::FileRef) -> Result<String, String> {
        let doc = parse(self.fetch.google(
            &format!("{}/{}", super::google::DOCS_API, f.id),
            &[("fields", "title,body".into())],
        )?)?;
        Ok(super::google::doc_text(&doc))
    }

    fn sigrid_ratings(&self) -> Result<Out, String> {
        let maintainability = parse(self.fetch.sigrid(
            "maintainability",
            &[],
            &[("technologyStats", "true".into())],
        )?)?;
        // Architecture quality is a capability of its own; without it the
        // ratings still come back.
        let architecture = self
            .fetch
            .sigrid("architecture-quality", &[], &[])
            .ok()
            .and_then(|b| parse(b).ok())
            .unwrap_or(Value::Null);
        Ok(Out::Text(pretty(&json!({
            "maintainability": maintainability,
            "architecture": architecture,
        }))))
    }

    fn sigrid_changes(&self, args: &Value) -> Result<Out, String> {
        let date = |k: &str| -> Result<String, String> {
            let d = text_arg(args, k, 10)?;
            let ok = d.len() == 10
                && d.chars().enumerate().all(|(i, c)| {
                    if i == 4 || i == 7 {
                        c == '-'
                    } else {
                        c.is_ascii_digit()
                    }
                });
            if ok {
                Ok(d.to_string())
            } else {
                Err(format!("`{k}` should be a date like 2026-11-01."))
            }
        };
        let kind = args["type"].as_str().unwrap_or("NEW_AND_CHANGED_CODE");
        if ![
            "NEW_AND_CHANGED_CODE",
            "NEW_CODE",
            "CHANGED_CODE",
            "REMOVED_CODE",
        ]
        .contains(&kind)
        {
            return Err(
                "`type` is NEW_AND_CHANGED_CODE, NEW_CODE, CHANGED_CODE or REMOVED_CODE.".into(),
            );
        }
        let body = self.fetch.sigrid(
            "delta-quality",
            &[],
            &[
                ("type", kind.to_string()),
                ("startDate", date("startDate")?),
                ("endDate", date("endDate")?),
            ],
        )?;
        Ok(Out::Text(pretty(&parse(body)?)))
    }

    fn sigrid_findings(&self, which: &str, args: &Value) -> Result<Out, String> {
        let paths: Vec<String> = match &args["paths"] {
            Value::Array(a) => a
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .take(200)
                .collect(),
            Value::String(p) if !p.is_empty() => vec![p.clone()],
            _ => vec![],
        };
        let text = self.sigrid_findings_text(which, &paths)?;
        Ok(Out::Text(text))
    }

    /// Open findings of one kind, kept to `paths` when given.
    fn sigrid_findings_text(&self, which: &str, paths: &[String]) -> Result<String, String> {
        let kind = format!("{which}-findings");
        let answer = parse(self.fetch.sigrid(&kind, &[], &[])?)?;
        let subsystem = self.fetch.sigrid_subsystem();
        let (open, note) = super::sigrid::open_findings(&answer, subsystem.as_deref(), paths);
        Ok(super::sigrid::findings_text(which, &open, &note))
    }

    fn sigrid_dependencies(&self) -> Result<Out, String> {
        let sbom = parse(self.fetch.sigrid(
            "osh-findings",
            &[],
            &[("vulnerable", "true".into())],
        )?)?;
        Ok(Out::Text(pretty(&super::sigrid::vulnerable_dependencies(
            &sbom,
        ))))
    }

    fn sigrid_refactoring(&self, args: &Value) -> Result<Out, String> {
        let property = text_arg(args, "property", 40)?;
        if !super::sigrid::PROPERTIES.contains(&property) {
            return Err(format!(
                "`property` is one of {}.",
                super::sigrid::PROPERTIES.join(", ")
            ));
        }
        let count = args["count"].as_u64().unwrap_or(10).clamp(1, 50);
        let mut query = vec![("count", count.to_string())];
        if let Some(t) = args["technology"].as_str().filter(|t| !t.is_empty()) {
            if !t
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            {
                return Err("`technology` is a name like php or typescript.".into());
            }
            query.push(("technology", t.to_string()));
        }
        let body = self
            .fetch
            .sigrid("refactoring-candidates", &[property], &query)?;
        Ok(Out::Text(pretty(&parse(body)?)))
    }

    fn jira_issue(&self, args: &Value) -> Result<Out, String> {
        let key = issue_key(args)?;
        let issue = parse(self.fetch.jira(
            &format!("/rest/api/2/issue/{key}"),
            &[("fields", ISSUE_FIELDS.into())],
        )?)?;
        Ok(Out::Text(pretty(&trim_issue(&issue))))
    }

    fn jira_search(&self, args: &Value) -> Result<Out, String> {
        let jql = text_arg(args, "jql", 2_000)?;
        let limit = args["limit"].as_u64().unwrap_or(20).clamp(1, 50);
        let query = [
            ("jql", jql.to_string()),
            ("maxResults", limit.to_string()),
            (
                "fields",
                "summary,status,issuetype,priority,updated,assignee".into(),
            ),
        ];
        // Jira Cloud moved search to /search/jql; older servers only have /search.
        let body = self
            .fetch
            .jira("/rest/api/2/search/jql", &query)
            .or_else(|e| {
                if e.contains("404") || e.contains("410") {
                    self.fetch.jira("/rest/api/2/search", &query)
                } else {
                    Err(e)
                }
            })?;
        let found = parse(body)?;
        let issues: Vec<Value> = list(&found["issues"])
            .map(|i| {
                let f = &i["fields"];
                prune(json!({
                    "key": i["key"],
                    "summary": f["summary"],
                    "type": f["issuetype"]["name"],
                    "status": f["status"]["name"],
                    "priority": f["priority"]["name"],
                    "assignee": f["assignee"]["displayName"],
                    "updated": f["updated"],
                }))
            })
            .collect();
        Ok(Out::Text(pretty(&json!({ "issues": issues }))))
    }

    fn jira_attachment(&self, args: &Value) -> Result<Out, String> {
        let key = issue_key(args)?;
        let filename = text_arg(args, "filename", 500)?;
        let issue = parse(self.fetch.jira(
            &format!("/rest/api/2/issue/{key}"),
            &[("fields", "attachment".into())],
        )?)?;
        let a = list(&issue["fields"]["attachment"])
            .find(|a| a["filename"].as_str() == Some(filename))
            .ok_or_else(|| format!("{key} has no attachment called `{filename}`."))?;
        let size = a["size"].as_u64().unwrap_or(0);
        if size > MAX_ATTACHMENT {
            return Err(format!("{filename} is larger than 10 MB."));
        }
        let mime = a["mimeType"].as_str().unwrap_or_default().to_string();
        let url = a["content"]
            .as_str()
            .ok_or("Jira gave no link for that attachment.")?;
        if mime.starts_with("image/") {
            let bytes = self.fetch.jira_download(url)?;
            if bytes.len() > MAX_IMAGE {
                return Err(format!("{filename} is too large to show (over 5 MB)."));
            }
            Ok(Out::Image {
                note: format!("{filename} from {key}"),
                png: bytes,
                mime,
            })
        } else if is_text_mime(&mime) {
            let bytes = self.fetch.jira_download(url)?;
            Ok(Out::Text(String::from_utf8_lossy(&bytes).into_owned()))
        } else {
            Err(format!(
                "{filename} is {mime}: only images and text attachments can be read."
            ))
        }
    }

    fn repo(&self) -> Result<&str, String> {
        self.repo
            .as_deref()
            .ok_or_else(|| "GitHub reads need the client's REPO_DIR.".into())
    }

    fn gh(&self, endpoint: &str, params: &[(&str, String)]) -> Result<Value, String> {
        parse(self.fetch.github(endpoint, params, None)?)
    }

    fn github_pr(&self, args: &Value) -> Result<Out, String> {
        let repo = self.repo()?;
        let n = number_arg(args)?;
        let base = format!("repos/{repo}/pulls/{n}");
        let page = [("per_page", "100".to_string())];
        let pr = self.gh(&base, &[])?;
        let files = self.gh(&format!("{base}/files"), &page)?;
        let reviews = self.gh(&format!("{base}/reviews"), &page)?;
        let threads = self.gh(&format!("{base}/comments"), &page)?;
        let comments = self.gh(&format!("repos/{repo}/issues/{n}/comments"), &page)?;
        let out = json!({
            "number": pr["number"],
            "title": pr["title"],
            "state": pr["state"],
            "merged": pr["merged"],
            "draft": pr["draft"],
            "author": pr["user"]["login"],
            "branch": pr["head"]["ref"],
            "base": pr["base"]["ref"],
            "created_at": pr["created_at"],
            "updated_at": pr["updated_at"],
            "body": pr["body"],
            "files": list(&files).map(|f| prune(json!({
                "path": f["filename"],
                "status": f["status"],
                "additions": f["additions"],
                "deletions": f["deletions"],
                "patch": f["patch"].as_str().map(|p| cap(p, MAX_PATCH)),
            }))).collect::<Vec<_>>(),
            "reviews": list(&reviews).map(|r| prune(json!({
                "author": r["user"]["login"],
                "state": r["state"],
                "body": r["body"].as_str().filter(|b| !b.is_empty()),
                "submitted_at": r["submitted_at"],
            }))).collect::<Vec<_>>(),
            "review_comments": list(&threads).map(|c| prune(json!({
                "id": c["id"],
                "in_reply_to": c["in_reply_to_id"],
                "author": c["user"]["login"],
                "path": c["path"],
                "line": c["line"],
                "body": c["body"],
                "created_at": c["created_at"],
            }))).collect::<Vec<_>>(),
            "comments": list(&comments).map(comment).collect::<Vec<_>>(),
        });
        Ok(Out::Text(pretty(&prune(out))))
    }

    fn github_issue(&self, args: &Value) -> Result<Out, String> {
        let repo = self.repo()?;
        let n = number_arg(args)?;
        let issue = self.gh(&format!("repos/{repo}/issues/{n}"), &[])?;
        let comments = self.gh(
            &format!("repos/{repo}/issues/{n}/comments"),
            &[("per_page", "100".into())],
        )?;
        let out = json!({
            "number": issue["number"],
            "title": issue["title"],
            "state": issue["state"],
            "author": issue["user"]["login"],
            "labels": list(&issue["labels"]).map(|l| l["name"].clone()).collect::<Vec<_>>(),
            "created_at": issue["created_at"],
            "body": issue["body"],
            "comments": list(&comments).map(comment).collect::<Vec<_>>(),
        });
        Ok(Out::Text(pretty(&prune(out))))
    }

    fn github_file(&self, args: &Value) -> Result<Out, String> {
        let repo = self.repo()?;
        let path = text_arg(args, "path", 1_000)?.trim_matches('/');
        let segments: Vec<&str> = path.split('/').collect();
        if segments
            .iter()
            .any(|s| s.is_empty() || *s == "." || *s == "..")
        {
            return Err(format!("`{path}` isn't a path in the repository."));
        }
        let encoded: Vec<String> = segments.iter().map(|s| encode(s)).collect();
        let mut params = Vec::new();
        if let Some(r) = args["ref"].as_str().filter(|r| !r.is_empty()) {
            if !is_git_ref(r) {
                return Err(format!("`{r}` isn't a branch, tag or commit."));
            }
            params.push(("ref", r.to_string()));
        }
        let bytes = self.fetch.github(
            &format!("repos/{repo}/contents/{}", encoded.join("/")),
            &params,
            Some("application/vnd.github.raw"),
        )?;
        String::from_utf8(bytes)
            .map(Out::Text)
            .map_err(|_| format!("{path} isn't a text file."))
    }

    fn github_search(&self, args: &Value) -> Result<Out, String> {
        let repo = self.repo()?;
        let query = text_arg(args, "query", 256)?;
        let q = format!("{} repo:{repo}", search_terms(query));
        let found = parse(self.fetch.github(
            "search/code",
            &[("q", q), ("per_page", "20".into())],
            Some("application/vnd.github.text-match+json"),
        )?)?;
        let items: Vec<Value> = list(&found["items"])
            .map(|i| {
                json!({
                    "path": i["path"],
                    "matches": list(&i["text_matches"]).map(|m| m["fragment"].clone()).collect::<Vec<_>>(),
                })
            })
            .collect();
        Ok(Out::Text(pretty(
            &json!({ "total": found["total_count"], "items": items }),
        )))
    }

    fn confluence_page(&self, args: &Value) -> Result<Out, String> {
        let id = confluence_page_id(text_arg(args, "page", 2_000)?)
            .ok_or("Give `page`: a Confluence page's id or link.")?;
        let page = parse(self.fetch.confluence(
            &format!("/rest/api/content/{id}"),
            &[("expand", "body.storage,version,space,ancestors".into())],
        )?)?;
        let body = page["body"]["storage"]["value"]
            .as_str()
            .unwrap_or_default();
        Ok(Out::Text(pretty(&prune(json!({
            "id": page["id"],
            "title": page["title"],
            "space": page["space"]["name"],
            "parents": list(&page["ancestors"]).map(|a| a["title"].clone()).collect::<Vec<_>>(),
            "version": page["version"]["number"],
            "updated": page["version"]["when"],
            "updated_by": page["version"]["by"]["displayName"],
            "text": html_text(body),
        })))))
    }

    fn confluence_search(&self, args: &Value) -> Result<Out, String> {
        let query = text_arg(args, "query", 1_000)?;
        // Words become a text search; anything with an operator is CQL.
        let cql = if query.contains(['=', '~']) {
            query.to_string()
        } else {
            format!("text ~ \"{}\" AND type = page", query.replace('"', ""))
        };
        let limit = args["limit"].as_u64().unwrap_or(15).clamp(1, 30);
        let found = parse(self.fetch.confluence(
            "/rest/api/search",
            &[("cql", cql), ("limit", limit.to_string())],
        )?)?;
        let results: Vec<Value> = list(&found["results"])
            .map(|r| {
                prune(json!({
                    "id": r["content"]["id"],
                    "title": r["title"].as_str().map(|t| t.replace("@@@hl@@@", "").replace("@@@endhl@@@", "")),
                    "space": r["resultGlobalContainer"]["title"],
                    "excerpt": r["excerpt"].as_str().map(|t| html_text(&t.replace("@@@hl@@@", "").replace("@@@endhl@@@", ""))),
                    "updated": r["lastModified"],
                }))
            })
            .collect();
        Ok(Out::Text(pretty(&json!({ "results": results }))))
    }

    /// Slack messages with names for people and plain links.
    fn slack_messages<'v>(&self, messages: impl Iterator<Item = &'v Value>) -> Vec<Value> {
        let mut names: std::collections::HashMap<String, String> = Default::default();
        let mut name = |id: &str| -> String {
            if let Some(n) = names.get(id) {
                return n.clone();
            }
            let n = if names.len() < 40 {
                self.fetch
                    .slack("users.info", &[("user", id.to_string())])
                    .ok()
                    .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
                    .and_then(|v| {
                        let p = &v["user"]["profile"];
                        p["display_name"]
                            .as_str()
                            .filter(|n| !n.is_empty())
                            .or_else(|| p["real_name"].as_str())
                            .map(String::from)
                    })
                    .unwrap_or_else(|| id.to_string())
            } else {
                id.to_string()
            };
            names.insert(id.to_string(), n.clone());
            n
        };
        messages
            .map(|m| {
                let who = m["user"]
                    .as_str()
                    .map(&mut name)
                    .or_else(|| m["username"].as_str().map(String::from));
                let text = slack_text(m["text"].as_str().unwrap_or_default(), &mut name);
                prune(json!({
                    "who": who,
                    "at": m["ts"].as_str().and_then(slack_time),
                    "text": text,
                    "replies": m["reply_count"],
                    "files": list(&m["files"]).filter_map(|f| f["name"].as_str()).collect::<Vec<_>>(),
                }))
            })
            .collect()
    }

    fn slack_thread(&self, args: &Value) -> Result<Out, String> {
        let link = text_arg(args, "link", 2_000)?;
        let (channel, ts) =
            slack_thread_link(link).ok_or("Give `link`: a Slack message link (Copy link).")?;
        let found = parse(self.fetch.slack(
            "conversations.replies",
            &[
                ("channel", channel.clone()),
                ("ts", ts.clone()),
                ("limit", "200".into()),
            ],
        )?)?;
        let messages = self.slack_messages(list(&found["messages"]));
        Ok(Out::Text(pretty(&json!({
            "channel": channel,
            "thread": ts,
            "messages": messages,
        }))))
    }

    fn slack_channel(&self, args: &Value) -> Result<Out, String> {
        let given = text_arg(args, "channel", 2_000)?;
        let limit = args["limit"].as_u64().unwrap_or(50).clamp(1, 200);
        let id = match slack_channel_id(given) {
            Some(id) => id,
            None => {
                let want = given.trim_start_matches('#').to_lowercase();
                let all = parse(self.fetch.slack(
                    "conversations.list",
                    &[
                        ("types", "public_channel,private_channel".into()),
                        ("exclude_archived", "true".into()),
                        ("limit", "1000".into()),
                    ],
                )?)?;
                list(&all["channels"])
                    .find(|c| c["name"].as_str() == Some(want.as_str()))
                    .and_then(|c| c["id"].as_str().map(String::from))
                    .ok_or_else(|| format!("No channel called #{want} that this token can read."))?
            }
        };
        let found = parse(self.fetch.slack(
            "conversations.history",
            &[("channel", id.clone()), ("limit", limit.to_string())],
        )?)?;
        // Slack lists the newest first; read them in order.
        let newest_first: Vec<&Value> = list(&found["messages"]).collect();
        let messages = self.slack_messages(newest_first.into_iter().rev());
        Ok(Out::Text(pretty(
            &json!({ "channel": id, "messages": messages }),
        )))
    }

    fn db_schema(&self, args: &Value) -> Result<Out, String> {
        let filter = args["table"]
            .as_str()
            .map(str::trim)
            .filter(|t| !t.is_empty());
        if let Some(t) = filter
            && !t
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
        {
            return Err("`table` is a name like orders or shop.orders.".into());
        }
        let mut sql = String::from(
            "SELECT table_schema, table_name, column_name, data_type, is_nullable FROM information_schema.columns WHERE table_schema NOT IN ('pg_catalog', 'information_schema')",
        );
        if let Some(t) = filter {
            let (schema, table) = t.split_once('.').map_or((None, t), |(s, t)| (Some(s), t));
            sql.push_str(&format!(" AND table_name = '{table}'"));
            if let Some(s) = schema {
                sql.push_str(&format!(" AND table_schema = '{s}'"));
            }
        }
        sql.push_str(" ORDER BY table_schema, table_name, ordinal_position");
        let csv = self.fetch.db(&sql)?;
        let mut tables: Vec<(String, Vec<String>)> = Vec::new();
        for row in csv.lines().skip(1) {
            let cols: Vec<&str> = row.split(',').collect();
            let [schema, table, column, kind, nullable] = cols[..] else {
                continue;
            };
            let name = format!("{schema}.{table}");
            let col = format!(
                "{column} {kind}{}",
                if nullable == "YES" { "" } else { " not null" }
            );
            match tables.last_mut() {
                Some((n, cols)) if *n == name => cols.push(col),
                _ => tables.push((name, vec![col])),
            }
        }
        let out: Vec<Value> = tables
            .into_iter()
            .map(|(name, columns)| json!({ "table": name, "columns": columns }))
            .collect();
        Ok(Out::Text(pretty(&json!({ "tables": out }))))
    }

    fn db_query(&self, args: &Value) -> Result<Out, String> {
        let sql = read_only_sql(text_arg(args, "sql", 20_000)?)?;
        let csv = self.fetch.db(&sql)?;
        let mut lines = csv.lines();
        let header = lines.next().unwrap_or_default();
        let rows: Vec<&str> = lines.collect();
        let shown = rows.len().min(MAX_ROWS);
        let mut text = format!("{header}\n{}", rows[..shown].join("\n"));
        if rows.len() > shown {
            text.push_str(&format!(
                "\n… ({} more rows: add a LIMIT or narrow the query)",
                rows.len() - shown
            ));
        }
        Ok(Out::Text(format!(
            "{} row{} (CSV)\n{text}",
            rows.len(),
            if rows.len() == 1 { "" } else { "s" }
        )))
    }

    fn figma_file(&self, args: &Value) -> Result<Out, String> {
        let (key, _) = figma_target(args)?;
        let file = parse(
            self.fetch
                .figma(&format!("/v1/files/{key}"), &[("depth", "2".into())])?,
        )?;
        let pages: Vec<Value> = list(&file["document"]["children"])
            .map(|p| {
                json!({
                    "id": p["id"],
                    "name": p["name"],
                    "frames": list(&p["children"]).map(|f| json!({
                        "id": f["id"], "name": f["name"], "type": f["type"],
                    })).collect::<Vec<_>>(),
                })
            })
            .collect();
        Ok(Out::Text(pretty(&json!({
            "name": file["name"],
            "lastModified": file["lastModified"],
            "pages": pages,
        }))))
    }

    fn figma_node(&self, args: &Value) -> Result<Out, String> {
        let (key, node) = figma_target(args)?;
        let node = node.ok_or("Name a frame: a link with node-id, or `node`.")?;
        let found = parse(self.fetch.figma(
            &format!("/v1/files/{key}/nodes"),
            &[("ids", node.clone()), ("depth", "8".into())],
        )?)?;
        let doc = &found["nodes"][&node]["document"];
        if doc.is_null() {
            return Err(format!("No frame {node} in that file."));
        }
        Ok(Out::Text(pretty(&slim_figma(doc))))
    }

    fn figma_image(&self, args: &Value) -> Result<Out, String> {
        let (key, node) = figma_target(args)?;
        let node = node.ok_or("Name a frame: a link with node-id, or `node`.")?;
        let scale = args["scale"].as_f64().unwrap_or(2.0).clamp(0.5, 4.0);
        let found = parse(self.fetch.figma(
            &format!("/v1/images/{key}"),
            &[
                ("ids", node.clone()),
                ("format", "png".into()),
                ("scale", scale.to_string()),
            ],
        )?)?;
        let url = found["images"][&node]
            .as_str()
            .ok_or_else(|| format!("Figma couldn't draw {node}."))?;
        let png = self.fetch.download(url)?;
        if png.len() > MAX_IMAGE {
            return Err("The image is over 5 MB: try a smaller scale.".into());
        }
        Ok(Out::Image {
            note: format!("Frame {node} at {scale}×"),
            png,
            mime: "image/png".into(),
        })
    }
}

/// Most of each kind of link fetched before a run.
const MAX_BEFORE: usize = 8;

/// What the ticket links, for reads fetched before the run.
fn ticket_links(ticket: &Value, repo: Option<&str>) -> TicketLinks {
    let f = &ticket["fields"];
    let mut text = String::new();
    for v in [&f["summary"], &f["description"]] {
        if let Some(t) = v.as_str() {
            text.push_str(t);
            text.push('\n');
        }
    }
    for c in list(&f["comment"]["comments"]) {
        if let Some(t) = c["body"].as_str() {
            text.push_str(t);
            text.push('\n');
        }
    }
    let mut issues: Vec<String> = Vec::new();
    for l in list(&f["issuelinks"]) {
        for side in ["outwardIssue", "inwardIssue"] {
            if let Some(k) = l[side]["key"].as_str() {
                issues.push(k.to_string());
            }
        }
    }
    if let Some(k) = f["parent"]["key"].as_str() {
        issues.push(k.to_string());
    }
    issues.extend(list(&f["subtasks"]).filter_map(|s| s["key"].as_str().map(String::from)));
    issues.dedup();
    let attachments = list(&f["attachment"])
        .filter(|a| is_text_mime(a["mimeType"].as_str().unwrap_or_default()))
        .filter_map(|a| a["filename"].as_str().map(String::from))
        .collect();

    static PR: OnceLock<Regex> = OnceLock::new();
    let pr = PR.get_or_init(|| {
        Regex::new(r"github\.com/([A-Za-z0-9-]+/[A-Za-z0-9._-]+)/pull/(\d+)").expect("valid regex")
    });
    let mut prs: Vec<u64> = pr
        .captures_iter(&text)
        .filter(|c| repo.is_some_and(|r| r.eq_ignore_ascii_case(&c[1])))
        .filter_map(|c| c[2].parse().ok())
        .collect();
    prs.sort_unstable();
    prs.dedup();

    static FIGMA: OnceLock<Regex> = OnceLock::new();
    let figma = FIGMA.get_or_init(|| {
        Regex::new(r#"https://(?:www\.)?figma\.com/[^\s"'<>|\]\)]+"#).expect("valid regex")
    });
    let mut frames: Vec<(String, String)> = Vec::new();
    for m in figma.find_iter(&text) {
        if let Ok((key, Some(node))) = figma_target(&json!({ "file": m.as_str() }))
            && !frames.contains(&(key.clone(), node.clone()))
        {
            frames.push((key, node));
        }
    }
    static PAGE: OnceLock<Regex> = OnceLock::new();
    let page = PAGE.get_or_init(|| {
        Regex::new(r#"https?://[^\s"'<>|\]\)]+(?:/pages/|pageId=)\d+"#).expect("valid regex")
    });
    let mut pages: Vec<(String, String)> = Vec::new();
    for m in page.find_iter(&text) {
        if let (Some(host), Some(id)) = (host_of(m.as_str()), confluence_page_id(m.as_str()))
            && !pages.contains(&(host.clone(), id.clone()))
        {
            pages.push((host, id));
        }
    }
    static SLACK: OnceLock<Regex> = OnceLock::new();
    let slack = SLACK.get_or_init(|| {
        Regex::new(r#"https://[A-Za-z0-9-]+\.slack\.com/archives/[^\s"'<>|\]\)]+"#)
            .expect("valid regex")
    });
    let mut threads: Vec<String> = Vec::new();
    for m in slack.find_iter(&text) {
        if let Some(key) = slack_thread_link(m.as_str())
            && !threads
                .iter()
                .any(|t| slack_thread_link(t) == Some(key.clone()))
        {
            threads.push(m.as_str().to_string());
        }
    }
    TicketLinks {
        issues,
        attachments,
        prs,
        frames,
        pages,
        threads,
        google: super::google::links_in(&text),
    }
}

/// The Google files a ticket links, by id: the connector may read them
/// during the run.
pub fn ticket_google_files(ticket: &Value) -> Vec<String> {
    ticket_links(ticket, None)
        .google
        .into_iter()
        .map(|f| f.id)
        .collect()
}

struct TicketLinks {
    issues: Vec<String>,
    attachments: Vec<String>,
    prs: Vec<u64>,
    frames: Vec<(String, String)>,
    /// Confluence pages, as (host, id).
    pages: Vec<(String, String)>,
    /// Slack threads, as their links.
    threads: Vec<String>,
    /// Google Sheets and Docs.
    google: Vec<super::google::FileRef>,
}

/// One file fetched before the run, beside the ticket.
#[derive(Debug, Clone, PartialEq)]
pub struct Fetched {
    pub path: PathBuf,
    pub what: String,
    /// The read that fetched it.
    pub read: Connector,
}

impl Connectors<'_> {
    /// One read for a file: text masked, or an image's bytes.
    fn read_bytes(&self, c: Connector, args: &Value) -> Result<(Vec<u8>, bool), String> {
        match self
            .read(c, args)
            .map_err(|e| self.redactor.mask_text(&e))?
        {
            Out::Text(t) => Ok((self.redactor.mask_text(&t).into_bytes(), false)),
            Out::Image { png, .. } => Ok((png, true)),
        }
    }

    /// Fetches the reads marked Before from what `ticket` links, into `dir`.
    /// A read that fails is noted and skipped; the run goes on.
    pub fn fetch_before(&self, ticket: &Value, dir: &Path) -> (Vec<Fetched>, Vec<String>) {
        let links = ticket_links(ticket, self.repo.as_deref());
        let key = ticket["key"].as_str().unwrap_or_default().to_string();
        let mut fetched = Vec::new();
        let mut notes = Vec::new();
        if fs::create_dir_all(dir).is_err() {
            notes.push("Couldn't make the folder for what's fetched before the run.".into());
            return (fetched, notes);
        }
        let mut save = |c: Connector, args: Value, file: String, what: String| match self
            .read_bytes(c, &args)
        {
            Ok((bytes, _)) => {
                let path = dir.join(file.replace('/', "_"));
                match crate::envfile::write_bytes_atomic(&path, &bytes, 0o600)
                    .map_err(|e| e.to_string())
                {
                    Ok(()) => fetched.push(Fetched {
                        path,
                        what,
                        read: c,
                    }),
                    Err(e) => notes.push(format!("{what}: {e}")),
                }
            }
            Err(e) => notes.push(format!("{what}: {e}")),
        };
        for c in self.reads.clone() {
            match c {
                Connector::JiraIssue => {
                    for k in links.issues.iter().take(MAX_BEFORE) {
                        save(
                            c,
                            json!({ "key": k }),
                            format!("issue-{k}.json"),
                            format!("Linked issue {k}"),
                        );
                    }
                }
                Connector::JiraAttachment => {
                    for name in links.attachments.iter().take(MAX_BEFORE) {
                        save(
                            c,
                            json!({ "key": key, "filename": name }),
                            format!("attachment-{name}"),
                            format!("Attachment {name}"),
                        );
                    }
                }
                Connector::GithubPr => {
                    for n in links.prs.iter().take(MAX_BEFORE) {
                        save(
                            c,
                            json!({ "number": n }),
                            format!("pr-{n}.json"),
                            format!("Pull request #{n}"),
                        );
                    }
                }
                Connector::FigmaNode | Connector::FigmaImage => {
                    let image = c == Connector::FigmaImage;
                    for (file_key, node) in links.frames.iter().take(MAX_BEFORE) {
                        let n = node.replace(':', "-");
                        save(
                            c,
                            json!({ "file": file_key, "node": node }),
                            format!(
                                "figma-{file_key}-{n}.{}",
                                if image { "png" } else { "json" }
                            ),
                            format!("Figma frame {node}{}", if image { " (image)" } else { "" }),
                        );
                    }
                }
                Connector::ConfluencePage => {
                    // Only pages on the client's own site: an id means
                    // nothing on another.
                    let host = self.fetch.confluence_host();
                    for (_, id) in links
                        .pages
                        .iter()
                        .filter(|(h, _)| host.as_deref() == Some(h.as_str()))
                        .take(MAX_BEFORE)
                    {
                        save(
                            c,
                            json!({ "page": id }),
                            format!("confluence-{id}.json"),
                            format!("Confluence page {id}"),
                        );
                    }
                }
                Connector::SlackThread => {
                    for link in links.threads.iter().take(MAX_BEFORE) {
                        if let Some((channel, ts)) = slack_thread_link(link) {
                            save(
                                c,
                                json!({ "link": link }),
                                format!("slack-{channel}-{ts}.json"),
                                format!("Slack thread in {channel}"),
                            );
                        }
                    }
                }
                _ => {}
            }
        }
        // Google's after the others: they write their own files, from text.
        for c in self
            .reads
            .iter()
            .copied()
            .filter(|c| matches!(c, Connector::GoogleSheet | Connector::GoogleDoc))
        {
            use super::google::Kind;
            let kind = if c == Connector::GoogleSheet {
                Kind::Sheet
            } else {
                Kind::Doc
            };
            // A bare id can't be told apart, so only links say which.
            for f in links
                .google
                .iter()
                .filter(|f| f.kind == Some(kind))
                .take(MAX_BEFORE)
            {
                let (file, what, text) = if kind == Kind::Sheet {
                    (
                        format!("google-sheet-{}.json", f.id),
                        format!("Google Sheet {}", f.id),
                        self.sheet_text(f, None),
                    )
                } else {
                    (
                        format!("google-doc-{}.md", f.id),
                        format!("Google Doc {}", f.id),
                        self.doc_text(f),
                    )
                };
                match text {
                    Ok(t) => {
                        let path = dir.join(file);
                        let masked = self.redactor.mask_text(&cap(&t, MAX_TEXT));
                        match crate::envfile::write_atomic(&path, &masked, 0o600) {
                            Ok(()) => fetched.push(Fetched {
                                path,
                                what,
                                read: c,
                            }),
                            Err(e) => notes.push(format!("{what}: {e}")),
                        }
                    }
                    Err(e) => notes.push(format!("{what}: {}", self.redactor.mask_text(&e))),
                }
            }
        }
        (fetched, notes)
    }
}

/// The part of the skill that lists what was fetched before the run.
impl Connectors<'_> {
    /// Sigrid's reads marked Before, into `dir`: the ratings, open findings
    /// (in `files` when a pull request names them, else all of them) and
    /// vulnerable dependencies. They come from the repo, not the ticket.
    pub fn fetch_before_sigrid(
        &self,
        files: Option<&[String]>,
        dir: &Path,
    ) -> (Vec<Fetched>, Vec<String>) {
        let mut fetched = Vec::new();
        let mut notes = Vec::new();
        let wanted: Vec<Connector> = self
            .reads
            .iter()
            .copied()
            .filter(|c| c.service() == super::Service::Sigrid && c.can_be_before())
            .collect();
        if wanted.is_empty() {
            return (fetched, notes);
        }
        if fs::create_dir_all(dir).is_err() {
            notes.push("Couldn't make the folder for Sigrid's reads.".into());
            return (fetched, notes);
        }
        let in_files = files.map(<[String]>::to_vec).unwrap_or_default();
        let scope = if files.is_some() {
            " in the pull request's files"
        } else {
            ""
        };
        for c in wanted {
            let (file, what, text) = match c {
                Connector::SigridRatings => (
                    "sigrid-ratings.json",
                    "Sigrid's ratings".to_string(),
                    self.sigrid_ratings().map(|o| match o {
                        Out::Text(t) => t,
                        Out::Image { note, .. } => note,
                    }),
                ),
                Connector::SigridSecurity | Connector::SigridReliability => {
                    let which = if c == Connector::SigridSecurity {
                        "security"
                    } else {
                        "reliability"
                    };
                    // A pull request that changes no files has no findings to read.
                    if files.is_some() && in_files.is_empty() {
                        continue;
                    }
                    (
                        if which == "security" {
                            "sigrid-security.json"
                        } else {
                            "sigrid-reliability.json"
                        },
                        format!("Sigrid's open {which} findings{scope}"),
                        self.sigrid_findings_text(which, &in_files),
                    )
                }
                Connector::SigridDependencies => (
                    "sigrid-dependencies.json",
                    "Sigrid's vulnerable dependencies".to_string(),
                    self.sigrid_dependencies().map(|o| match o {
                        Out::Text(t) => t,
                        Out::Image { note, .. } => note,
                    }),
                ),
                _ => continue,
            };
            match text {
                Ok(t) => {
                    let path = dir.join(file);
                    let masked = self.redactor.mask_text(&t);
                    match crate::envfile::write_atomic(&path, &masked, 0o600) {
                        Ok(()) => fetched.push(Fetched {
                            path,
                            what,
                            read: c,
                        }),
                        Err(e) => notes.push(format!("{what}: {e}")),
                    }
                }
                Err(e) => notes.push(format!("{what}: {}", self.redactor.mask_text(&e))),
            }
        }
        (fetched, notes)
    }
}

pub fn before_section(fetched: &[Fetched]) -> String {
    let mut s = String::from(
        "\n\n## Fetched before the run\n\nDevSpace fetched these before the run (from what the ticket links, and the repo's own Sigrid ratings and findings); read the ones that help:\n\n",
    );
    for f in fetched {
        s.push_str(&format!("- {}: `{}`\n", f.what, f.path.display()));
    }
    s
}

fn tool_definition(c: Connector) -> Value {
    let s = |d: &str| json!({ "type": "string", "description": d });
    let key = s("An issue key like DE-3215.");
    let figma = s("A Figma link (figma.com/design/… with node-id) or a file key.");
    let node = s("A frame or layer id like 12:34, if the link doesn't name one.");
    let (description, properties, required): (&str, Value, &[&str]) = match c {
        Connector::JiraIssue => (
            "Read a Jira issue on the client's Jira: summary, type, status, description, comments, attachments (names only), links and subtasks.",
            json!({ "key": key }),
            &["key"],
        ),
        Connector::JiraSearch => (
            "Search the client's Jira with JQL, e.g. `project = DE AND text ~ \"reminder\" ORDER BY updated DESC`. Returns keys, summaries and statuses.",
            json!({
                "jql": s("A JQL query."),
                "limit": { "type": "integer", "minimum": 1, "maximum": 50, "description": "At most this many issues (20 when left out)." },
            }),
            &["jql"],
        ),
        Connector::JiraAttachment => (
            "Read one attachment of a Jira issue: images are shown, text files returned as text.",
            json!({ "key": key, "filename": s("The attachment's file name, as jira_issue lists it.") }),
            &["key", "filename"],
        ),
        Connector::GithubPr => (
            "Read a pull request in the client's repository: description, changed files with their patches, reviews, review threads and comments.",
            json!({ "number": { "type": "integer", "description": "The pull request's number." } }),
            &["number"],
        ),
        Connector::GithubIssue => (
            "Read a GitHub issue in the client's repository with its comments.",
            json!({ "number": { "type": "integer", "description": "The issue's number." } }),
            &["number"],
        ),
        Connector::GithubFile => (
            "Read a file from the client's repository at any branch, tag or commit (the default branch when `ref` is left out).",
            json!({ "path": s("The file's path in the repository."), "ref": s("A branch, tag or commit.") }),
            &["path"],
        ),
        Connector::GithubSearch => (
            "Search the code of the client's repository on GitHub. Returns paths and matching fragments.",
            json!({ "query": s("Words or a phrase to find.") }),
            &["query"],
        ),
        Connector::FigmaFile => (
            "List a Figma file's pages and their top-level frames, with their ids.",
            json!({ "file": figma }),
            &["file"],
        ),
        Connector::FigmaNode => (
            "Read one Figma frame or layer: its layers, text, layout, colours and fonts.",
            json!({ "file": figma, "node": node }),
            &["file"],
        ),
        Connector::ConfluencePage => (
            "Read a page of the client's Confluence: its title, space, parents, version and text.",
            json!({ "page": s("A page's id, or its link.") }),
            &["page"],
        ),
        Connector::SlackThread => (
            "Read a Slack thread in the client's workspace, with who wrote each message, from a message's link (Copy link).",
            json!({ "link": s("A Slack message link, e.g. https://acme.slack.com/archives/C024BE91L/p1700000000123456.") }),
            &["link"],
        ),
        Connector::SlackChannel => (
            "Read a Slack channel's recent messages, oldest first, by its name (#releases), id or link.",
            json!({
                "channel": s("A channel's name, id or link."),
                "limit": { "type": "integer", "minimum": 1, "maximum": 200, "description": "At most this many messages (50 when left out)." },
            }),
            &["channel"],
        ),
        Connector::DbSchema => (
            "List the tables and columns of the client's staging database (Postgres), optionally one table.",
            json!({ "table": s("Only this table, e.g. orders or shop.orders.") }),
            &[],
        ),
        Connector::SigridRatings => (
            "Sigrid's ratings for this repo (benchmarked stars, 3.0 is market average, 4.0 the target for new code): maintainability, per technology, and architecture quality.",
            json!({}),
            &[],
        ),
        Connector::SigridChanges => (
            "Sigrid's quality of new and changed code in this repo between two dates.",
            json!({
                "startDate": s("A date like 2026-11-01."),
                "endDate": s("A date like 2026-11-07."),
                "type": { "type": "string", "enum": ["NEW_AND_CHANGED_CODE", "NEW_CODE", "CHANGED_CODE", "REMOVED_CODE"], "description": "NEW_AND_CHANGED_CODE when left out." },
            }),
            &["startDate", "endDate"],
        ),
        Connector::SigridSecurity => (
            "Sigrid's open security findings in this repo (fixed, accepted and false positives left out), with file, line, severity and type. Give paths to keep to some files or folders.",
            json!({
                "paths": { "type": "array", "items": { "type": "string" }, "description": "Files or folders, relative to the repo, e.g. src/api." },
            }),
            &[],
        ),
        Connector::SigridReliability => (
            "Sigrid's open reliability findings in this repo, with file, line, severity and type. Give paths to keep to some files or folders.",
            json!({
                "paths": { "type": "array", "items": { "type": "string" }, "description": "Files or folders, relative to the repo, e.g. src/api." },
            }),
            &[],
        ),
        Connector::SigridDependencies => (
            "This repo's dependencies with known vulnerabilities, from Sigrid's open source health: each with its vulnerabilities' ids, severity, description and recommendation.",
            json!({}),
            &[],
        ),
        Connector::SigridRefactoring => (
            "Sigrid's refactoring candidates in this repo: the worst code for one property.",
            json!({
                "property": { "type": "string", "enum": super::sigrid::PROPERTIES, "description": "Which property's candidates." },
                "technology": s("Only this technology, e.g. php or typescript."),
                "count": { "type": "integer", "minimum": 1, "maximum": 50, "description": "At most this many (10 when left out)." },
            }),
            &["property"],
        ),
        Connector::DbQuery => (
            "Run one read-only query against the client's staging database (Postgres): SELECT, WITH, EXPLAIN, SHOW, TABLE or VALUES, one statement, 15 seconds and 500 rows at most. Returns CSV.",
            json!({ "sql": s("One read-only SQL statement. Add a LIMIT for big tables.") }),
            &["sql"],
        ),
        Connector::ConfluenceSearch => (
            "Search the client's Confluence: words for a text search, or CQL (e.g. `space = ENG AND title ~ \"checkout\"`). Returns titles, ids and excerpts.",
            json!({
                "query": s("Words, or a CQL query."),
                "limit": { "type": "integer", "minimum": 1, "maximum": 30, "description": "At most this many pages (15 when left out)." },
            }),
            &["query"],
        ),
        Connector::GoogleSheet => (
            "Read a Google Sheet the ticket links or the client lists: its title, its tabs (rows × columns) and the values of a range. With no range, the tab the link names (#gid=…), else the first tab. At most 500 rows; read a narrower range for more.",
            json!({
                "file": s("A docs.google.com/spreadsheets/d/… link, or the file's id."),
                "range": s("A1 notation, e.g. Chill!A1:H50 or 'Status map'!A:B. Leave out for the whole tab."),
            }),
            &["file"],
        ),
        Connector::GoogleDoc => (
            "Read a Google Doc the ticket links or the client lists, as text: headings as #, list items as -, tables as rows of |.",
            json!({
                "file": s("A docs.google.com/document/d/… link, or the file's id."),
            }),
            &["file"],
        ),
        Connector::FigmaImage => (
            "See a Figma frame drawn as a PNG.",
            json!({
                "file": figma,
                "node": node,
                "scale": { "type": "number", "minimum": 0.5, "maximum": 4, "description": "1 to 4; 2 when left out." },
            }),
            &["file"],
        ),
    };
    json!({
        "name": c.tool(),
        "description": description,
        "inputSchema": { "type": "object", "properties": properties, "required": required },
        "annotations": { "readOnlyHint": true, "openWorldHint": true },
    })
}

/// The channel and message from a Slack link
/// (`https://acme.slack.com/archives/C024BE91L/p1700000000123456`), using
/// `thread_ts` when the link is to a reply.
fn slack_thread_link(link: &str) -> Option<(String, String)> {
    static RE: OnceLock<Regex> = OnceLock::new();
    static THREAD: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r"slack\.com/archives/([CGD][A-Z0-9]+)/p(\d{10})(\d{6})").expect("valid regex")
    });
    let thread =
        THREAD.get_or_init(|| Regex::new(r"thread_ts=(\d{10}\.\d{6})").expect("valid regex"));
    let c = re.captures(link)?;
    let ts = thread
        .captures(link)
        .map(|t| t[1].to_string())
        .unwrap_or_else(|| format!("{}.{}", &c[2], &c[3]));
    Some((c[1].to_string(), ts))
}

/// A channel id from an id or a channel link; `None` for a name.
fn slack_channel_id(given: &str) -> Option<String> {
    static ID: OnceLock<Regex> = OnceLock::new();
    let id = ID.get_or_init(|| Regex::new(r"^[CGD][A-Z0-9]{6,}$").expect("valid regex"));
    if id.is_match(given) {
        return Some(given.to_string());
    }
    let rest = given.split("/archives/").nth(1)?;
    let c = rest.split(['/', '?']).next()?;
    id.is_match(c).then(|| c.to_string())
}

/// Slack's markup as plain text: `<@U1>` as `@name`, `<#C1|name>` as
/// `#name`, `<url|label>` as `label (url)`.
fn slack_text(text: &str, name: &mut dyn FnMut(&str) -> String) -> String {
    static MARK: OnceLock<Regex> = OnceLock::new();
    let mark = MARK.get_or_init(|| Regex::new(r"<([^<>|]+)(?:\|([^<>]+))?>").expect("valid regex"));
    let mut out = String::new();
    let mut last = 0;
    for c in mark.captures_iter(text) {
        let all = c.get(0).map_or(0..0, |m| m.range());
        out.push_str(&text[last..all.start]);
        let target = &c[1];
        let label = c.get(2).map(|m| m.as_str());
        out.push_str(&match (target.chars().next(), label) {
            (Some('@'), _) => format!("@{}", name(&target[1..])),
            (Some('#'), Some(l)) => format!("#{l}"),
            (_, Some(l)) if l != target => format!("{l} ({target})"),
            _ => target.to_string(),
        });
        last = all.end;
    }
    out.push_str(&text[last..]);
    out.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// `1700000000.123456` as `2023-11-14T22:13:20Z`.
fn slack_time(ts: &str) -> Option<String> {
    let secs: i64 = ts.split('.').next()?.parse().ok()?;
    Some(iso_utc(secs))
}

/// Seconds since 1970 as `2023-11-14T22:13:20Z`.
pub fn iso_utc(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // Civil date from days since 1970 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3_600,
        rem % 3_600 / 60,
        rem % 60
    )
}

/// A Confluence page's id from an id or a link
/// (`…/wiki/spaces/ENG/pages/123/Title`, `…viewpage.action?pageId=123`).
fn confluence_page_id(page: &str) -> Option<String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"(?:/pages/|pageId=)(\d+)").expect("valid regex"));
    if page.chars().all(|c| c.is_ascii_digit()) && !page.is_empty() {
        return Some(page.to_string());
    }
    re.captures(page).map(|c| c[1].to_string())
}

/// Readable text from Confluence's XHTML: blocks on their own lines, list
/// items as `- `, tags dropped, common entities decoded.
fn html_text(html: &str) -> String {
    static BLOCK: OnceLock<Regex> = OnceLock::new();
    static ITEM: OnceLock<Regex> = OnceLock::new();
    static TAG: OnceLock<Regex> = OnceLock::new();
    static GAPS: OnceLock<Regex> = OnceLock::new();
    let block = BLOCK.get_or_init(|| {
        Regex::new(r"(?i)<br\s*/?>|</(p|h[1-6]|tr|div|ul|ol|table|blockquote|pre)>")
            .expect("valid regex")
    });
    let item = ITEM.get_or_init(|| Regex::new(r"(?i)<li[^>]*>").expect("valid regex"));
    let tag = TAG.get_or_init(|| Regex::new(r"<[^>]+>").expect("valid regex"));
    let gaps = GAPS.get_or_init(|| Regex::new(r"\n{3,}").expect("valid regex"));
    let t = block.replace_all(html, "\n");
    let t = item.replace_all(&t, "\n- ");
    let t = tag.replace_all(&t, "");
    let t = t
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&");
    gaps.replace_all(t.trim(), "\n\n").into_owned()
}

fn parse(body: Vec<u8>) -> Result<Value, String> {
    serde_json::from_slice(&body).map_err(|_| "The answer wasn't JSON.".to_string())
}

fn pretty(v: &Value) -> String {
    serde_json::to_string_pretty(v).unwrap_or_default()
}

fn list(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

/// Drops nulls, so results stay short.
fn prune(v: Value) -> Value {
    match v {
        Value::Object(map) => Value::Object(
            map.into_iter()
                .filter(|(_, v)| !v.is_null())
                .map(|(k, v)| (k, prune(v)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.into_iter().map(prune).collect()),
        v => v,
    }
}

/// `text` cut to `max` bytes at a character boundary, saying so.
fn cap(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!(
        "{}\n… (cut: {} more characters)",
        &text[..end],
        text.len() - end
    )
}

fn comment(c: &Value) -> Value {
    prune(json!({
        "author": c["user"]["login"],
        "body": c["body"],
        "created_at": c["created_at"],
    }))
}

fn trim_issue(v: &Value) -> Value {
    let f = &v["fields"];
    let names = |v: &Value| list(v).map(|c| c["name"].clone()).collect::<Vec<_>>();
    prune(json!({
        "key": v["key"],
        "summary": f["summary"],
        "type": f["issuetype"]["name"],
        "status": f["status"]["name"],
        "priority": f["priority"]["name"],
        "labels": f["labels"],
        "components": names(&f["components"]),
        "assignee": f["assignee"]["displayName"],
        "reporter": f["reporter"]["displayName"],
        "created": f["created"],
        "updated": f["updated"],
        "parent": f["parent"]["key"],
        "description": f["description"],
        "comments": list(&f["comment"]["comments"]).map(|c| json!({
            "author": c["author"]["displayName"],
            "created": c["created"],
            "body": c["body"],
        })).collect::<Vec<_>>(),
        "attachments": list(&f["attachment"]).map(|a| json!({
            "filename": a["filename"],
            "mimeType": a["mimeType"],
            "size": a["size"],
        })).collect::<Vec<_>>(),
        "links": list(&f["issuelinks"]).map(|l| {
            let other = if l["outwardIssue"].is_object() { &l["outwardIssue"] } else { &l["inwardIssue"] };
            json!({
                "type": l["type"]["name"],
                "direction": if l["outwardIssue"].is_object() { "outward" } else { "inward" },
                "key": other["key"],
                "summary": other["fields"]["summary"],
            })
        }).collect::<Vec<_>>(),
        "subtasks": list(&f["subtasks"]).map(|s| json!({
            "key": s["key"],
            "summary": s["fields"]["summary"],
            "status": s["fields"]["status"]["name"],
        })).collect::<Vec<_>>(),
    }))
}

/// Figma's node JSON without vector geometry, prototyping and plugin data.
fn slim_figma(v: &Value) -> Value {
    const DROP: &[&str] = &[
        "fillGeometry",
        "strokeGeometry",
        "vectorNetwork",
        "vectorPaths",
        "exportSettings",
        "interactions",
        "reactions",
        "transitionNodeID",
        "transitionDuration",
        "transitionEasing",
        "prototypeStartNodeID",
        "prototypeDevice",
        "flowStartingPoints",
        "relativeTransform",
        "absoluteRenderBounds",
        "pluginData",
        "sharedPluginData",
        "boundVariables",
        "componentPropertyReferences",
        "styleOverrideTable",
        "characterStyleOverrides",
        "lineTypes",
        "lineIndentations",
        "scrollBehavior",
        "blendMode",
        "constraints",
    ];
    match v {
        Value::Object(map) => Value::Object(
            map.iter()
                .filter(|(k, _)| !DROP.contains(&k.as_str()))
                .map(|(k, v)| (k.clone(), slim_figma(v)))
                .collect::<Map<_, _>>(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(slim_figma).collect()),
        v => v.clone(),
    }
}

fn text_arg<'v>(args: &'v Value, name: &str, max: usize) -> Result<&'v str, String> {
    let v = args[name]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("Give `{name}`."))?;
    if v.len() > max {
        return Err(format!("`{name}` is too long."));
    }
    Ok(v)
}

fn issue_key(args: &Value) -> Result<String, String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"^[A-Z][A-Z0-9]+-[0-9]+$").expect("valid regex"));
    let key = text_arg(args, "key", 40)?.to_uppercase();
    if re.is_match(&key) {
        Ok(key)
    } else {
        Err(format!("`{key}` isn't an issue key like DE-3215."))
    }
}

fn number_arg(args: &Value) -> Result<u64, String> {
    args["number"]
        .as_u64()
        .or_else(|| {
            args["number"]
                .as_str()
                .and_then(|s| s.trim_start_matches('#').parse().ok())
        })
        .filter(|n| (1..=1_000_000_000).contains(n))
        .ok_or_else(|| "Give `number`, e.g. 123.".to_string())
}

fn is_repo_slug(s: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[A-Za-z0-9-]+/[A-Za-z0-9._-]+$").expect("valid regex"))
        .is_match(s)
        && !s.contains("..")
}

fn is_git_ref(s: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[A-Za-z0-9._/-]{1,200}$").expect("valid regex"))
        .is_match(s)
        && !s.contains("..")
}

fn is_text_mime(mime: &str) -> bool {
    mime.starts_with("text/")
        || ["application/json", "application/xml", "application/x-yaml"].contains(&mime)
}

/// Percent-encodes one path segment.
fn encode(segment: &str) -> String {
    segment
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (b as char).to_string()
            }
            b => format!("%{b:02X}"),
        })
        .collect()
}

/// A search query without qualifiers that would leave the client's
/// repository (`repo:`, `org:`, `user:`).
fn search_terms(query: &str) -> String {
    query
        .split_whitespace()
        .filter(|w| {
            let w = w.to_ascii_lowercase();
            !["repo:", "org:", "user:"].iter().any(|q| w.starts_with(q))
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The file key and frame id from `file` (a link or a key) and `node`.
fn figma_target(args: &Value) -> Result<(String, Option<String>), String> {
    static KEY: OnceLock<Regex> = OnceLock::new();
    static NODE: OnceLock<Regex> = OnceLock::new();
    let key_re = KEY.get_or_init(|| Regex::new(r"^[A-Za-z0-9]{8,64}$").expect("valid regex"));
    let node_re = NODE
        .get_or_init(|| Regex::new(r"^I?[0-9]+:[0-9]+(;[0-9]+:[0-9]+)*$").expect("valid regex"));
    let file = text_arg(args, "file", 2_000)?;
    let (mut key, mut node) = (file.to_string(), None);
    if let Some(rest) = file.split("figma.com/").nth(1) {
        let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
        let parts: Vec<&str> = path.split('/').collect();
        let at = |name: &str| {
            parts
                .iter()
                .position(|p| *p == name)
                .and_then(|i| parts.get(i + 1))
                .map(|s| s.to_string())
        };
        key = at("branch")
            .or_else(|| at("design"))
            .or_else(|| at("file"))
            .or_else(|| at("proto"))
            .or_else(|| at("board"))
            .unwrap_or_default();
        node = query
            .split('&')
            .find_map(|kv| kv.strip_prefix("node-id="))
            .map(|v| v.replace("%3A", ":").replace("%3a", ":").replace('-', ":"));
    }
    if let Some(n) = args["node"].as_str().filter(|n| !n.is_empty()) {
        node = Some(n.trim().replace('-', ":"));
    }
    if !key_re.is_match(&key) {
        return Err("That isn't a Figma link or file key.".into());
    }
    if let Some(n) = &node
        && !node_re.is_match(n)
    {
        return Err(format!("`{n}` isn't a frame id like 12:34."));
    }
    Ok((key, node))
}

#[cfg(test)]
mod tests {
    use super::super::google;
    use super::*;
    use std::cell::RefCell;

    /// Canned answers by the start of the request, recording every request.
    #[derive(Default)]
    struct Fake {
        answers: Vec<(String, Result<Vec<u8>, String>)>,
        calls: RefCell<Vec<String>>,
    }

    impl Fake {
        fn with(mut self, prefix: &str, body: Value) -> Self {
            self.answers
                .push((prefix.into(), Ok(body.to_string().into_bytes())));
            self
        }
        fn answer(&self, call: String) -> Result<Vec<u8>, String> {
            let found = self
                .answers
                .iter()
                .find(|(p, _)| call.starts_with(p))
                .map(|(_, a)| a.clone())
                .unwrap_or_else(|| Err(format!("404 for {call}")));
            self.calls.borrow_mut().push(call);
            found
        }
    }

    fn q(query: &[(&str, String)]) -> String {
        query
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("&")
    }

    impl Fetch for Fake {
        fn jira(&self, path: &str, query: &[(&str, String)]) -> Result<Vec<u8>, String> {
            self.answer(format!("jira {path}?{}", q(query)))
        }
        fn jira_download(&self, url: &str) -> Result<Vec<u8>, String> {
            self.answer(format!("jira-download {url}"))
        }
        fn github(
            &self,
            endpoint: &str,
            params: &[(&str, String)],
            accept: Option<&str>,
        ) -> Result<Vec<u8>, String> {
            self.answer(format!(
                "gh {endpoint}?{} {}",
                q(params),
                accept.unwrap_or("")
            ))
        }
        fn figma(&self, path: &str, query: &[(&str, String)]) -> Result<Vec<u8>, String> {
            self.answer(format!("figma {path}?{}", q(query)))
        }
        fn download(&self, url: &str) -> Result<Vec<u8>, String> {
            self.answer(format!("download {url}"))
        }
        fn confluence(&self, path: &str, query: &[(&str, String)]) -> Result<Vec<u8>, String> {
            self.answer(format!("confluence {path}?{}", q(query)))
        }
        fn confluence_host(&self) -> Option<String> {
            Some("acme.atlassian.net".into())
        }
        fn slack(&self, method: &str, query: &[(&str, String)]) -> Result<Vec<u8>, String> {
            self.answer(format!("slack {method}?{}", q(query)))
        }
        fn db(&self, sql: &str) -> Result<String, String> {
            self.answer(format!("db {sql}"))
                .map(|b| serde_json::from_slice::<String>(&b).unwrap_or_default())
        }
        fn sigrid(
            &self,
            kind: &str,
            more: &[&str],
            query: &[(&str, String)],
        ) -> Result<Vec<u8>, String> {
            self.answer(format!("sigrid {kind}/{}?{}", more.join("/"), q(query)))
        }
        fn sigrid_subsystem(&self) -> Option<String> {
            Some("backend".into())
        }
        fn google(&self, url: &str, query: &[(&str, String)]) -> Result<Vec<u8>, String> {
            self.answer(format!("google {url}?{}", q(query)))
        }
        fn google_files(&self) -> Vec<String> {
            vec![LISTED_DOC.into()]
        }
    }

    /// A Doc the client lists in GOOGLE_FILES.
    const LISTED_DOC: &str = "1ListedDocListedDocListedDoc";
    /// A Sheet a ticket links.
    const LINKED_SHEET: &str = "1oGj31KQfUDWmwVzOzCvrwylui2rEq-OmVamCFUDS6GM";

    fn server<'a>(reads: &[Connector], fake: &'a Fake) -> Connectors<'a> {
        Connectors::new(
            reads.to_vec(),
            Some("acme/shop".into()),
            fake,
            vec!["s3cret-token-value".into()],
        )
    }

    fn call(s: &Connectors, tool: &str, args: Value) -> Value {
        s.handle(
            &json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                     "params": { "name": tool, "arguments": args } })
            .to_string(),
        )
        .unwrap()["result"]
            .clone()
    }

    fn text(result: &Value) -> String {
        result["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }

    #[test]
    fn speaks_mcp_and_lists_only_the_ticked_reads() {
        let fake = Fake::default();
        let s = server(&[Connector::JiraIssue, Connector::FigmaImage], &fake);
        let mut out = Vec::new();
        let input = [
            json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"claude-code","version":"2"}}}),
            json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
            json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}),
            json!({"jsonrpc":"2.0","id":2,"method":"resources/list"}),
        ]
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join("\n");
        s.serve(input.as_bytes(), &mut out);
        let replies: Vec<Value> = String::from_utf8(out)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        // The notification gets no reply.
        assert_eq!(replies.len(), 3);
        assert_eq!(replies[0]["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(replies[0]["result"]["serverInfo"]["name"], "devspace");
        let names: Vec<&str> = list(&replies[1]["result"]["tools"])
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["jira_issue", "figma_image"]);
        assert!(
            list(&replies[1]["result"]["tools"]).all(|t| t["annotations"]["readOnlyHint"] == true)
        );
        assert_eq!(replies[2]["error"]["code"], -32601);
    }

    #[test]
    fn refuses_reads_that_arent_ticked() {
        let fake = Fake::default();
        let s = server(&[Connector::JiraIssue], &fake);
        let r = call(&s, "github_pr", json!({ "number": 1 }));
        assert_eq!(r["isError"], true);
        assert!(fake.calls.borrow().is_empty());
    }

    #[test]
    fn reads_a_jira_issue_trimmed_and_masked() {
        let fake = Fake::default().with(
            "jira /rest/api/2/issue/DE-7?",
            json!({
                "key": "DE-7",
                "fields": {
                    "summary": "Wrong weekday",
                    "description": "Token in the logs: s3cret-token-value",
                    "status": { "name": "To Do" },
                    "issuetype": { "name": "Bug" },
                    "priority": null,
                    "comment": { "comments": [{ "author": { "displayName": "Ann" }, "created": "2026-11-01", "body": "Seen on iOS" }] },
                    "attachment": [{ "filename": "shot.png", "mimeType": "image/png", "size": 10, "content": "https://acme.atlassian.net/a/1" }],
                    "issuelinks": [{ "type": { "name": "Blocks" }, "outwardIssue": { "key": "DE-8", "fields": { "summary": "Other" } } }],
                }
            }),
        );
        let s = server(&[Connector::JiraIssue], &fake);
        let r = call(&s, "jira_issue", json!({ "key": "de-7" }));
        assert_eq!(r["isError"], false);
        let v: Value = serde_json::from_str(&text(&r)).unwrap();
        assert_eq!(v["summary"], "Wrong weekday");
        assert_eq!(v["status"], "To Do");
        assert!(v.get("priority").is_none());
        assert_eq!(v["comments"][0]["author"], "Ann");
        assert_eq!(v["attachments"][0]["filename"], "shot.png");
        assert_eq!(v["links"][0]["key"], "DE-8");
        assert!(!text(&r).contains("s3cret-token-value"));
        assert!(text(&r).contains("••••"));

        let bad = call(&s, "jira_issue", json!({ "key": "../secrets" }));
        assert_eq!(bad["isError"], true);
    }

    #[test]
    fn shows_an_image_attachment_and_refuses_other_files() {
        let fake = Fake::default()
            .with(
                "jira /rest/api/2/issue/DE-7?fields=attachment",
                json!({ "fields": { "attachment": [
                    { "filename": "shot.png", "mimeType": "image/png", "size": 3, "content": "https://acme.atlassian.net/a/1" },
                    { "filename": "build.zip", "mimeType": "application/zip", "size": 3, "content": "https://acme.atlassian.net/a/2" },
                ] } }),
            )
            .with("jira-download https://acme.atlassian.net/a/1", json!("png"));
        let s = server(&[Connector::JiraAttachment], &fake);
        let r = call(
            &s,
            "jira_attachment",
            json!({ "key": "DE-7", "filename": "shot.png" }),
        );
        assert_eq!(r["content"][1]["type"], "image");
        assert_eq!(r["content"][1]["mimeType"], "image/png");
        let zip = call(
            &s,
            "jira_attachment",
            json!({ "key": "DE-7", "filename": "build.zip" }),
        );
        assert_eq!(zip["isError"], true);
    }

    #[test]
    fn falls_back_to_the_old_jira_search() {
        let fake = Fake::default().with(
            "jira /rest/api/2/search?",
            json!({ "issues": [{ "key": "DE-1", "fields": { "summary": "A", "status": { "name": "Done" } } }] }),
        );
        let s = server(&[Connector::JiraSearch], &fake);
        let r = call(
            &s,
            "jira_search",
            json!({ "jql": "text ~ \"a\"", "limit": 500 }),
        );
        assert_eq!(r["isError"], false, "{}", text(&r));
        assert!(text(&r).contains("DE-1"));
        let calls = fake.calls.borrow();
        assert!(calls[0].starts_with("jira /rest/api/2/search/jql?"));
        assert!(calls[0].contains("maxResults=50"));
    }

    #[test]
    fn github_reads_stay_in_the_clients_repository() {
        let fake = Fake::default()
            .with("gh search/code", json!({ "total_count": 1, "items": [{ "path": "src/a.ts", "text_matches": [{ "fragment": "weekday" }] }] }))
            .with("gh repos/acme/shop/contents/src/a%20b.ts", json!("x"));
        let s = server(&[Connector::GithubSearch, Connector::GithubFile], &fake);

        let r = call(
            &s,
            "github_search",
            json!({ "query": "weekday repo:other/secret ORG:other" }),
        );
        assert!(text(&r).contains("src/a.ts"));
        assert!(fake.calls.borrow()[0].contains("q=weekday repo:acme/shop&"));

        let r = call(
            &s,
            "github_file",
            json!({ "path": "src/a b.ts", "ref": "main" }),
        );
        assert_eq!(r["isError"], false, "{}", text(&r));
        for (path, r#ref) in [
            ("../x", ""),
            ("src//a", ""),
            ("a", "main..dev"),
            ("a", "$(x)"),
        ] {
            let r = call(&s, "github_file", json!({ "path": path, "ref": r#ref }));
            assert_eq!(r["isError"], true, "{path} {ref}");
        }

        let no_repo = Connectors::new(vec![Connector::GithubPr], None, &fake, vec![]);
        let r = call(&no_repo, "github_pr", json!({ "number": 4 }));
        assert!(text(&r).contains("REPO_DIR"));
    }

    #[test]
    fn reads_a_pull_request_with_its_threads() {
        let fake = Fake::default()
            .with("gh repos/acme/shop/pulls/4/files", json!([{ "filename": "a.ts", "status": "modified", "additions": 1, "deletions": 0, "patch": "x".repeat(10_000) }]))
            .with("gh repos/acme/shop/pulls/4/reviews", json!([{ "user": { "login": "bo" }, "state": "CHANGES_REQUESTED", "body": "" }]))
            .with("gh repos/acme/shop/pulls/4/comments", json!([{ "id": 9, "user": { "login": "bo" }, "path": "a.ts", "line": 3, "body": "Why?" }]))
            .with("gh repos/acme/shop/issues/4/comments", json!([]))
            .with("gh repos/acme/shop/pulls/4", json!({ "number": 4, "title": "Fix", "user": { "login": "al" }, "head": { "ref": "fix" }, "base": { "ref": "main" } }));
        let s = server(&[Connector::GithubPr], &fake);
        let r = call(&s, "github_pr", json!({ "number": "#4" }));
        let v: Value = serde_json::from_str(&text(&r)).unwrap();
        assert_eq!(v["title"], "Fix");
        assert_eq!(v["review_comments"][0]["body"], "Why?");
        assert!(v["reviews"][0].get("body").is_none());
        assert!(v["files"][0]["patch"].as_str().unwrap().len() < 4_100);
    }

    #[test]
    fn finds_figma_files_and_frames_from_links() {
        let t = |file: &str, node: Option<&str>| {
            let mut a = json!({ "file": file });
            if let Some(n) = node {
                a["node"] = json!(n);
            }
            figma_target(&a)
        };
        assert_eq!(
            t(
                "https://www.figma.com/design/AbCdEf123456/Shop?node-id=12-34&t=x",
                None
            )
            .unwrap(),
            ("AbCdEf123456".into(), Some("12:34".into()))
        );
        assert_eq!(
            t(
                "https://www.figma.com/design/AbCdEf123456/branch/BrAnCh654321/Shop",
                Some("5:6")
            )
            .unwrap(),
            ("BrAnCh654321".into(), Some("5:6".into()))
        );
        assert_eq!(
            t("AbCdEf123456", None).unwrap(),
            ("AbCdEf123456".into(), None)
        );
        assert!(t("https://example.com/x", None).is_err());
        assert!(t("AbCdEf123456", Some("1:2&x=3")).is_err());
    }

    #[test]
    fn draws_a_figma_frame_without_sending_the_token_to_the_image_host() {
        let fake = Fake::default()
            .with(
                "figma /v1/images/AbCdEf123456?ids=1:2",
                json!({ "images": { "1:2": "https://figma-alpha-api.s3.amazonaws.com/images/x" } }),
            )
            .with(
                "download https://figma-alpha-api.s3.amazonaws.com/images/x",
                json!("png"),
            );
        let s = server(&[Connector::FigmaImage], &fake);
        let r = call(
            &s,
            "figma_image",
            json!({ "file": "AbCdEf123456", "node": "1:2", "scale": 9 }),
        );
        assert_eq!(r["content"][1]["type"], "image", "{}", text(&r));
        assert!(fake.calls.borrow()[0].contains("scale=4"));
        let r = call(&s, "figma_image", json!({ "file": "AbCdEf123456" }));
        assert_eq!(r["isError"], true);
    }

    #[test]
    fn reads_sigrid_findings_ratings_and_dependencies() {
        let fake = Fake::default()
            .with(
                "sigrid security-findings/?",
                json!([
                    { "id": "a", "filePath": "backend/src/Api.php", "status": "RAW", "severity": "HIGH",
                      "note": "uses s3cret-token-value" },
                    { "id": "b", "filePath": "backend/src/Old.php", "status": "FIXED" },
                    { "id": "c", "filePath": "frontend/x.ts", "status": "RAW" }
                ]),
            )
            .with(
                "sigrid maintainability/?technologyStats=true",
                json!({ "maintainability": 3.4 }),
            )
            .with(
                "sigrid osh-findings/?vulnerable=true",
                json!({ "components": [], "vulnerabilities": [] }),
            )
            .with("sigrid refactoring-candidates/unitSize?count=5", json!([{ "name": "f" }]));
        let s = server(
            &[
                Connector::SigridSecurity,
                Connector::SigridRatings,
                Connector::SigridDependencies,
                Connector::SigridRefactoring,
                Connector::SigridChanges,
            ],
            &fake,
        );
        let r = call(&s, "sigrid_security", json!({ "paths": ["src"] }));
        let t = text(&r);
        assert!(t.contains("1 open security finding"), "{t}");
        assert!(t.contains("\"src/Api.php\""), "{t}");
        assert!(!t.contains("Old.php") && !t.contains("frontend"), "{t}");
        assert!(!t.contains("s3cret-token-value"), "secrets are masked");

        // Architecture quality isn't there: the ratings still come back.
        let t = text(&call(&s, "sigrid_ratings", json!({})));
        assert!(t.contains("3.4"), "{t}");
        assert!(text(&call(&s, "sigrid_dependencies", json!({}))).contains("0 dependencies"));

        let r = call(
            &s,
            "sigrid_refactoring",
            json!({ "property": "unitSize", "count": 5 }),
        );
        assert_eq!(r["isError"], false, "{}", text(&r));
        let r = call(&s, "sigrid_refactoring", json!({ "property": "../users" }));
        assert_eq!(r["isError"], true);
        let r = call(
            &s,
            "sigrid_changes",
            json!({ "startDate": "2026-11-01", "endDate": "nope" }),
        );
        assert_eq!(r["isError"], true);

        // Only reads it makes, only on the repo's own system.
        for c in fake.calls.borrow().iter() {
            assert!(c.starts_with("sigrid "), "{c}");
        }
    }

    /// The live read: curl with -G (a GET, the query in the URL), the token
    /// on stdin and never in argv, and only the repo's own system.
    #[test]
    fn the_live_sigrid_read_only_gets_with_the_token_on_stdin() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let fake_curl = tmp.path().join("curl");
        let args_file = tmp.path().join("args");
        let stdin_file = tmp.path().join("stdin");
        fs::write(
            &fake_curl,
            format!(
                "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\ncat > '{}'\necho '{{\"maintainability\":3.1}}'\n",
                args_file.display(),
                stdin_file.display()
            ),
        )
        .unwrap();
        fs::set_permissions(&fake_curl, fs::Permissions::from_mode(0o755)).unwrap();
        let mut setup = Setup::from_env();
        setup.curl = fake_curl.clone();
        let client = Client::from_vars(
            [
                ("SIGRID_TOKEN", "sigrid-secret-token-1234"),
                ("SIGRID_CUSTOMER", "ChillInsurance"),
                ("SIGRID_SYSTEM", "cms"),
                ("SIGRID_SUBSYSTEM", "backend"),
            ]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
            tmp.path().into(),
            "test".into(),
        );
        let live = Live {
            setup: &setup,
            client: &client,
        };
        let body = live
            .sigrid(
                "maintainability",
                &[],
                &[("technologyStats", "true".into())],
            )
            .unwrap();
        assert!(String::from_utf8_lossy(&body).contains("3.1"));
        let args = fs::read_to_string(&args_file).unwrap();
        let args: Vec<&str> = args.lines().collect();
        assert!(args.contains(&"-G"), "{args:?}");
        assert!(
            args.contains(&"https://sigrid-says.com/rest/analysis-results/api/v1/maintainability/chillinsurance/cms"),
            "{args:?}"
        );
        for a in &args {
            assert!(
                !a.contains("sigrid-secret-token"),
                "the token is never in argv"
            );
            assert!(
                !["-X", "--request", "-d", "--data", "--data-raw", "-F"].contains(a),
                "{a}"
            );
        }
        let stdin = fs::read_to_string(&stdin_file).unwrap();
        assert!(stdin.contains("Authorization: Bearer sigrid-secret-token-1234"));
        assert_eq!(live.sigrid_subsystem().as_deref(), Some("backend"));

        // A system name that would step outside is refused before curl runs.
        let bad = Client::from_vars(
            [
                ("SIGRID_TOKEN", "t"),
                ("SIGRID_CUSTOMER", "c"),
                ("SIGRID_SYSTEM", "../admin"),
            ]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
            tmp.path().into(),
            "test".into(),
        );
        let live = Live {
            setup: &setup,
            client: &bad,
        };
        assert!(live.sigrid("maintainability", &[], &[]).is_err());
    }

    #[test]
    fn reads_only_the_google_files_the_ticket_links_or_the_client_lists() {
        let meta = json!({
            "properties": { "title": "Design List" },
            "sheets": [
                { "properties": { "sheetId": 0, "title": "Chill", "gridProperties": { "rowCount": 182, "columnCount": 8 } } },
                { "properties": { "sheetId": 42, "title": "Status map", "gridProperties": { "rowCount": 12, "columnCount": 2 } } },
            ],
        });
        let sheets = google::SHEETS_API;
        let fake = Fake::default()
            .with(&format!("google {sheets}/{LINKED_SHEET}?fields="), meta)
            .with(
                &format!("google {sheets}/{LINKED_SHEET}/values/%27Status%20map%27?"),
                json!({ "range": "'Status map'!A1:B12", "values": [["Jira status", "Dev Status"], ["QA", "Wireframe Build in QA s3cret-token-value"]] }),
            )
            .with(
                &format!("google {sheets}/{LINKED_SHEET}/values/Chill%21A1%3AB2?"),
                json!({ "range": "Chill!A1:B2", "values": [["Page Template", "Existing Page"]] }),
            )
            .with(
                &format!("google {}/{LISTED_DOC}?", google::DOCS_API),
                json!({ "title": "Brief", "body": { "content": [
                    { "paragraph": { "elements": [{ "textRun": { "content": "Hello\n" } }] } },
                ] } }),
            );
        let s = server(&[Connector::GoogleSheet, Connector::GoogleDoc], &fake)
            .with_google_files(vec![LINKED_SHEET.into()]);

        // The tab the link names.
        let link = format!("https://docs.google.com/spreadsheets/d/{LINKED_SHEET}/edit#gid=42");
        let r = call(&s, "google_sheet", json!({ "file": link }));
        assert_eq!(r["isError"], false, "{r}");
        let t = text(&r);
        assert!(t.contains("Wireframe Build in QA"), "{t}");
        assert!(!t.contains("s3cret-token-value"), "secrets are masked");
        // A range.
        let r = call(
            &s,
            "google_sheet",
            json!({ "file": LINKED_SHEET, "range": "Chill!A1:B2" }),
        );
        assert!(text(&r).contains("Existing Page"), "{r}");
        // The client's own list.
        let r = call(&s, "google_doc", json!({ "file": LISTED_DOC }));
        assert_eq!(text(&r), "# Brief\n\nHello\n");
        // Anything else is refused before Google is asked.
        let before = fake.calls.borrow().len();
        let r = call(
            &s,
            "google_sheet",
            json!({ "file": "https://docs.google.com/spreadsheets/d/1SomeoneElsesSheetSomeoneElses/edit" }),
        );
        assert_eq!(r["isError"], true);
        assert!(text(&r).contains("GOOGLE_FILES"), "{r}");
        let r = call(
            &s,
            "google_doc",
            json!({ "file": format!("https://docs.google.com/spreadsheets/d/{LINKED_SHEET}/edit") }),
        );
        assert!(text(&r).contains("google_sheet"), "{r}");
        assert_eq!(fake.calls.borrow().len(), before);
        assert!(
            fake.calls
                .borrow()
                .iter()
                .all(|c| c.starts_with("google https://"))
        );
    }

    #[test]
    fn fetches_the_google_files_a_ticket_links_before_the_run() {
        let ticket = json!({
            "key": "CDC-56",
            "fields": {
                "summary": "Page - Homepage",
                "description": format!("Status in https://docs.google.com/spreadsheets/d/{LINKED_SHEET}/edit?gid=0#gid=0 and the brief https://docs.google.com/document/d/{LISTED_DOC}/edit"),
            }
        });
        assert_eq!(
            ticket_google_files(&ticket),
            [LINKED_SHEET.to_string(), LISTED_DOC.to_string()]
        );
        let fake = Fake::default()
            .with(
                &format!("google {}/{LINKED_SHEET}?", google::SHEETS_API),
                json!({ "properties": { "title": "Design List" }, "sheets": [{ "properties": { "sheetId": 0, "title": "Chill" } }] }),
            )
            .with(
                &format!("google {}/{LINKED_SHEET}/values/%27Chill%27?", google::SHEETS_API),
                json!({ "values": [["Homepage", "QA"]] }),
            );
        // Only Sheets ticked: the Doc is left alone.
        let s = server(&[Connector::GoogleSheet], &fake);
        let tmp = tempfile::tempdir().unwrap();
        let (fetched, notes) = s.fetch_before(&ticket, tmp.path());
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(fetched.len(), 1);
        assert_eq!(fetched[0].read, Connector::GoogleSheet);
        let saved = fs::read_to_string(&fetched[0].path).unwrap();
        assert!(saved.contains("Homepage"), "{saved}");
    }

    #[test]
    fn the_live_google_read_swaps_the_token_on_stdin_then_only_gets() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let fake_curl = tmp.path().join("curl");
        let log = tmp.path().join("log");
        fs::write(
            &fake_curl,
            format!(
                "#!/bin/sh\n{{ printf '%s\\n' \"$@\"; echo '-- stdin'; cat; echo '-- end'; }} >> '{log}'\ncase \"$*\" in *oauth2.googleapis.com*) echo '{{\"access_token\":\"ya29.access-abc\",\"expires_in\":3599,\"scope\":\"https://www.googleapis.com/auth/spreadsheets.readonly\"}}' ;; *) echo '{{\"properties\":{{\"title\":\"Design List\"}}}}' ;; esac\n",
                log = log.display()
            ),
        )
        .unwrap();
        fs::set_permissions(&fake_curl, fs::Permissions::from_mode(0o755)).unwrap();
        let mut setup = Setup::from_env();
        setup.curl = fake_curl.clone();
        let client = Client::from_vars(
            [
                ("GOOGLE_CLIENT_ID", "123.apps.googleusercontent.com"),
                ("GOOGLE_CLIENT_SECRET", "GOCSPX-client-secret-9876"),
                ("GOOGLE_REFRESH_TOKEN", "1//refresh-only-in-this-test-5555"),
                (
                    "GOOGLE_FILES",
                    &format!("https://docs.google.com/spreadsheets/d/{LINKED_SHEET}/edit, junk"),
                ),
            ]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
            tmp.path().into(),
            "test".into(),
        );
        let live = Live {
            setup: &setup,
            client: &client,
        };
        assert_eq!(live.google_files(), [LINKED_SHEET]);
        let url = format!("{}/{LINKED_SHEET}", google::SHEETS_API);
        live.google(&url, &[("fields", "properties.title".into())])
            .unwrap();
        // The access token is kept: a second read doesn't swap again.
        live.google(&url, &[]).unwrap();
        let log = fs::read_to_string(&log).unwrap();
        assert_eq!(log.matches("oauth2.googleapis.com").count(), 1, "{log}");
        for secret in [
            "GOCSPX-client-secret-9876",
            "1//refresh-only-in-this-test-5555",
            "ya29.access-abc",
        ] {
            for call in log.split("-- end") {
                let (argv, stdin) = call.split_once("-- stdin").unwrap_or((call, ""));
                assert!(!argv.contains(secret), "{secret} is never in argv");
                let _ = stdin;
            }
            assert!(log.contains(secret), "{secret} goes on stdin");
        }
        let gets: Vec<&str> = log
            .split("-- end")
            .filter(|c| c.contains("sheets.googleapis.com"))
            .collect();
        assert_eq!(gets.len(), 2);
        for g in gets {
            assert!(g.contains("\n-G\n"), "{g}");
            assert!(!g.contains("data-urlencode = "), "no body on a read: {g}");
        }
        // Any other host is refused before curl runs.
        assert!(
            live.google("https://www.googleapis.com/drive/v3/files", &[])
                .is_err()
        );
        assert!(
            google::write_scopes("https://www.googleapis.com/auth/spreadsheets.readonly")
                .is_empty()
        );
    }

    #[test]
    fn fetches_sigrid_before_the_run_for_a_pull_requests_files() {
        let tmp = tempfile::tempdir().unwrap();
        let fake = Fake::default()
            .with(
                "sigrid security-findings/?",
                json!([
                    { "id": "a", "filePath": "backend/src/Api.php", "status": "RAW" },
                    { "id": "c", "filePath": "backend/src/Other.php", "status": "RAW" }
                ]),
            )
            .with("sigrid maintainability/", json!({ "maintainability": 3.0 }));
        let s = server(
            &[Connector::SigridSecurity, Connector::SigridRatings],
            &fake,
        );
        let files = vec!["src/Api.php".to_string()];
        let (got, notes) = s.fetch_before_sigrid(Some(&files), tmp.path());
        assert!(notes.is_empty(), "{notes:?}");
        let whats: Vec<&str> = got.iter().map(|f| f.what.as_str()).collect();
        assert_eq!(
            whats,
            [
                "Sigrid's open security findings in the pull request's files",
                "Sigrid's ratings"
            ]
        );
        let security = fs::read_to_string(tmp.path().join("sigrid-security.json")).unwrap();
        assert!(security.contains("Api.php") && !security.contains("Other.php"));

        // A PR that changes no files: no findings to fetch.
        let (got, _) = s.fetch_before_sigrid(Some(&[]), tmp.path());
        assert_eq!(got.len(), 1);
    }

    #[test]
    fn slims_figma_nodes() {
        let v = slim_figma(&json!({
            "id": "1:2", "name": "Card", "fillGeometry": [1, 2],
            "children": [{ "id": "1:3", "characters": "Buy", "vectorNetwork": {} }],
        }));
        assert_eq!(
            v,
            json!({ "id": "1:2", "name": "Card", "children": [{ "id": "1:3", "characters": "Buy" }] })
        );
    }

    #[test]
    fn sends_the_jira_login_only_to_the_clients_jira() {
        assert!(on_jira(
            "https://acme.atlassian.net/rest/api/2/attachment/content/1",
            "https://acme.atlassian.net/"
        ));
        assert!(!on_jira(
            "https://acme.atlassian.net.evil.com/x",
            "https://acme.atlassian.net"
        ));
        assert!(!on_jira("https://evil.com/x", "https://acme.atlassian.net"));
    }

    #[test]
    fn parses_its_arguments() {
        let a = |s: &[&str]| Args::parse(&s.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        let ok = a(&[
            "--manifest",
            "m.json",
            "--client",
            "acme",
            "--reads",
            "jiraIssue,githubPr",
            "--repo",
            "acme/shop",
        ])
        .unwrap();
        assert_eq!(ok.reads, [Connector::JiraIssue, Connector::GithubPr]);
        assert!(ok.google_files.is_empty());
        let g = a(&[
            "--manifest",
            "m",
            "--client",
            "c",
            "--reads",
            "googleSheet",
            "--google-files",
            "1oGj31KQfUDWmwVzOzCvrwylui2rEq-OmVamCFUDS6GM",
        ])
        .unwrap();
        assert_eq!(
            g.google_files,
            ["1oGj31KQfUDWmwVzOzCvrwylui2rEq-OmVamCFUDS6GM"]
        );
        assert!(
            a(&[
                "--manifest",
                "m",
                "--client",
                "c",
                "--reads",
                "",
                "--google-files",
                "../x"
            ])
            .is_err()
        );
        assert!(a(&["--manifest", "m", "--client", "c", "--reads", "jiraWrite"]).is_err());
        assert!(
            a(&[
                "--manifest",
                "m",
                "--client",
                "c",
                "--reads",
                "",
                "--repo",
                "a/../b"
            ])
            .is_err()
        );
    }

    #[test]
    fn caps_long_text() {
        let long = "é".repeat(50_000);
        let c = cap(&long, MAX_TEXT);
        assert!(c.len() < MAX_TEXT + 100);
        assert!(c.contains("cut:"));
    }

    #[test]
    fn finds_what_a_ticket_links() {
        let ticket = json!({
            "key": "DE-7",
            "fields": {
                "summary": "Wrong weekday",
                "description": "See https://github.com/acme/shop/pull/41 and https://github.com/other/repo/pull/9. Design: https://www.figma.com/design/AbCdEf123456/Shop?node-id=12-34&t=x",
                "comment": { "comments": [{ "body": "Also https://github.com/ACME/shop/pull/41 again" }] },
                "issuelinks": [{ "outwardIssue": { "key": "DE-8" } }, { "inwardIssue": { "key": "DE-9" } }],
                "parent": { "key": "DE-1" },
                "subtasks": [{ "key": "DE-10" }],
                "attachment": [
                    { "filename": "shot.png", "mimeType": "image/png" },
                    { "filename": "crash.log", "mimeType": "text/plain" }
                ]
            }
        });
        let links = ticket_links(&ticket, Some("acme/shop"));
        assert_eq!(links.issues, ["DE-8", "DE-9", "DE-1", "DE-10"]);
        assert_eq!(links.attachments, ["crash.log"]);
        assert_eq!(links.prs, [41], "only the client's repository, once");
        assert_eq!(
            links.frames,
            [("AbCdEf123456".to_string(), "12:34".to_string())]
        );
        assert!(ticket_links(&ticket, None).prs.is_empty());
    }

    #[test]
    fn fetches_what_the_ticket_links_before_the_run() {
        let ticket = json!({
            "key": "DE-7",
            "fields": {
                "description": "https://github.com/acme/shop/pull/41",
                "issuelinks": [{ "outwardIssue": { "key": "DE-8" } }, { "outwardIssue": { "key": "DE-404" } }],
                "attachment": [{ "filename": "crash.log", "mimeType": "text/plain", "size": 4, "content": "https://acme.atlassian.net/a/9" }]
            }
        });
        let fake = Fake::default()
            .with("jira /rest/api/2/issue/DE-8?", json!({ "key": "DE-8", "fields": { "summary": "Other", "description": "s3cret-token-value" } }))
            .with("jira /rest/api/2/issue/DE-7?fields=attachment", ticket.clone())
            .with("jira-download https://acme.atlassian.net/a/9", json!("boom"))
            .with("gh repos/acme/shop/pulls/41/files", json!([]))
            .with("gh repos/acme/shop/pulls/41/reviews", json!([]))
            .with("gh repos/acme/shop/pulls/41/comments", json!([]))
            .with("gh repos/acme/shop/issues/41/comments", json!([]))
            .with("gh repos/acme/shop/pulls/41", json!({ "number": 41, "title": "Fix" }));
        let s = server(
            &[
                Connector::JiraIssue,
                Connector::JiraAttachment,
                Connector::GithubPr,
            ],
            &fake,
        );
        let tmp = tempfile::tempdir().unwrap();
        let (fetched, notes) = s.fetch_before(&ticket, tmp.path());
        let files: Vec<String> = fetched
            .iter()
            .map(|f| f.path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            files,
            ["issue-DE-8.json", "attachment-crash.log", "pr-41.json"]
        );
        assert_eq!(notes.len(), 1, "DE-404 couldn't be read: {notes:?}");
        let issue = fs::read_to_string(tmp.path().join("issue-DE-8.json")).unwrap();
        assert!(!issue.contains("s3cret-token-value"), "secrets are masked");
        assert!(before_section(&fetched).contains("Pull request #41"));
    }

    #[test]
    fn reads_confluence_pages_and_searches() {
        let fake = Fake::default()
            .with(
                "confluence /rest/api/content/123?",
                json!({
                    "id": "123", "title": "Checkout", "space": { "name": "Engineering" },
                    "ancestors": [{ "title": "Shop" }],
                    "version": { "number": 7, "when": "2026-10-01", "by": { "displayName": "Ann" } },
                    "body": { "storage": { "value": "<h1>Checkout</h1><p>Tax is added &amp; rounded.</p><ul><li>One</li><li>Two</li></ul>" } }
                }),
            )
            .with(
                "confluence /rest/api/search?",
                json!({ "results": [{ "title": "@@@hl@@@Checkout@@@endhl@@@", "content": { "id": "123" }, "excerpt": "Tax &amp; totals" }] }),
            );
        let s = server(
            &[Connector::ConfluencePage, Connector::ConfluenceSearch],
            &fake,
        );
        let r = call(
            &s,
            "confluence_page",
            json!({ "page": "https://acme.atlassian.net/wiki/spaces/ENG/pages/123/Checkout" }),
        );
        let v: Value = serde_json::from_str(&text(&r)).unwrap();
        assert_eq!(v["title"], "Checkout");
        assert_eq!(v["parents"][0], "Shop");
        assert_eq!(
            v["text"],
            "Checkout\nTax is added & rounded.\n\n- One\n- Two"
        );

        let r = call(&s, "confluence_search", json!({ "query": "checkout tax" }));
        assert!(text(&r).contains("\"title\": \"Checkout\""));
        let calls = fake.calls.borrow();
        assert!(calls[1].contains("cql=text ~ \"checkout tax\" AND type = page"));

        assert!(confluence_page_id("not a page").is_none());
        assert_eq!(
            confluence_page_id("…/viewpage.action?pageId=987").as_deref(),
            Some("987")
        );
    }

    #[test]
    fn fetches_only_the_clients_confluence_pages_before_the_run() {
        let ticket = json!({
            "key": "DE-7",
            "fields": { "description": "Spec: https://acme.atlassian.net/wiki/spaces/ENG/pages/123/Checkout and https://other.atlassian.net/wiki/spaces/X/pages/456" }
        });
        let fake = Fake::default().with(
            "confluence /rest/api/content/123?",
            json!({ "id": "123", "title": "Checkout", "body": { "storage": { "value": "<p>Spec</p>" } } }),
        );
        let s = server(&[Connector::ConfluencePage], &fake);
        let tmp = tempfile::tempdir().unwrap();
        let (fetched, notes) = s.fetch_before(&ticket, tmp.path());
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(fetched.len(), 1, "the other site's page isn't fetched");
        assert!(tmp.path().join("confluence-123.json").is_file());
    }

    #[test]
    fn reads_slack_threads_and_channels_with_names() {
        let fake = Fake::default()
            .with(
                "slack conversations.replies?channel=C024BE91L&ts=1700000000.123456",
                json!({ "ok": true, "messages": [
                    { "user": "U1", "ts": "1700000000.123456", "text": "Totals are off <@U2> see <https://acme.test/x|the report>", "reply_count": 1 },
                    { "user": "U2", "ts": "1700000060.000100", "text": "On it &amp; checking" }
                ] }),
            )
            .with("slack users.info?user=U1", json!({ "ok": true, "user": { "profile": { "display_name": "ann" } } }))
            .with("slack users.info?user=U2", json!({ "ok": true, "user": { "profile": { "display_name": "", "real_name": "Bo Li" } } }))
            .with(
                "slack conversations.list",
                json!({ "ok": true, "channels": [{ "id": "C0RELEASE1", "name": "releases" }] }),
            )
            .with(
                "slack conversations.history?channel=C0RELEASE1",
                json!({ "ok": true, "messages": [{ "user": "U1", "ts": "1700000200.0", "text": "second" }, { "user": "U1", "ts": "1700000100.0", "text": "first" }] }),
            );
        let s = server(&[Connector::SlackThread, Connector::SlackChannel], &fake);
        let r = call(
            &s,
            "slack_thread",
            json!({ "link": "https://acme.slack.com/archives/C024BE91L/p1700000000123456" }),
        );
        let v: Value = serde_json::from_str(&text(&r)).unwrap();
        assert_eq!(v["messages"][0]["who"], "ann");
        assert_eq!(
            v["messages"][0]["text"],
            "Totals are off @Bo Li see the report (https://acme.test/x)"
        );
        assert_eq!(v["messages"][0]["at"], "2023-11-14T22:13:20Z");
        assert_eq!(v["messages"][1]["text"], "On it & checking");

        let r = call(
            &s,
            "slack_channel",
            json!({ "channel": "#releases", "limit": 5 }),
        );
        let v: Value = serde_json::from_str(&text(&r)).unwrap();
        assert_eq!(v["messages"][0]["text"], "first", "oldest first");

        assert_eq!(
            slack_thread_link(
                "https://acme.slack.com/archives/C1ABCDEFG/p1700000060000100?thread_ts=1700000000.123456&cid=C1ABCDEFG"
            ),
            Some(("C1ABCDEFG".into(), "1700000000.123456".into()))
        );
        assert_eq!(
            slack_channel_id("C0RELEASE1").as_deref(),
            Some("C0RELEASE1")
        );
        assert_eq!(
            slack_channel_id("https://acme.slack.com/archives/C0RELEASE1").as_deref(),
            Some("C0RELEASE1")
        );
        assert!(slack_channel_id("releases").is_none());
    }

    #[test]
    fn fetches_slack_threads_the_ticket_links_before_the_run() {
        let ticket = json!({
            "key": "DE-7",
            "fields": { "description": "Thread: https://acme.slack.com/archives/C024BE91L/p1700000000123456 (and again https://acme.slack.com/archives/C024BE91L/p1700000000123456)" }
        });
        let fake = Fake::default().with(
            "slack conversations.replies",
            json!({ "ok": true, "messages": [{ "username": "bot", "ts": "1700000000.123456", "text": "hi" }] }),
        );
        let s = server(&[Connector::SlackThread], &fake);
        let tmp = tempfile::tempdir().unwrap();
        let (fetched, notes) = s.fetch_before(&ticket, tmp.path());
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(fetched.len(), 1, "the same thread once");
        assert!(
            tmp.path()
                .join("slack-C024BE91L-1700000000.123456.json")
                .is_file()
        );
    }

    #[test]
    fn keeps_database_queries_to_one_read() {
        for ok in [
            "SELECT * FROM orders LIMIT 5;",
            "  with t as (select 1) select * from t",
            "-- why\nEXPLAIN SELECT 1",
            "select ';' as semi, \"a;b\" from x",
            "select 1 -- trailing; comment",
            "(select 1)",
        ] {
            assert!(read_only_sql(ok).is_ok(), "{ok}");
        }
        for bad in [
            "DELETE FROM orders",
            "select 1; set default_transaction_read_only = off",
            "select 1; drop table x",
            "UPDATE orders SET total = 0",
            "begin",
            "/* hi */ select 1; delete from x",
        ] {
            assert!(read_only_sql(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn reads_postgres_urls() {
        let u = PgUrl::parse("postgres://reader:p%40ss@db.acme.test:6543/shop?sslmode=require")
            .unwrap();
        assert_eq!(
            u,
            PgUrl {
                host: "db.acme.test".into(),
                port: "6543".into(),
                user: "reader".into(),
                password: "p@ss".into(),
                database: "shop".into(),
                sslmode: Some("require".into()),
            }
        );
        assert_eq!(PgUrl::parse("postgresql://r@h/db").unwrap().port, "5432");
        for bad in ["mysql://r@h/db", "postgres://h/db", "postgres://r@h"] {
            assert!(PgUrl::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn queries_the_database_and_lists_its_tables() {
        let fake = Fake::default()
            .with(
                "db SELECT table_schema",
                json!("table_schema,table_name,column_name,data_type,is_nullable\npublic,orders,id,integer,NO\npublic,orders,total,numeric,YES\npublic,users,id,integer,NO\n"),
            )
            .with(
                "db SELECT id FROM orders",
                json!(format!("id\n{}", (1..=600).map(|n| n.to_string()).collect::<Vec<_>>().join("\n"))),
            );
        let s = server(&[Connector::DbSchema, Connector::DbQuery], &fake);
        let r = call(&s, "db_schema", json!({}));
        let v: Value = serde_json::from_str(&text(&r)).unwrap();
        assert_eq!(v["tables"][0]["table"], "public.orders");
        assert_eq!(
            v["tables"][0]["columns"],
            json!(["id integer not null", "total numeric"])
        );
        assert_eq!(v["tables"][1]["table"], "public.users");
        assert_eq!(
            call(&s, "db_schema", json!({ "table": "x'; drop" }))["isError"],
            true
        );

        let r = call(&s, "db_query", json!({ "sql": "SELECT id FROM orders" }));
        let t = text(&r);
        assert!(t.starts_with("600 rows (CSV)\nid\n1\n"));
        assert!(t.contains("100 more rows"));
        let r = call(&s, "db_query", json!({ "sql": "delete from orders" }));
        assert_eq!(r["isError"], true);
        assert!(!fake.calls.borrow().iter().any(|c| c.contains("delete")));
    }
}
