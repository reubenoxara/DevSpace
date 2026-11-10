//! The connectors: each service DevSpace reads for runner agents (Jira,
//! GitHub, Figma, Confluence, Slack, a database, Sigrid, Google), what it reads, the user's
//! login to it (set or missing, never the values), each repo with where its
//! settings come from, which agents use it, and a test that makes one
//! harmless read for a repo. Settings › Connectors shows it from DevSpace's
//! clients ([`settings`]); the Agents page's library ([`library`]) shows a
//! project's clients and agents.

use std::path::Path;

use serde::Serialize;
use serde_json::Value;
use specta::Type;

use super::connect::{Fetch, Live};
use super::run::{Client, Repo, Setup};
use super::{Connector, Found, Service, When};
use crate::clients::{ClientsResult, SourcedVar, Store, ValueSource, is_secret};
use crate::manifest::types::Manifest;

/// One read, as the library shows it.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReadInfo {
    pub id: Connector,
    pub label: String,
    pub description: String,
    /// What it fetches when it's set to Before; `None` when it can only be
    /// called during the run.
    pub before: Option<String>,
}

/// Whether a client has what a service reads with.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ClientLogin {
    pub client: String,
    /// The repo is connected to the service (a tool's own client file reads
    /// whatever it has settings for, so it counts as connected).
    pub connected: bool,
    pub ready: bool,
    /// The settings it still needs, e.g. `FIGMA_TOKEN`.
    pub missing: Vec<String>,
}

/// An agent that uses a service, and how.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UsedBy {
    pub agent: String,
    pub before: u32,
    pub during: u32,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ConnectorInfo {
    pub id: Service,
    pub name: String,
    pub description: String,
    /// Where its login comes from, in words.
    pub login: String,
    pub reads: Vec<ReadInfo>,
    pub clients: Vec<ClientLogin>,
    pub used_by: Vec<UsedBy>,
}

impl Connector {
    pub fn label(self) -> &'static str {
        match self {
            Connector::JiraIssue => "Issues",
            Connector::JiraSearch => "Search",
            Connector::JiraAttachment => "Attachments",
            Connector::GithubPr => "Pull requests",
            Connector::GithubIssue => "Issues",
            Connector::GithubFile => "Files",
            Connector::GithubSearch => "Code search",
            Connector::FigmaFile => "Files",
            Connector::FigmaNode => "Frames",
            Connector::FigmaImage => "Frame images",
            Connector::ConfluencePage => "Pages",
            Connector::ConfluenceSearch => "Search",
            Connector::SlackThread => "Threads",
            Connector::SlackChannel => "Channels",
            Connector::DbSchema => "Schema",
            Connector::DbQuery => "Queries",
            Connector::SigridRatings => "Ratings",
            Connector::SigridChanges => "Changed code",
            Connector::SigridSecurity => "Security findings",
            Connector::SigridReliability => "Reliability findings",
            Connector::SigridDependencies => "Vulnerable dependencies",
            Connector::SigridRefactoring => "Refactoring candidates",
            Connector::GoogleSheet => "Sheets",
            Connector::GoogleDoc => "Docs",
        }
    }

    fn description(self) -> &'static str {
        match self {
            Connector::JiraIssue => {
                "An issue's fields, description, comments, attachments and links."
            }
            Connector::JiraSearch => "Issues matching a JQL search.",
            Connector::JiraAttachment => {
                "One of an issue's attachments: images shown, text files read."
            }
            Connector::GithubPr => "A pull request with its files, patches, reviews and threads.",
            Connector::GithubIssue => "A GitHub issue with its comments.",
            Connector::GithubFile => "A file of the client's repository at any branch or commit.",
            Connector::GithubSearch => "Code search in the client's repository.",
            Connector::FigmaFile => "A file's pages and top-level frames.",
            Connector::FigmaNode => "One frame's layers, text, layout, colours and fonts.",
            Connector::FigmaImage => "A frame drawn as a PNG.",
            Connector::ConfluencePage => "A page's text, with its space, parents and version.",
            Connector::ConfluenceSearch => "Pages matching a CQL search or words.",
            Connector::SlackThread => "A thread's messages, with who wrote them, by its link.",
            Connector::SlackChannel => "A channel's recent messages, by its name, id or link.",
            Connector::DbSchema => "The tables and their columns, outside Postgres's own schemas.",
            Connector::DbQuery => {
                "One SELECT (or WITH, EXPLAIN, SHOW), read-only, 15 seconds and 500 rows at most."
            }
            Connector::SigridRatings => {
                "The repo's maintainability rating, per technology, and its architecture quality."
            }
            Connector::SigridChanges => "The quality of new and changed code between two dates.",
            Connector::SigridSecurity => {
                "Open security findings with file, line, severity and type, by path."
            }
            Connector::SigridReliability => {
                "Open reliability findings with file, line, severity and type, by path."
            }
            Connector::SigridDependencies => {
                "Dependencies with known vulnerabilities: name, version and each vulnerability."
            }
            Connector::SigridRefactoring => {
                "The worst code for one property (duplication, unit size, complexity…)."
            }
            Connector::GoogleSheet => {
                "A spreadsheet's tabs and the values of a range, 500 rows at most."
            }
            Connector::GoogleDoc => "A document's text, with its headings, lists and tables.",
        }
    }

    fn before_from(self) -> Option<&'static str> {
        match self {
            Connector::JiraIssue => Some("The ticket's linked issues, parent and subtasks."),
            Connector::JiraAttachment => Some("The ticket's text attachments (logs, exports)."),
            Connector::GithubPr => {
                Some("Pull requests the ticket links, in the client's repository.")
            }
            Connector::FigmaNode => Some("Figma frames the ticket links."),
            Connector::FigmaImage => Some("Figma frames the ticket links, as images."),
            Connector::ConfluencePage => {
                Some("Confluence pages the ticket links, on the client's site.")
            }
            Connector::SlackThread => Some("Slack threads the ticket links."),
            Connector::SigridRatings => Some("The repo's current ratings."),
            Connector::SigridSecurity | Connector::SigridReliability => Some(
                "Open findings in the files a pull request changes; every open finding otherwise.",
            ),
            Connector::SigridDependencies => Some("Every dependency with a known vulnerability."),
            Connector::GoogleSheet => {
                Some("Google Sheets the ticket links, the tab the link names.")
            }
            Connector::GoogleDoc => Some("Google Docs the ticket links."),
            _ => None,
        }
    }
}

