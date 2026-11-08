//! Home: what needs the user, what's running and how things are going,
//! built from what DevSpace already records. Nothing here approves,
//! continues or starts anything: each row names the page where it's
//! answered. The menu bar counts the same `needs_you` list.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::SystemTime;

use rusqlite::{Connection, params};
use serde::Serialize;
use specta::Type;

use crate::agentlogs::sessions::AgentSession;
use crate::manifest::Project;
use crate::manifest::command::{InputValue, RunInputs};
use crate::manifest::types::ParamType;
use crate::runs::{self, RunFilter, RunStatus, Trigger, slots};
use crate::schedule::{self, Shape};

/// Failed runs, refused calls and incomplete reports count for this long
/// after the run ended, so an old one doesn't wait on Home for ever.
pub const RECENT_DAYS: i64 = 7;
/// Most running and queued runs listed; the rest are on the Runs page.
const ACTIVE_SHOWN: usize = 6;
/// Longest question or report status shown in a row.
const SHORT: usize = 120;

/// What waits on the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum NeedKind {
    /// An account paused after a rate-limit rejection.
    Paused,
    /// A pipeline step waiting for Continue.
    Gate,
    /// An orchestration's request to run a tool that publishes.
    Approval,
    /// An orchestrator's question.
    Question,
    /// An orchestration past its caps, waiting for Allow more.
    Cap,
    Failed,
    Lost,
    /// A runner agent's run with refused calls not yet looked at.
    Refusals,
    /// A run that succeeded with a report that says it couldn't finish.
    Incomplete,
    /// A Claude account whose token expires within 30 days, or has.
    TokenExpiry,
}

/// What a row's button does instead of opening a page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum HomeAction {
    /// Lets the account's queued runs start before its rate limit resets,
    /// as the Runs page's Resume now does.
    ResumeAccount { account: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct NeedsYou {
    /// Unique in the list, e.g. `gate:<pipeline run>:<step>`.
    pub key: String,
    pub kind: NeedKind,
    pub title: String,
    /// What it waits for: the step, the round, the client.
    pub detail: Option<String>,
    pub ticket: Option<String>,
    /// Since when it has waited (ISO); none for a paused account.
    pub since: Option<String>,
    /// When a paused account resets, or an account's token expires (ISO).
    pub until: Option<String>,
    /// The page where it's answered, e.g. `/pipelines/runs/<id>`.
    pub link: String,
    pub action: Option<HomeAction>,
    /// Started by a schedule, while nobody was watching.
    pub scheduled: bool,
}

/// A run going or waiting for a slot.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ActiveRun {
    pub run_id: String,
    pub tool_name: String,
    pub status: RunStatus,
    pub ticket: Option<String>,
    pub client: Option<String>,
    /// The Claude account an agent run uses.
    pub account: Option<String>,
    pub created_at: String,
    pub started_at: Option<String>,
    /// Why a queued run waits.
    pub reason: Option<String>,
}

/// A Claude account: DevSpace's own (with its defaults), or another name
/// runs used lately (a `login.sh` login, `default`); its agent runs going and
/// waiting, and whether it's paused. How much of its five-hour window it has
/// used isn't estimated yet.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AccountState {
    pub name: String,
    pub running: u32,
    pub queued: u32,
    /// When its rate-limit pause ends (ISO), while it's paused.
    pub paused_until: Option<String>,
    /// One of DevSpace's accounts (Settings › Claude accounts).
    pub devspace: bool,
    /// A DevSpace account's default model, by its name in `MODELS`, and
    /// effort; `None` for Claude Code's.
    pub model: Option<String>,
    pub effort: Option<String>,
    /// When a DevSpace account's token expires (YYYY-MM-DD).
    pub expires_on: Option<String>,
}

/// An enabled schedule that fires later today.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ComingUp {
    pub schedule_id: String,
    pub project_id: String,
    pub tool_id: String,
    pub tool_name: String,
    /// The schedule's own name, if it has one.
    pub name: Option<String>,
    pub client: Option<String>,
    /// Its next firing today (ISO). None for "every N minutes", which counts
    /// from when launchd loaded it.
    pub at: Option<String>,
    pub every_minutes: Option<u32>,
}