fn about(service: Service) -> (&'static str, &'static str, &'static str) {
    match service {
        Service::Jira => (
            "Jira",
            "The client's Jira: issues, searches and attachments.",
            "Your Jira login (JIRA_EMAIL and JIRA_API_TOKEN) in Settings › Connectors, used on every client's site, and JIRA_URL on the client.",
        ),
        Service::Github => (
            "GitHub",
            "The client's repository on GitHub: pull requests, issues, files and code search, never outside it.",
            "Your own gh login, and REPO_DIR on the repo to find the repository.",
        ),
        Service::Confluence => (
            "Confluence",
            "The client's Confluence: pages and searches, with the same Atlassian login as Jira.",
            "Your Jira login (JIRA_EMAIL and JIRA_API_TOKEN) in Settings › Connectors, and the client's CONFLUENCE_URL, or JIRA_URL with /wiki added.",
        ),
        Service::Slack => (
            "Slack",
            "The client's Slack: a thread or a channel's recent messages, never posting.",
            "SLACK_TOKEN in Settings › Connectors: a Slack app's token with read scopes only (channels:history, groups:history, channels:read, groups:read, users:read). A client can set its own.",
        ),
        Service::Database => (
            "Database",
            "A repo's staging Postgres: its schema and read-only queries, through psql.",
            "DATABASE_URL on the repo (postgres://user:password@host/db), for a user that can only read. DevSpace also runs every query in a read-only transaction.",
        ),
        Service::Figma => (
            "Figma",
            "Figma files and frames: their layers, text and layout, or a frame as an image.",
            "FIGMA_TOKEN in Settings › Connectors. A client can set its own.",
        ),
        Service::Sigrid => (
            "Sigrid",
            "Sigrid's ratings and open findings for the repo: maintainability, security, reliability and vulnerable dependencies, read only.",
            "SIGRID_TOKEN in Settings › Connectors (your own Sigrid token, from Sigrid's user settings), SIGRID_CUSTOMER on the client and SIGRID_SYSTEM (and SIGRID_SUBSYSTEM) on the repo. A repo without SIGRID_SYSTEM skips Sigrid's reads.",
        ),
        Service::Google => (
            "Google",
            "Google Sheets and Docs the ticket links or the client lists, read only. Never a search of your Drive.",
            "Your Google login in Settings › Connectors: GOOGLE_CLIENT_ID and GOOGLE_CLIENT_SECRET (an Internal OAuth client, Desktop app) and a read-only GOOGLE_REFRESH_TOKEN, made with scripts/google-login.js in ../Workflows. GOOGLE_FILES on the client lists files its agents may read besides those the ticket links.",
        ),
    }
}

/// A service's name, e.g. `Figma`.
pub fn service_name(service: Service) -> &'static str {
    about(service).0
}

/// The settings a client needs for a service.
pub fn needs(service: Service) -> &'static [&'static str] {
    match service {
        Service::Jira => &["JIRA_URL", "JIRA_EMAIL", "JIRA_API_TOKEN"],
        Service::Github => &["REPO_DIR"],
        Service::Figma => &["FIGMA_TOKEN"],
        Service::Confluence => &["JIRA_URL", "JIRA_EMAIL", "JIRA_API_TOKEN"],
        Service::Slack => &["SLACK_TOKEN"],
        Service::Database => &["DATABASE_URL"],
        Service::Sigrid => &["SIGRID_TOKEN", "SIGRID_CUSTOMER", "SIGRID_SYSTEM"],
        Service::Google => super::google::LOGIN,
    }
}

/// The keys of the user's own login a service reads with, kept in
/// `logins.env`; none for GitHub (the user's `gh` login) and the database
/// (per repo).
pub fn login_keys(service: Service) -> &'static [&'static str] {
    match service {
        Service::Jira | Service::Confluence => &["JIRA_EMAIL", "JIRA_API_TOKEN"],
        Service::Figma => &["FIGMA_TOKEN"],
        Service::Slack => &["SLACK_TOKEN"],
        Service::Sigrid => &["SIGRID_TOKEN"],
        Service::Google => super::google::LOGIN,
        Service::Github | Service::Database => &[],
    }
}

/// Where one of the settings a repo needs for a service comes from.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct KeySource {
    pub key: String,
    /// `None` when it isn't set anywhere.
    pub from: Option<ValueSource>,
}

/// Whether a repo has what a service reads with, and where each setting
/// comes from. Key names only.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RepoConnector {
    pub repo: String,
    pub client: String,
    pub ready: bool,
    pub missing: Vec<String>,
    pub keys: Vec<KeySource>,
}

/// One service on Settings › Connectors.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ConnectorSettings {
    pub id: Service,
    pub name: String,
    pub description: String,
    /// Where its login and settings come from, in words.
    pub login: String,
    pub reads: Vec<ReadInfo>,
    /// The user's login to it, from `logins.env` (secrets as hints only);
    /// empty when it has none of its own (GitHub, the database).
    pub login_keys: Vec<SourcedVar>,
    /// Every login key has a value.
    pub login_set: bool,
    /// `logins.env`'s version, to save the login against.
    pub logins_version: String,
    /// The repos it's connected to.
    pub repos: Vec<RepoConnector>,
    /// The repos it isn't connected to, to add it to one.
    pub other_repos: Vec<RepoRef>,
}

/// A repo, with its client.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RepoRef {
    pub repo: String,
    pub client: String,
}

fn reads_of(service: Service) -> Vec<ReadInfo> {
    Connector::ALL
        .into_iter()
        .filter(|c| c.service() == service)
        .map(|c| ReadInfo {
            id: c,
            label: c.label().into(),
            description: c.description().into(),
            before: c.before_from().map(String::from),
        })
        .collect()
}