/// Since Monday 00:00, local time, as Spend counts its weeks.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct WeekSummary {
    pub since: String,
    pub runs: u32,
    pub succeeded: u32,
    /// Failed or lost.
    pub failed: u32,
    /// Succeeded out of those that finished, cancelled runs aside; none
    /// before any has.
    pub success_share: Option<f64>,
    /// What agent sessions that started this week reported costing.
    pub spend_usd: f64,
    pub sessions: u32,
    /// Ticket keys named by this week's runs' inputs, sorted.
    pub tickets: Vec<String>,
}

/// What's set up, for an empty Home to say what to do first.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct HomeSetup {
    pub workspaces: u32,
    /// Projects found, and how many of them have problems.
    pub projects: u32,
    pub projects_with_errors: u32,
    pub tools: u32,
    /// Runs in history.
    pub runs: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct HomeSummary {
    /// Paused accounts, then failed scheduled runs, then the rest, each
    /// group oldest first.
    pub needs_you: Vec<NeedsYou>,
    /// The first few running runs, then the first few queued, in the order
    /// they'll start.
    pub active: Vec<ActiveRun>,
    pub running: u32,
    pub queued: u32,
    pub accounts: Vec<AccountState>,
    /// Most agent runs at once on one account (Settings); 0 for no limit.
    pub per_account_limit: u32,
    pub coming_up: Vec<ComingUp>,
    pub week: WeekSummary,
    pub setup: HomeSetup,
}

/// What `summary` needs besides the database.
pub struct Context<'a> {
    /// Seconds since 1970.
    pub now: i64,
    /// Runs' folders live here; a log anywhere else isn't read.
    pub runs_dir: &'a Path,
    pub projects: &'a [Project],
}

pub fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// An ISO time as SQLite writes them (`2026-11-06T09:30:00.000Z`), so they
/// compare as text.
pub fn iso(secs: i64) -> String {
    let plain = crate::agents::connect::iso_utc(secs);
    format!("{}.000Z", plain.trim_end_matches('Z'))
}

// ---- Seen marks ----

/// Marks a finished run as opened: it leaves Home's failed runs and
/// incomplete reports. A run still going isn't marked, so it shows if it
/// fails after the page was left.
pub fn mark_seen(conn: &Connection, run_id: &str) -> rusqlite::Result<bool> {
    Ok(conn.execute(
        "UPDATE runs SET seen_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         WHERE id = ?1 AND seen_at IS NULL AND status NOT IN ('queued', 'running')",
        [run_id],
    )? > 0)
}

/// Marks a finished run's refused calls as looked at (its Refused tab).
pub fn mark_refusals_seen(conn: &Connection, run_id: &str) -> rusqlite::Result<bool> {
    Ok(conn.execute(
        "UPDATE runs SET refusals_seen_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         WHERE id = ?1 AND refusals_seen_at IS NULL AND status NOT IN ('queued', 'running')",
        [run_id],
    )? > 0)
}

// ---- Needs you ----

/// DevSpace's clients, beside the runs' folder in the data folder.
fn store_for(runs_dir: &Path) -> crate::clients::Store {
    crate::clients::Store::in_data_dir(runs_dir.parent().unwrap_or(runs_dir))
}

/// Everything that waits on the user, in the order Home lists it.
pub fn needs_you(conn: &Connection, runs_dir: &Path, now: i64) -> rusqlite::Result<Vec<NeedsYou>> {
    let now_iso = iso(now);
    let recent = iso(now - RECENT_DAYS * 86_400);
    let mut out = Vec::new();
    paused(conn, &now_iso, &mut out);
    let store = store_for(runs_dir);
    expiring_tokens(&store, now, &mut out);
    expiring_sigrid(&store, now, &mut out);
    gates(conn, &mut out)?;
    orchestration_requests(conn, &mut out)?;
    failed_runs(conn, &recent, &mut out)?;
    refusals(conn, runs_dir, &recent, &mut out)?;
    incomplete_reports(conn, &recent, &mut out)?;
    out.sort_by(|a, b| {
        rank(a)
            .cmp(&rank(b))
            .then_with(|| a.since.cmp(&b.since))
            .then_with(|| a.key.cmp(&b.key))
    });
    Ok(out)
}

/// Paused accounts first, since they hold every queued run on them back;
/// then failed scheduled runs, since nobody was watching; then the rest.
fn rank(n: &NeedsYou) -> u8 {
    match n.kind {
        NeedKind::Paused => 0,
        NeedKind::Failed | NeedKind::Lost if n.scheduled => 1,
        _ => 2,
    }
}