/// Every service from DevSpace's clients: the user's login to it and every
/// repo with where its settings come from. Values never leave, only hints.
pub fn settings(store: &Store) -> ClientsResult<Vec<ConnectorSettings>> {
    let logins = store.read_logins()?;
    let mut resolved = Vec::new();
    for entry in store.repos() {
        if let Some(r) = store.resolve(&entry.name)? {
            let connected = store.connected(&r.name)?.unwrap_or_default();
            resolved.push((r, connected));
        }
    }
    Ok(Service::ALL
        .iter()
        .map(|&service| {
            let (name, description, login) = about(service);
            let login_keys: Vec<SourcedVar> = login_keys(service)
                .iter()
                .map(
                    |key| match logins.vars.iter().find(|v| v.key == *key && !v.empty) {
                        Some(v) => SourcedVar {
                            var: v.clone(),
                            from: Some(ValueSource::Logins),
                            from_name: None,
                        },
                        None => SourcedVar {
                            var: crate::config::env_var(key, "", is_secret(key, ""), None),
                            from: None,
                            from_name: None,
                        },
                    },
                )
                .collect();
            ConnectorSettings {
                id: service,
                name: name.into(),
                description: description.into(),
                login: login.into(),
                reads: reads_of(service),
                login_set: login_keys.iter().all(|k| k.from.is_some()),
                login_keys,
                logins_version: logins.version.clone(),
                other_repos: resolved
                    .iter()
                    .filter(|(_, c)| !c.contains(&service))
                    .map(|(r, _)| RepoRef {
                        repo: r.name.clone(),
                        client: r.client.clone(),
                    })
                    .collect(),
                repos: resolved
                    .iter()
                    .filter(|(_, c)| c.contains(&service))
                    .map(|(r, _)| {
                        let keys: Vec<KeySource> = needs(service)
                            .iter()
                            .map(|k| KeySource {
                                key: k.to_string(),
                                from: r
                                    .values
                                    .get(*k)
                                    .filter(|(v, _)| !v.is_empty())
                                    .map(|(_, from)| *from),
                            })
                            .collect();
                        let missing: Vec<String> = keys
                            .iter()
                            .filter(|k| k.from.is_none())
                            .map(|k| k.key.clone())
                            .collect();
                        RepoConnector {
                            repo: r.name.clone(),
                            client: r.client.clone(),
                            ready: missing.is_empty(),
                            missing,
                            keys,
                        }
                    })
                    .collect(),
            }
        })
        .collect())
}

/// Every service, with the project's clients' logins and agents.
pub fn library(
    m: &Manifest,
    root: &Path,
    clients: &[String],
    agents: &[Found],
) -> Vec<ConnectorInfo> {
    let loaded: Vec<(String, Option<Client>)> = clients
        .iter()
        .map(|c| (c.clone(), Client::load(m, root, c).ok()))
        .collect();
    Service::ALL
        .iter()
        .map(|&service| {
            let (name, description, login) = about(service);
            ConnectorInfo {
                id: service,
                name: name.into(),
                description: description.into(),
                login: login.into(),
                reads: reads_of(service),
                clients: loaded
                    .iter()
                    .map(|(name, client)| {
                        let missing: Vec<String> = needs(service)
                            .iter()
                            .filter(|k| client.as_ref().is_none_or(|c| c.var(k).is_err()))
                            .map(|k| k.to_string())
                            .collect();
                        ClientLogin {
                            client: name.clone(),
                            connected: client.as_ref().is_some_and(|c| c.allows(service)),
                            ready: missing.is_empty(),
                            missing,
                        }
                    })
                    .collect(),
                used_by: agents
                    .iter()
                    .filter_map(|a| {
                        let count = |w: When| {
                            a.def
                                .connectors
                                .iter()
                                .filter(|(c, when)| c.service() == service && **when == w)
                                .count() as u32
                        };
                        let (before, during) = (count(When::Before), count(When::During));
                        (before + during > 0).then(|| UsedBy {
                            agent: a.id.clone(),
                            before,
                            during,
                        })
                    })
                    .collect(),
            }
        })
        .collect()
}

/// Makes one harmless read for `client` and says what it found.
pub fn test(m: &Manifest, root: &Path, service: Service, client: &str) -> Result<String, String> {
    test_client(&Client::load(m, root, client)?, service)
}

/// [`test`] with a client already loaded (from DevSpace's clients, say).
pub fn test_client(client: &Client, service: Service) -> Result<String, String> {
    let missing: Vec<&str> = needs(service)
        .iter()
        .copied()
        .filter(|k| client.var(k).is_err())
        .collect();
    if !missing.is_empty() {
        let (logins, own): (Vec<&str>, Vec<&str>) = missing
            .iter()
            .partition(|k| login_keys(service).contains(k));
        let mut parts = Vec::new();
        if !logins.is_empty() {
            parts.push(format!("{} in Settings › Connectors", logins.join(", ")));
        }
        if !own.is_empty() {
            parts.push(format!("{} in the client's settings", own.join(", ")));
        }
        return Err(format!("Set {}.", parts.join(", and ")));
    }
    let setup = Setup::from_env();
    let live = Live {
        setup: &setup,
        client,
    };
    let json = |bytes: Vec<u8>| serde_json::from_slice::<Value>(&bytes).unwrap_or_default();
    match service {
        Service::Jira => {
            let me = json(live.jira("/rest/api/2/myself", &[])?);
            Ok(format!(
                "Signed in to Jira as {}.",
                me["displayName"].as_str().unwrap_or("someone")
            ))
        }
        Service::Github => {
            let dir = client
                .repo_dir
                .clone()
                .ok_or("Set REPO_DIR in the client's settings.")?;
            let repo = Repo::open(&setup, &dir)?;
            live.github(&format!("repos/{}", repo.slug), &[], None)?;
            Ok(format!("Can read {} with your gh login.", repo.slug))
        }
        Service::Confluence => {
            let me = json(live.confluence("/rest/api/user/current", &[])?);
            Ok(format!(
                "Signed in to Confluence as {}.",
                me["displayName"].as_str().unwrap_or("someone")
            ))
        }
        Service::Slack => {
            let me = json(live.slack("auth.test", &[])?);
            Ok(format!(
                "Signed in to Slack ({}) as {}.",
                me["team"].as_str().unwrap_or("a workspace"),
                me["user"].as_str().unwrap_or("someone")
            ))
        }
        Service::Database => {
            let out = live.db(
                "SELECT current_user, current_database(), current_setting('transaction_read_only')",
            )?;
            let row = out.lines().nth(1).unwrap_or_default();
            let cols: Vec<&str> = row.split(',').collect();
            Ok(format!(
                "Connected to {} as {} (read-only: {}).",
                cols.get(1).unwrap_or(&"?"),
                cols.first().unwrap_or(&"?"),
                cols.get(2).unwrap_or(&"?")
            ))
        }
        Service::Figma => {
            let me = json(live.figma("/v1/me", &[])?);
            Ok(format!(
                "Signed in to Figma as {}.",
                me["handle"].as_str().unwrap_or("someone")
            ))
        }
        Service::Sigrid => {
            let (customer, system, subsystem) = super::sigrid::scope(client)?;
            let ratings = json(live.sigrid("maintainability", &[], &[])?);
            Ok(format!(
                "Read {customer}/{system}{}: {}.",
                subsystem.map(|s| format!(" ({s})")).unwrap_or_default(),
                super::sigrid::rating_line(&ratings)
            ))
        }
        Service::Google => {
            let answer = super::google::exchange(
                &setup,
                client.var("GOOGLE_CLIENT_ID")?,
                client.var("GOOGLE_CLIENT_SECRET")?,
                client.var("GOOGLE_REFRESH_TOKEN")?,
            )?;
            google_test_line(&answer, client, &live)
        }
    }
}

/// What Google's test read says: the token's scopes, refused when one can
/// write, and the title of the first file the client lists.
fn google_test_line(answer: &Value, client: &Client, fetch: &dyn Fetch) -> Result<String, String> {
    let scope = answer["scope"].as_str().unwrap_or_default();
    let writes = super::google::write_scopes(scope);
    if !writes.is_empty() {
        return Err(format!(
            "This GOOGLE_REFRESH_TOKEN can write ({}). Agents' reads need a read-only one: run scripts/google-login.js in ../Workflows without --write and save the token it prints.",
            writes.join(", ")
        ));
    }
    let can: Vec<&str> = super::google::READ_SCOPES
        .iter()
        .filter(|s| scope.split_whitespace().any(|x| x == **s))
        .map(|s| {
            if s.contains("spreadsheets") {
                "Sheets"
            } else {
                "Docs"
            }
        })
        .collect();
    let mut line = format!(
        "Signed in to Google, read only ({}).",
        if can.is_empty() {
            "no Sheets or Docs scope".to_string()
        } else {
            can.join(" and ")
        }
    );
    if let Some(id) = super::google::listed_files(client).first() {
        let title = fetch
            .google(
                &format!("{}/{id}", super::google::SHEETS_API),
                &[("fields", "properties.title".into())],
            )
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .and_then(|v| v["properties"]["title"].as_str().map(String::from))
            .or_else(|| {
                fetch
                    .google(
                        &format!("{}/{id}", super::google::DOCS_API),
                        &[("fields", "title".into())],
                    )
                    .ok()
                    .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
                    .and_then(|v| v["title"].as_str().map(String::from))
            });
        line.push_str(&match title {
            Some(t) => format!(" Can open \"{t}\" from GOOGLE_FILES."),
            None => {
                " Couldn't open the first file in GOOGLE_FILES: can your account see it?".into()
            }
        });
    }
    Ok(line)
}