fn paused(conn: &Connection, now_iso: &str, out: &mut Vec<NeedsYou>) {
    for (account, until) in slots::pauses(conn) {
        if until.as_str() <= now_iso {
            continue;
        }
        out.push(NeedsYou {
            key: format!("paused:{account}"),
            kind: NeedKind::Paused,
            title: format!("The {account} account is paused"),
            detail: Some("It hit its rate limit; its queued runs wait.".into()),
            ticket: None,
            since: None,
            until: Some(until),
            link: "/runs".into(),
            action: Some(HomeAction::ResumeAccount { account }),
            scheduled: false,
        });
    }
}

/// DevSpace's accounts whose token expires within 30 days, or has: the
/// user makes a new one with `claude setup-token`.
fn expiring_tokens(store: &crate::clients::Store, now: i64, out: &mut Vec<NeedsYou>) {
    use crate::clients::accounts::{EXPIRY_WARNING_DAYS, local_date};
    let today = local_date(now);
    for account in store.accounts().unwrap_or_default() {
        if account.token.is_none() {
            continue;
        }
        let (Some(days), Some(on)) = (account.days_left(&today), account.expires_on()) else {
            continue;
        };
        if days > EXPIRY_WARNING_DAYS {
            continue;
        }
        out.push(NeedsYou {
            key: format!("token:{}", account.name),
            kind: NeedKind::TokenExpiry,
            title: if days < 0 {
                format!(
                    "The {} account's Claude token expired on {on}",
                    account.name
                )
            } else {
                format!(
                    "The {} account's Claude token expires on {on}",
                    account.name
                )
            },
            detail: Some("Run `claude setup-token` in your terminal and replace the token.".into()),
            ticket: None,
            since: None,
            until: Some(format!("{on}T00:00:00.000Z")),
            link: CLAUDE_ACCOUNTS_PAGE.into(),
            action: None,
            scheduled: false,
        });
    }
}

/// The user's Sigrid token, when it expires within 30 days or has (a
/// year after `SIGRID_ADDED`).
fn expiring_sigrid(store: &crate::clients::Store, now: i64, out: &mut Vec<NeedsYou>) {
    use crate::clients::accounts::{
        EXPIRY_WARNING_DAYS, TOKEN_DAYS, format_date, local_date, parse_date,
    };
    let Ok(values) = store.logins_values() else {
        return;
    };
    if values
        .get("SIGRID_TOKEN")
        .is_none_or(|t| t.trim().is_empty())
    {
        return;
    }
    let Some(added) = values
        .get(crate::clients::SIGRID_ADDED)
        .and_then(|d| parse_date(d))
    else {
        return;
    };
    let Some(today) = parse_date(&local_date(now)) else {
        return;
    };
    let days = added + TOKEN_DAYS - today;
    if days > EXPIRY_WARNING_DAYS {
        return;
    }
    let on = format_date(added + TOKEN_DAYS);
    out.push(NeedsYou {
        key: "token:sigrid".into(),
        kind: NeedKind::TokenExpiry,
        title: if days < 0 {
            format!("Your Sigrid token expired on {on}")
        } else {
            format!("Your Sigrid token expires on {on}")
        },
        detail: Some(
            "Make a new one in Sigrid's user settings and paste it in Settings › Connectors."
                .into(),
        ),
        ticket: None,
        since: None,
        until: Some(format!("{on}T00:00:00.000Z")),
        link: "/settings/connectors/sigrid".into(),
        action: None,
        scheduled: false,
    });
}

/// Settings › Claude accounts.
pub const CLAUDE_ACCOUNTS_PAGE: &str = "/settings/claude-accounts";

fn gates(conn: &Connection, out: &mut Vec<NeedsYou>) -> rusqlite::Result<()> {
    let waiting: Vec<(String, String, String, bool)> = {
        let mut stmt = conn.prepare(
            "SELECT s.pipeline_run_id, s.step_id, COALESCE(s.waiting_since, r.created_at),
                    s.status = 'review'
             FROM pipeline_steps s JOIN pipeline_runs r ON r.id = s.pipeline_run_id
             WHERE ((s.status = 'waiting' AND s.continued_at IS NULL) OR s.status = 'review')
               AND r.status IN ('running', 'waiting')",
        )?;
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<rusqlite::Result<_>>()?
    };
    let mut runs = HashMap::new();
    for (run_id, step_id, since, review) in waiting {
        if !runs.contains_key(&run_id) {
            let run = crate::pipelines::get_run(conn, &run_id)?;
            runs.insert(run_id.clone(), run);
        }
        let Some(Some(run)) = runs.get(&run_id) else {
            continue;
        };
        let inputs = run.inputs.values().cloned().collect::<Vec<_>>().join(" ");
        out.push(NeedsYou {
            key: format!("gate:{run_id}:{step_id}"),
            kind: NeedKind::Gate,
            title: if review {
                format!("{} waits for your review", run.def.name)
            } else {
                format!("{} waits for Continue", run.def.name)
            },
            detail: Some(format!("Step {step_id}")),
            ticket: crate::outputs::ticket_key(&inputs),
            since: Some(since),
            until: None,
            link: format!("/pipelines/runs/{run_id}"),
            action: None,
            scheduled: run.schedule_id.is_some(),
        });
    }
    Ok(())
}

/// What orchestrator steps' orchestrations wait for: each opens its
/// pipeline run's page.
fn orchestration_requests(conn: &Connection, out: &mut Vec<NeedsYou>) -> rusqlite::Result<()> {
    let waiting: Vec<(String, u32, String)> = {
        let mut stmt = conn.prepare(
            "SELECT i.orchestration_id, i.position, COALESCE(i.waiting_since, o.created_at)
             FROM orchestration_items i JOIN orchestrations o ON o.id = i.orchestration_id
             WHERE i.status IN ('approval', 'question', 'cap')
               AND o.status IN ('running', 'waiting')
               AND o.pipeline_run_id IS NOT NULL",
        )?;
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?
    };
    let mut found = HashMap::new();
    for (id, position, since) in waiting {
        if !found.contains_key(&id) {
            let o = crate::orchestrations::get(conn, &id)?;
            found.insert(id.clone(), o);
        }
        let Some(Some(o)) = found.get(&id) else {
            continue;
        };
        let Some(item) = o.items.iter().find(|i| i.position == position) else {
            continue;
        };
        use crate::orchestrations::ItemStatus;
        let tool = item
            .tool
            .as_deref()
            .map(|t| t.rsplit('/').next().unwrap_or(t).to_string())
            .unwrap_or_else(|| "a run".into());
        let (kind, title, waits) = match item.status {
            ItemStatus::Approval => (
                NeedKind::Approval,
                format!("{} asks to run {tool}", o.agent_id),
                "Waits for Approve",
            ),
            ItemStatus::Question => (
                NeedKind::Question,
                format!(
                    "{} asks: {}",
                    o.agent_id,
                    shorten(item.question.as_deref().unwrap_or("a question"))
                ),
                "Waits for an answer",
            ),
            _ => (
                NeedKind::Cap,
                format!("{} reached its caps", o.agent_id),
                "Waits for Allow more",
            ),
        };
        let ticket = inputs_text(&o.inputs);
        let ticket = crate::outputs::ticket_key(&ticket)
            .or_else(|| item.inputs.as_ref().and_then(first_ticket));
        let detail = match kind {
            NeedKind::Cap => format!("{tool} · {waits} · round {}", item.round),
            _ => format!("{waits} · round {}", item.round),
        };
        out.push(NeedsYou {
            key: format!("orchestration:{id}:{position}"),
            kind,
            title,
            detail: Some(detail),
            ticket,
            since: Some(since),
            until: None,
            link: format!(
                "/pipelines/runs/{}",
                o.pipeline_run_id.as_deref().unwrap_or_default()
            ),
            action: None,
            scheduled: false,
        });
    }
    Ok(())
}

fn ids(conn: &Connection, sql: &str, recent: &str) -> rusqlite::Result<Vec<String>> {
    let mut stmt = conn.prepare(sql)?;
    stmt.query_map([recent], |r| r.get(0))?.collect()
}

/// A runner agent's run: `DevSpace __agent …`.
const AGENT_RUN: &str = "json_extract(argv_json, '$[1]') = '__agent'";