/// What one service an agent uses reads from for one repo, as the Run form
/// shows it under the client picker. Never a secret: hosts, names and
/// whether a login is set.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ConnectorLine {
    pub service: Service,
    pub name: String,
    /// The reads the agent ticks for it, by label.
    pub reads: Vec<String>,
    /// Everything it needs is set.
    pub ready: bool,
    /// The repo isn't set up for it, so its reads are skipped (Sigrid).
    pub skipped: bool,
    /// Where it reads, e.g. `chill.atlassian.net · CDC` or `cms / backend`.
    pub detail: Option<String>,
    /// The settings it still needs, e.g. `SIGRID_TOKEN`.
    pub missing: Vec<String>,
}

/// The lines for every service `def` uses, for this repo's settings: the
/// same `needs` as Settings › Connectors, so the two agree.
pub fn lines_for(def: &super::AgentDef, client: &Client) -> Vec<ConnectorLine> {
    let mut out = Vec::new();
    for service in Service::ALL {
        let reads: Vec<String> = def
            .connectors
            .keys()
            .filter(|c| c.service() == service)
            .map(|c| c.label().to_string())
            .collect();
        if reads.is_empty() {
            continue;
        }
        let missing: Vec<String> = needs(service)
            .iter()
            .filter(|k| client.var(k).is_err())
            .map(|k| k.to_string())
            .collect();
        let (skipped, detail) = if !client.allows(service) {
            (
                true,
                Some("not connected on this repo, skipped".to_string()),
            )
        } else if service == Service::Sigrid && !super::sigrid::set_up(client) {
            (true, Some("not set up for this repo, skipped".to_string()))
        } else {
            (false, detail(service, client))
        };
        out.push(ConnectorLine {
            service,
            name: service_name(service).to_string(),
            reads,
            ready: !skipped && missing.is_empty(),
            skipped,
            detail,
            missing: if skipped { Vec::new() } else { missing },
        });
    }
    out
}

/// Where a service reads for a repo, e.g. `chill.atlassian.net · CDC` or
/// `chillinsurance · cms / backend`. Hosts and names only, never a secret.
pub fn detail(service: Service, client: &Client) -> Option<String> {
    let host = |key: &str| client.var(key).ok().and_then(host_of);
    match service {
        Service::Sigrid => super::sigrid::scope(client).ok().map(|(c, s, sub)| {
            format!(
                "{c} · {s}{}",
                sub.map(|x| format!(" / {x}")).unwrap_or_default()
            )
        }),
        Service::Jira => host("JIRA_URL").map(|h| match client.var("JIRA_PROJECT") {
            Ok(p) => format!("{h} · {p}"),
            Err(_) => h,
        }),
        Service::Confluence => client
            .var("CONFLUENCE_URL")
            .ok()
            .and_then(host_of)
            .or_else(|| host("JIRA_URL").map(|h| format!("{h}/wiki"))),
        Service::Github => client
            .repo_dir
            .as_ref()
            .map(|d| origin_slug(d).unwrap_or_else(|| crate::paths::tilde(d))),
        Service::Database => client
            .var("DATABASE_URL")
            .ok()
            .and_then(|u| super::connect::PgUrl::parse(u).ok())
            .map(|u| format!("{} · {}", u.host, u.database)),
        Service::Figma | Service::Slack => needs(service)
            .iter()
            .all(|k| client.var(k).is_ok())
            .then(|| "your login".to_string()),
        Service::Google => needs(service)
            .iter()
            .all(|k| client.var(k).is_ok())
            .then(|| match super::google::listed_files(client).len() {
                0 => "your login · files the ticket links".to_string(),
                1 => "your login · 1 listed file and the ticket's".to_string(),
                n => format!("your login · {n} listed files and the ticket's"),
            }),
    }
}