fn failed_runs(conn: &Connection, recent: &str, out: &mut Vec<NeedsYou>) -> rusqlite::Result<()> {
    let ids = ids(
        conn,
        "SELECT id FROM runs WHERE status IN ('failed', 'lost') AND seen_at IS NULL AND ended_at >= ?1",
        recent,
    )?;
    for id in ids {
        let Some(run) = runs::get(conn, &id)? else {
            continue;
        };
        let lost = run.status == RunStatus::Lost;
        let scheduled = run.trigger == Trigger::Schedule;
        let mut detail = Vec::new();
        if scheduled {
            detail.push("Scheduled".to_string());
        }
        if let Some(client) = &run.client {
            detail.push(client.clone());
        }
        match (lost, run.exit_code) {
            (true, _) => detail.push("DevSpace lost track of it".into()),
            (false, Some(code)) => detail.push(format!("exit code {code}")),
            (false, None) => {}
        }
        out.push(NeedsYou {
            key: format!("run:{id}"),
            kind: if lost {
                NeedKind::Lost
            } else {
                NeedKind::Failed
            },
            title: format!(
                "{} {}",
                run.tool_name,
                if lost { "was lost" } else { "failed" }
            ),
            detail: (!detail.is_empty()).then(|| detail.join(" · ")),
            ticket: first_ticket(&run.inputs),
            since: run.ended_at.clone(),
            until: None,
            link: format!("/runs/{id}"),
            action: None,
            scheduled,
        });
    }
    Ok(())
}

fn refusals(
    conn: &Connection,
    runs_dir: &Path,
    recent: &str,
    out: &mut Vec<NeedsYou>,
) -> rusqlite::Result<()> {
    let rows: Vec<(String, String)> = {
        let mut stmt = conn.prepare(&format!(
            "SELECT id, log_path FROM runs
             WHERE status NOT IN ('queued', 'running') AND refusals_seen_at IS NULL
               AND ended_at >= ?1 AND {AGENT_RUN}"
        ))?;
        stmt.query_map([recent], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?
    };
    for (id, log_path) in rows {
        let Some(dir) = Path::new(&log_path)
            .parent()
            .filter(|d| d.starts_with(runs_dir))
        else {
            continue;
        };
        let count = refusal_count(dir);
        if count == 0 {
            continue;
        }
        let Some(run) = runs::get(conn, &id)? else {
            continue;
        };
        out.push(NeedsYou {
            key: format!("refusals:{id}"),
            kind: NeedKind::Refusals,
            title: format!(
                "{} was refused {count} call{}",
                run.tool_name,
                if count == 1 { "" } else { "s" }
            ),
            detail: run.client.clone(),
            ticket: first_ticket(&run.inputs),
            since: run.ended_at.clone(),
            until: None,
            link: format!("/runs/{id}?tab=refused"),
            action: None,
            scheduled: run.trigger == Trigger::Schedule,
        });
    }
    Ok(())
}

/// How many calls a run's `refusals.json` lists, cached by the file's size
/// and time, since the menu bar asks every two seconds.
fn refusal_count(run_dir: &Path) -> usize {
    type Stamp = (u64, Option<SystemTime>);
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, (Stamp, usize)>>> = OnceLock::new();
    let path = run_dir.join(crate::agents::run::RUN_REFUSALS);
    let meta = match std::fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_file() => meta,
        _ => return 0,
    };
    let stamp = (meta.len(), meta.modified().ok());
    let cache = CACHE.get_or_init(Default::default);
    if let Some((s, n)) = cache
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&path)
        && *s == stamp
    {
        return *n;
    }
    let n = crate::agents::allow::read_kept(run_dir).map_or(0, |v| v.len());
    cache
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(path, (stamp, n));
    n
}

fn incomplete_reports(
    conn: &Connection,
    recent: &str,
    out: &mut Vec<NeedsYou>,
) -> rusqlite::Result<()> {
    let ids = ids(
        conn,
        &format!(
            "SELECT id FROM runs WHERE status = 'succeeded' AND seen_at IS NULL
               AND ended_at >= ?1 AND {AGENT_RUN}"
        ),
        recent,
    )?;
    for id in ids {
        let Some(run) = runs::get(conn, &id)? else {
            continue;
        };
        let Some(status) = run
            .report_status
            .as_deref()
            .filter(|s| runs::is_incomplete(s))
        else {
            continue;
        };
        out.push(NeedsYou {
            key: format!("report:{id}"),
            kind: NeedKind::Incomplete,
            title: format!(
                "{} succeeded, but its report says incomplete",
                run.tool_name
            ),
            detail: Some(shorten(status)),
            ticket: first_ticket(&run.inputs),
            since: run.ended_at.clone(),
            until: None,
            link: format!("/runs/{id}"),
            action: None,
            scheduled: run.trigger == Trigger::Schedule,
        });
    }
    Ok(())
}

// ---- The rest of Home ----

pub fn summary(conn: &Connection, ctx: &Context) -> rusqlite::Result<HomeSummary> {
    let needs_you = needs_you(conn, ctx.runs_dir, ctx.now)?;
    let (active, running, queued) = active(conn)?;
    let limits = slots::limits(conn);
    Ok(HomeSummary {
        needs_you,
        active,
        running,
        queued,
        accounts: accounts(conn, ctx.now, &store_for(ctx.runs_dir))?,
        per_account_limit: limits.per_account,
        coming_up: coming_up(conn, ctx)?,
        week: week(conn, week_start(ctx.now))?,
        setup: setup(conn, ctx.projects)?,
    })
}

fn active(conn: &Connection) -> rusqlite::Result<(Vec<ActiveRun>, u32, u32)> {
    let filter = RunFilter {
        statuses: vec![RunStatus::Queued, RunStatus::Running],
        ..Default::default()
    };
    let mut all = runs::list(conn, &filter, 500)?;
    // Oldest first: the order queued runs start in.
    all.reverse();
    let reasons: HashMap<String, String> = slots::queue(conn)?
        .queued
        .into_iter()
        .map(|q| (q.run_id, q.reason))
        .collect();
    let running = all
        .iter()
        .filter(|r| r.status == RunStatus::Running)
        .count();
    let queued = all.len() - running;
    let to_row = |r: &runs::Run| ActiveRun {
        run_id: r.id.clone(),
        tool_name: r.tool_name.clone(),
        status: r.status,
        ticket: first_ticket(&r.inputs),
        client: r.client.clone(),
        account: slots::slot_of(conn, &r.id),
        created_at: r.created_at.clone(),
        started_at: r.started_at.clone(),
        reason: reasons.get(&r.id).cloned(),
    };
    let mut rows: Vec<ActiveRun> = all
        .iter()
        .filter(|r| r.status == RunStatus::Running)
        .take(ACTIVE_SHOWN)
        .map(to_row)
        .collect();
    let room = ACTIVE_SHOWN.saturating_sub(rows.len()).max(2);
    rows.extend(
        all.iter()
            .filter(|r| r.status == RunStatus::Queued)
            .take(room)
            .map(to_row),
    );
    Ok((rows, running as u32, queued as u32))
}

fn accounts(
    conn: &Connection,
    now: i64,
    store: &crate::clients::Store,
) -> rusqlite::Result<Vec<AccountState>> {
    let mut map: BTreeMap<String, AccountState> = BTreeMap::new();
    fn entry<'m>(map: &'m mut BTreeMap<String, AccountState>, name: &str) -> &'m mut AccountState {
        map.entry(name.to_string()).or_insert_with(|| AccountState {
            name: name.to_string(),
            running: 0,
            queued: 0,
            paused_until: None,
            devspace: false,
            model: None,
            effort: None,
            expires_on: None,
        })
    }
    // DevSpace's own accounts, idle or not, under their own spelling.
    let own = store.accounts().unwrap_or_default();
    let canon = |name: &str| {
        own.iter()
            .find(|a| a.name.eq_ignore_ascii_case(name))
            .map_or_else(|| name.to_string(), |a| a.name.clone())
    };
    for account in own.clone() {
        let a = entry(&mut map, &account.name);
        a.devspace = true;
        a.expires_on = account.expires_on();
        a.model = account
            .model
            .as_deref()
            .map(crate::clients::accounts::model_label);
        a.effort = account.effort;
    }
    // Accounts used lately, so the card shows them while idle.
    let used: Vec<String> = {
        let mut stmt = conn.prepare(
            "SELECT DISTINCT slot FROM runs WHERE slot IS NOT NULL AND created_at >= ?1",
        )?;
        stmt.query_map([iso(now - RECENT_DAYS * 86_400)], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?
    };
    for name in &used {
        entry(&mut map, &canon(name));
    }
    let counts: Vec<(String, String, u32)> = {
        let mut stmt = conn.prepare(
            "SELECT slot, status, COUNT(*) FROM runs
             WHERE slot IS NOT NULL AND status IN ('queued', 'running') GROUP BY slot, status",
        )?;
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?
    };
    for (slot, status, n) in counts {
        let a = entry(&mut map, &canon(&slot));
        if status == "running" {
            a.running += n;
        } else {
            a.queued += n;
        }
    }
    let now_iso = iso(now);
    for (account, until) in slots::pauses(conn) {
        if until > now_iso {
            entry(&mut map, &canon(&account)).paused_until = Some(until);
        }
    }
    // Runs with no account use Claude Code's own login (`default`). Beside
    // DevSpace's accounts it's shown only while it has runs or is paused, so
    // an idle one doesn't read as another account.
    if !own.is_empty() {
        map.retain(|name, a| {
            name != slots::DEFAULT_ACCOUNT
                || a.running > 0
                || a.queued > 0
                || a.paused_until.is_some()
        });
    }
    Ok(map.into_values().collect())
}