/// `owner/repo` from the clone's `origin`, read locally (no network, so the
/// Run form never waits on GitHub).
fn origin_slug(dir: &Path) -> Option<String> {
    let o = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["config", "--get", "remote.origin.url"])
        .output()
        .ok()?;
    slug_of(String::from_utf8_lossy(&o.stdout).trim())
}

/// `owner/repo` from `git@github.com:owner/repo.git` or
/// `https://github.com/owner/repo(.git)`.
fn slug_of(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("git@github.com:")
        .or_else(|| url.split_once("github.com/").map(|(_, r)| r))?;
    let rest = rest.trim_end_matches('/').trim_end_matches(".git");
    let mut parts = rest.split('/');
    let (owner, repo) = (parts.next()?, parts.next()?);
    (!owner.is_empty() && !repo.is_empty() && parts.next().is_none())
        .then(|| format!("{owner}/{repo}"))
}

/// `acme.atlassian.net` from `https://acme.atlassian.net/…`.
fn host_of(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let host = rest.split(['/', '?', '#']).next()?;
    // Never a login written into the URL.
    let host = host.rsplit('@').next()?;
    (!host.is_empty()).then(|| host.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn says_what_each_service_reads_for_a_repo_without_secrets() {
        let def: super::super::AgentDef = serde_json::from_str(
            r#"{"name":"R","connectors":{"jiraIssue":"before","sigridSecurity":"before","dbQuery":"during","figmaNode":"during"}}"#,
        )
        .unwrap();
        let vars = |pairs: &[(&str, &str)]| -> std::collections::BTreeMap<String, String> {
            pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect()
        };
        let chill = Client::from_vars(
            vars(&[
                ("JIRA_URL", "https://chill.atlassian.net"),
                ("JIRA_PROJECT", "CDC"),
                ("JIRA_EMAIL", "me@example.com"),
                ("JIRA_API_TOKEN", "jira-secret-token-1111"),
                ("SIGRID_TOKEN", "sigrid-secret-token-2222"),
                ("SIGRID_CUSTOMER", "chillinsurance"),
                ("SIGRID_SYSTEM", "cms"),
                ("SIGRID_SUBSYSTEM", "backend"),
                (
                    "DATABASE_URL",
                    "postgres://reader:db-secret-pw-3333@db.staging.example/cms",
                ),
            ]),
            "/".into(),
            "t".into(),
        );
        let lines = lines_for(&def, &chill);
        let by: Vec<(Service, bool, bool, Option<&str>)> = lines
            .iter()
            .map(|l| (l.service, l.ready, l.skipped, l.detail.as_deref()))
            .collect();
        assert_eq!(
            by,
            [
                (
                    Service::Jira,
                    true,
                    false,
                    Some("chill.atlassian.net · CDC")
                ),
                (Service::Figma, false, false, None),
                (
                    Service::Database,
                    true,
                    false,
                    Some("db.staging.example · cms")
                ),
                (
                    Service::Sigrid,
                    true,
                    false,
                    Some("chillinsurance · cms / backend")
                ),
            ]
        );
        assert_eq!(lines[1].missing, ["FIGMA_TOKEN"]);
        let json = serde_json::to_string(&lines).unwrap();
        for secret in ["jira-secret", "sigrid-secret", "db-secret", "reader"] {
            assert!(!json.contains(secret), "{secret} in {json}");
        }

        assert_eq!(
            slug_of("git@github.com:ChillInsurance/CMS-Backend.git").as_deref(),
            Some("ChillInsurance/CMS-Backend")
        );
        assert_eq!(
            slug_of("https://github.com/acme/shop").as_deref(),
            Some("acme/shop")
        );
        assert_eq!(slug_of("https://gitlab.com/acme/shop"), None);

        // Google's test read refuses a token that can write.
        let google = Client::from_vars(
            vars(&[
                ("GOOGLE_CLIENT_ID", "1.apps.googleusercontent.com"),
                ("GOOGLE_CLIENT_SECRET", "GOCSPX-secret-7777"),
                ("GOOGLE_REFRESH_TOKEN", "1//refresh-8888"),
            ]),
            "/".into(),
            "t".into(),
        );
        let setup = Setup::from_env();
        let live = Live {
            setup: &setup,
            client: &google,
        };
        let writes = serde_json::json!({ "scope": "https://www.googleapis.com/auth/spreadsheets" });
        let err = google_test_line(&writes, &google, &live).unwrap_err();
        assert!(err.contains("can write"), "{err}");
        let reads = serde_json::json!({ "scope": super::super::google::READ_SCOPES.join(" ") });
        assert_eq!(
            google_test_line(&reads, &google, &live).unwrap(),
            "Signed in to Google, read only (Sheets and Docs)."
        );
        assert_eq!(
            detail(Service::Google, &google).as_deref(),
            Some("your login · files the ticket links")
        );

        // A repo without Sigrid: skipped, not missing.
        let fp = Client::from_vars(
            vars(&[("SIGRID_TOKEN", "x-token-4444")]),
            "/".into(),
            "t".into(),
        );
        let sigrid = lines_for(&def, &fp)
            .into_iter()
            .find(|l| l.service == Service::Sigrid)
            .unwrap();
        assert!(sigrid.skipped && !sigrid.ready && sigrid.missing.is_empty());
        assert_eq!(
            sigrid.detail.as_deref(),
            Some("not set up for this repo, skipped")
        );

        // Connected to Jira alone: everything else is skipped, settings or not.
        let mut only_jira = Client::from_vars(
            vars(&[
                ("JIRA_URL", "https://chill.atlassian.net"),
                ("JIRA_EMAIL", "me@example.com"),
                ("JIRA_API_TOKEN", "jira-secret-token-1111"),
                ("DATABASE_URL", "postgres://reader:pw-3333@db.example/cms"),
            ]),
            "/".into(),
            "t".into(),
        );
        only_jira.connected = Some([Service::Jira].into());
        let lines = lines_for(&def, &only_jira);
        let skipped: Vec<(Service, bool)> = lines.iter().map(|l| (l.service, l.skipped)).collect();
        assert_eq!(
            skipped,
            [
                (Service::Jira, false),
                (Service::Figma, true),
                (Service::Database, true),
                (Service::Sigrid, true)
            ]
        );
        assert_eq!(
            lines[2].detail.as_deref(),
            Some("not connected on this repo, skipped")
        );
        assert!(only_jira.require(Service::Github).is_err());
    }

    #[test]
    fn lists_each_service_with_clients_logins_and_agents() {
        let tmp = tempfile::tempdir().unwrap();
        let clients = tmp.path().join("pickup/clients");
        fs::create_dir_all(&clients).unwrap();
        fs::write(
            clients.join("acme.env"),
            "JIRA_URL=https://acme.atlassian.net\nJIRA_EMAIL=me@example.com\nJIRA_API_TOKEN=tok-0123456789\n",
        )
        .unwrap();
        let m: Manifest = serde_json::from_value(serde_json::json!({
            "id": "agents", "name": "Agents", "agents": "*/agent.json",
            "clients": ["pickup/clients/*.env"]
        }))
        .unwrap();
        let agent = Found {
            id: "triage".into(),
            dir: tmp.path().join("triage"),
            def: serde_json::from_str(
                r#"{"name":"T","connectors":{"jiraIssue":"before","jiraSearch":"during"}}"#,
            )
            .unwrap(),
        };
        let lib = library(&m, tmp.path(), &["ACME".into()], &[agent]);
        let ids: Vec<Service> = lib.iter().map(|c| c.id).collect();
        assert_eq!(
            ids,
            [
                Service::Jira,
                Service::Github,
                Service::Figma,
                Service::Confluence,
                Service::Slack,
                Service::Database,
                Service::Sigrid,
                Service::Google
            ]
        );
        let jira = &lib[0];
        assert!(jira.clients[0].ready);
        assert_eq!(jira.used_by[0].before, 1);
        assert_eq!(jira.used_by[0].during, 1);
        assert!(jira.reads[0].before.is_some());
        assert!(jira.reads[1].before.is_none(), "search is during only");
        let figma = &lib[2];
        assert_eq!(figma.clients[0].missing, ["FIGMA_TOKEN"]);
        assert!(figma.used_by.is_empty());
        // Never a value, only names.
        assert!(
            !serde_json::to_string(&lib)
                .unwrap()
                .contains("tok-0123456789")
        );

        let err = test(&m, tmp.path(), Service::Figma, "ACME").unwrap_err();
        assert!(err.contains("FIGMA_TOKEN"));
    }
}