/// The tool's name and the client its inputs name, from the scanned
/// projects, else from its latest run.
fn tool_and_client(
    conn: &Connection,
    projects: &[Project],
    project_id: &str,
    tool_id: &str,
    inputs: &RunInputs,
) -> (String, Option<String>) {
    let tool = projects
        .iter()
        .find(|p| p.id == project_id)
        .and_then(|p| p.manifest.as_ref())
        .and_then(|m| m.tools.iter().find(|t| t.id == tool_id));
    let Some(tool) = tool else {
        let name = conn
            .query_row(
                "SELECT tool_name FROM runs WHERE project_id = ?1 AND tool_id = ?2
                 ORDER BY created_at DESC LIMIT 1",
                params![project_id, tool_id],
                |r| r.get::<_, String>(0),
            )
            .unwrap_or_else(|_| tool_id.to_string());
        return (name, None);
    };
    let client = tool
        .params
        .iter()
        .find(|p| p.kind == ParamType::Client)
        .and_then(|p| inputs.params.get(&p.name))
        .and_then(|v| match v {
            InputValue::Text(t) if !t.trim().is_empty() => Some(t.trim().to_string()),
            _ => None,
        });
    (tool.name.clone(), client)
}

fn coming_up(conn: &Connection, ctx: &Context) -> rusqlite::Result<Vec<ComingUp>> {
    let mut out = Vec::new();
    for s in schedule::list(conn, None)?
        .into_iter()
        .filter(|s| s.enabled)
    {
        let (at, every_minutes) = match &s.shape {
            Shape::EveryMinutes { minutes } => (None, Some(*minutes)),
            shape => match next_today(shape, ctx.now) {
                Some(t) => (Some(iso(t)), None),
                None => continue,
            },
        };
        let (tool_name, client) = match &s.pipeline {
            // A pipeline's schedule: the pipeline's name, and its client
            // input if it has one.
            Some(t) => (
                crate::pipelines::start::pipeline(ctx.projects, &t.id)
                    .map(|p| p.def.name)
                    .unwrap_or_else(|_| t.id.clone()),
                t.inputs
                    .get("client")
                    .map(|c| c.trim().to_string())
                    .filter(|c| !c.is_empty()),
            ),
            None => tool_and_client(conn, ctx.projects, &s.project_id, &s.tool_id, &s.inputs),
        };
        out.push(ComingUp {
            schedule_id: s.id,
            project_id: s.project_id,
            tool_id: s.tool_id,
            tool_name,
            name: s.name.filter(|n| !n.trim().is_empty()),
            client,
            at,
            every_minutes,
        });
    }
    // By time; "every N minutes" after the rest.
    out.sort_by(|a, b| {
        a.at.is_none()
            .cmp(&b.at.is_none())
            .then_with(|| a.at.cmp(&b.at))
            .then_with(|| a.tool_name.cmp(&b.tool_name))
    });
    Ok(out)
}

fn week(conn: &Connection, since: i64) -> rusqlite::Result<WeekSummary> {
    let since = iso(since);
    let rows: Vec<(String, String)> = {
        let mut stmt =
            conn.prepare("SELECT status, inputs_json FROM runs WHERE created_at >= ?1")?;
        stmt.query_map([&since], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?
    };
    let count = |statuses: &[&str]| {
        rows.iter()
            .filter(|(s, _)| statuses.contains(&s.as_str()))
            .count() as u32
    };
    let succeeded = count(&["succeeded"]);
    let failed = count(&["failed", "lost"]);
    let tickets: BTreeSet<String> = rows
        .iter()
        .flat_map(|(_, inputs)| crate::outputs::ticket_keys(inputs))
        .collect();
    Ok(WeekSummary {
        since,
        runs: rows.len() as u32,
        succeeded,
        failed,
        success_share: (succeeded + failed > 0)
            .then(|| f64::from(succeeded) / f64::from(succeeded + failed)),
        spend_usd: 0.0,
        sessions: 0,
        tickets: tickets.into_iter().collect(),
    })
}

/// What agent sessions that started at or after `since` cost, and how many
/// there were. Sessions without a reported cost count but add nothing, as in
/// Spend.
pub fn spend_since<'a>(
    sessions: impl IntoIterator<Item = &'a AgentSession>,
    since: i64,
) -> (f64, u32) {
    let mut cost = 0.0;
    let mut n = 0;
    for s in sessions {
        let started = s.started_at.as_deref().and_then(runs::iso_seconds);
        if started.is_some_and(|t| t >= since) {
            cost += s.cost_usd.unwrap_or(0.0);
            n += 1;
        }
    }
    (cost, n)
}

fn setup(conn: &Connection, projects: &[Project]) -> rusqlite::Result<HomeSetup> {
    let workspaces: u32 = conn.query_row("SELECT COUNT(*) FROM workspaces", [], |r| r.get(0))?;
    let runs: u32 = conn.query_row("SELECT COUNT(*) FROM runs", [], |r| r.get(0))?;
    let ok = projects.iter().filter(|p| p.errors.is_empty());
    Ok(HomeSetup {
        workspaces,
        projects: projects.len() as u32,
        projects_with_errors: projects.iter().filter(|p| !p.errors.is_empty()).count() as u32,
        tools: ok
            .filter_map(|p| p.manifest.as_ref())
            .map(|m| m.tools.len() as u32)
            .sum(),
        runs,
    })
}

// ---- Helpers ----

fn inputs_text(inputs: &RunInputs) -> String {
    serde_json::to_string(inputs).unwrap_or_default()
}

fn first_ticket(inputs: &RunInputs) -> Option<String> {
    crate::outputs::ticket_key(&inputs_text(inputs))
}

fn shorten(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match text.char_indices().nth(SHORT) {
        Some((i, _)) => format!("{}…", &text[..i]),
        None => text,
    }
}

// ---- Local time ----

fn local_tm(secs: i64) -> libc::tm {
    let t = secs as libc::time_t;
    // SAFETY: localtime_r writes only into the struct we pass.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&t, &mut tm) };
    tm
}

/// Seconds since 1970 for a local date and time; out-of-range fields roll
/// over (hour 24 is the next day), and daylight saving is worked out.
fn local_secs(tm: &libc::tm) -> i64 {
    let mut tm = *tm;
    tm.tm_isdst = -1;
    // SAFETY: mktime reads and normalises only the struct we pass.
    unsafe { libc::mktime(&mut tm) as i64 }
}

/// Monday 00:00 of `now`'s week, local time, as Spend counts weeks.
pub fn week_start(now: i64) -> i64 {
    let mut tm = local_tm(now);
    tm.tm_mday -= (tm.tm_wday + 6) % 7;
    tm.tm_hour = 0;
    tm.tm_min = 0;
    tm.tm_sec = 0;
    local_secs(&tm)
}

/// When a calendar schedule fires next, if that's later today (local time).
/// launchd fires `StartCalendarInterval` at these local times.
fn next_today(shape: &Shape, now: i64) -> Option<i64> {
    let today = local_tm(now);
    let at = |hour: i32, minute: i32| {
        let mut tm = today;
        tm.tm_hour = hour;
        tm.tm_min = minute;
        tm.tm_sec = 0;
        local_secs(&tm)
    };
    let on_day = |days: &[i32], hour: u8, minute: u8| {
        days.contains(&today.tm_wday)
            .then(|| at(i32::from(hour), i32::from(minute)))
    };
    let next = match shape {
        Shape::EveryMinutes { .. } => None,
        Shape::Hourly { minute } => {
            let this = at(today.tm_hour, i32::from(*minute));
            Some(if this > now {
                this
            } else {
                at(today.tm_hour + 1, i32::from(*minute))
            })
        }
        Shape::Daily { hour, minute } => on_day(&[0, 1, 2, 3, 4, 5, 6], *hour, *minute),
        Shape::Weekdays { hour, minute } => on_day(&[1, 2, 3, 4, 5], *hour, *minute),
        Shape::Days { days, hour, minute } => {
            let days: Vec<i32> = days.iter().map(|d| i32::from(*d)).collect();
            on_day(&days, *hour, *minute)
        }
    }?;
    let same_day = {
        let t = local_tm(next);
        (t.tm_year, t.tm_yday) == (today.tm_year, today.tm_yday)
    };
    (next > now && same_day).then_some(next)
}

#[cfg(test)]
mod tests;
