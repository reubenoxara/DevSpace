//! How many agent runs go at once. A run of an agent tool (a hand-written
//! agent or a runner agent) is given a slot: the Claude account it uses. Its
//! runner waits as `queued` until the run is among the first that fit the
//! limits (most agent runs at once, most per account), in the order they
//! were started, and while its account isn't paused after a rate-limit
//! rejection. Scripts never wait.
//!
//! Every waiting runner works out the same order from the database, so two
//! deciding at once agree on who goes.
//!
//! With fail-over on (`claudeFailover`), a queued runner agent run whose
//! account is paused moves to another of DevSpace's Claude accounts that has
//! room ([`fail_over`]). A run that has started is never moved.

use std::collections::BTreeMap;

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use specta::Type;

const LIMITS_KEY: &str = "runLimits";
/// Written into a run's folder by agent mode when the account was rate limited.
pub const RATE_LIMIT_FILE: &str = "rate-limit.json";
const PAUSES_KEY: &str = "rateLimitPauses";
/// The fail-over setting: whether queued runs move off a paused account.
const FAILOVER_KEY: &str = "claudeFailover";
/// The slot of an agent run whose account isn't named anywhere.
pub const DEFAULT_ACCOUNT: &str = "default";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RunLimits {
    /// Most agent runs at once; 0 for no limit.
    pub agents: u32,
    /// Most agent runs at once on one Claude account; 0 for no limit.
    pub per_account: u32,
}

impl Default for RunLimits {
    fn default() -> Self {
        Self {
            agents: 3,
            per_account: 2,
        }
    }
}

pub fn limits(conn: &Connection) -> RunLimits {
    crate::settings::get(conn, LIMITS_KEY)
        .ok()
        .flatten()
        .unwrap_or_default()
}

pub fn set_limits(conn: &Connection, limits: &RunLimits) -> rusqlite::Result<()> {
    crate::settings::set(conn, LIMITS_KEY, limits)
}

/// Whether a queued runner agent run on a paused account moves to another
/// of DevSpace's accounts. Off unless the user turned it on.
pub fn failover_enabled(conn: &Connection) -> bool {
    crate::settings::get(conn, FAILOVER_KEY)
        .ok()
        .flatten()
        .unwrap_or(false)
}

pub fn set_failover(conn: &Connection, on: bool) -> rusqlite::Result<()> {
    crate::settings::set(conn, FAILOVER_KEY, &on)
}

/// Accounts paused after a rate-limit rejection, with when they reset (ISO).
pub fn pauses(conn: &Connection) -> BTreeMap<String, String> {
    crate::settings::get(conn, PAUSES_KEY)
        .ok()
        .flatten()
        .unwrap_or_default()
}

/// Pauses an account until `resets_at` (Unix seconds).
pub fn pause(conn: &Connection, account: &str, resets_at: i64) -> rusqlite::Result<()> {
    let mut all = pauses(conn);
    all.insert(
        account.to_string(),
        crate::agents::connect::iso_utc(resets_at),
    );
    crate::settings::set(conn, PAUSES_KEY, &all)
}

/// Lifts a pause before its time.
pub fn resume(conn: &Connection, account: &str) -> rusqlite::Result<()> {
    let mut all = pauses(conn);
    all.remove(account);
    crate::settings::set(conn, PAUSES_KEY, &all)
}

/// The slot of a run of `tool`: for agents, the Claude account named by
/// its `CLAUDE_ACCOUNT` input, else by a runner agent's `agent.json`, else
/// by the client's settings, else (runner agents) DevSpace's default
/// account, else `default`; scripts get none and never wait.
/// Agent mode picks its account in the same order.
pub fn account_for(
    project: &crate::manifest::Project,
    manifest: &crate::manifest::types::Manifest,
    tool: &crate::manifest::types::Tool,
    inputs: &crate::manifest::command::RunInputs,
    client: Option<&str>,
) -> Option<String> {
    use crate::manifest::command::InputValue;
    if tool.kind != crate::manifest::types::ToolKind::Agent {
        return None;
    }
    let named = inputs.env.get("CLAUDE_ACCOUNT").and_then(|v| match v {
        InputValue::Text(t) if !t.trim().is_empty() => Some(t.trim().to_string()),
        _ => None,
    });
    let from_agent = || {
        use crate::manifest::types::CommandPart;
        let (Some(CommandPart::Arg(mode)), Some(CommandPart::Arg(id))) =
            (tool.command.get(1), tool.command.get(2))
        else {
            return None;
        };
        if mode != crate::agents::AGENT_ARG {
            return None;
        }
        let (found, _) = crate::agents::find(
            std::path::Path::new(&project.dir),
            manifest.agents.as_deref()?,
        );
        found
            .into_iter()
            .find(|a| &a.id == id)?
            .def
            .account
            .filter(|a| !a.trim().is_empty())
    };
    let from_client = || {
        let client = client?;
        crate::agents::run::Client::load(manifest, std::path::Path::new(&project.dir), client)
            .ok()?
            .account
    };
    // As agent mode chooses it: the run's, the agent's, the client's, else
    // DevSpace's default account, else Claude Code's own login.
    // Only runner agents use DevSpace's default; hand-written ones log in
    // their own way.
    let runner_agent = matches!(
        tool.command.get(1),
        Some(crate::manifest::types::CommandPart::Arg(mode)) if mode == crate::agents::AGENT_ARG
    );
    let from_default = || {
        runner_agent
            .then(|| crate::clients::Store::user().default_account())
            .flatten()
            .map(|a| a.name)
    };
    Some(
        named
            .or_else(from_agent)
            .or_else(from_client)
            .filter(|a| !a.eq_ignore_ascii_case(DEFAULT_ACCOUNT))
            .or_else(from_default)
            .unwrap_or_else(|| DEFAULT_ACCOUNT.to_string()),
    )
}

pub fn slot_of(conn: &Connection, run_id: &str) -> Option<String> {
    conn.query_row("SELECT slot FROM runs WHERE id = ?1", [run_id], |r| {
        r.get(0)
    })
    .ok()
    .flatten()
}

/// After a run ends: pauses its account if agent mode found it rate limited.
pub fn after_run(conn: &Connection, run_id: &str, run_dir: &std::path::Path) {
    let Some(account) = slot_of(conn, run_id) else {
        return;
    };
    let resets = std::fs::read_to_string(run_dir.join(RATE_LIMIT_FILE))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v["resetsAt"].as_i64());
    if let Some(resets) = resets {
        let _ = pause(conn, &account, resets);
    }
}

pub fn set_slot(conn: &Connection, run_id: &str, slot: &str) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE runs SET slot = ?2 WHERE id = ?1",
        params![run_id, slot],
    )?;
    Ok(())
}

/// Whether a queued run may start, and if not, why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Decision {
    Go,
    /// The most agent runs at once are going.
    Full {
        limit: u32,
    },
    /// The most runs on this account are going.
    AccountFull {
        account: String,
        limit: u32,
    },
    /// The account hit its rate limit; it resets then (ISO).
    Paused {
        account: String,
        until: String,
    },
    /// Earlier runs are waiting first.
    Behind {
        ahead: u32,
    },
    /// Another run holds one of its concurrency keys (`runs::concurrency`).
    Held {
        key: String,
        by: String,
    },
}

impl Decision {
    pub fn describe(&self) -> String {
        match self {
            Self::Go => "Starting.".into(),
            Self::Full { limit } => format!(
                "Waiting: {limit} agent run{} going, the most at once (Settings).",
                if *limit == 1 { " is" } else { "s are" }
            ),
            Self::AccountFull { account, limit } => format!(
                "Waiting: {limit} run{} on the {account} account, the most at once (Settings).",
                if *limit == 1 { " is" } else { "s are" }
            ),
            Self::Paused { account, until } => {
                format!("Paused: the {account} account hit its rate limit; it resets at {until}.")
            }
            Self::Behind { ahead } => format!(
                "Waiting behind {ahead} earlier run{}.",
                if *ahead == 1 { "" } else { "s" }
            ),
            Self::Held { key, by } => {
                format!("Waiting: {by} is working on {key}, so this waits until it ends.")
            }
        }
    }
}

struct Slotted {
    id: String,
    account: String,
    running: bool,
}

fn slotted(conn: &Connection) -> rusqlite::Result<Vec<Slotted>> {
    let mut stmt = conn.prepare(
        "SELECT id, slot, status FROM runs
         WHERE slot IS NOT NULL AND status IN ('queued', 'running')
         ORDER BY created_at, id",
    )?;
    stmt.query_map([], |r| {
        Ok(Slotted {
            id: r.get(0)?,
            account: r.get(1)?,
            running: r.get::<_, String>(2)? == "running",
        })
    })?
    .collect()
}

/// Every queued agent run's decision, in the order they'd start. `now` is
/// ISO, compared with pause times.
pub fn decide_all(conn: &Connection, now: &str) -> rusqlite::Result<Vec<(String, Decision)>> {
    let limits = limits(conn);
    let pauses: BTreeMap<String, String> = pauses(conn)
        .into_iter()
        .filter(|(_, until)| until.as_str() > now)
        .collect();
    let runs = slotted(conn)?;
    let mut going = runs.iter().filter(|r| r.running).count() as u32;
    let mut per: BTreeMap<&str, u32> = BTreeMap::new();
    for r in runs.iter().filter(|r| r.running) {
        *per.entry(&r.account).or_default() += 1;
    }
    let mut out = Vec::new();
    let mut ahead = 0;
    for r in runs.iter().filter(|r| !r.running) {
        // Held by a concurrency key: it takes no slot, and runs after it
        // may go first.
        if let Some((key, by)) = super::concurrency::held(conn, &r.id)? {
            out.push((r.id.clone(), Decision::Held { key, by }));
            continue;
        }
        let decision = if let Some(until) = pauses.get(&r.account) {
            Decision::Paused {
                account: r.account.clone(),
                until: until.clone(),
            }
        } else if limits.agents > 0 && going >= limits.agents {
            if ahead > 0 {
                Decision::Behind { ahead }
            } else {
                Decision::Full {
                    limit: limits.agents,
                }
            }
        } else if limits.per_account > 0
            && per.get(r.account.as_str()).copied().unwrap_or(0) >= limits.per_account
        {
            Decision::AccountFull {
                account: r.account.clone(),
                limit: limits.per_account,
            }
        } else {
            going += 1;
            *per.entry(&r.account).or_default() += 1;
            Decision::Go
        };
        if decision != Decision::Go {
            ahead += 1;
        }
        out.push((r.id.clone(), decision));
    }
    Ok(out)
}

/// One queued run's decision. A run without a slot goes unless another run
/// holds one of its concurrency keys.
pub fn decide(conn: &Connection, run_id: &str, now: &str) -> rusqlite::Result<Decision> {
    if let Some((key, by)) = super::concurrency::held(conn, run_id)? {
        return Ok(Decision::Held { key, by });
    }
    Ok(decide_all(conn, now)?
        .into_iter()
        .find(|(id, _)| id == run_id)
        .map_or(Decision::Go, |(_, d)| d))
}

/// The time now, as the database writes it.
pub fn now(conn: &Connection) -> rusqlite::Result<String> {
    conn.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%fZ', 'now')", [], |r| {
        r.get(0)
    })
}

/// A queued run fail-over moved to another account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moved {
    pub from: String,
    pub to: String,
    /// When the old account's pause ends (ISO).
    pub until: String,
}

impl Moved {
    /// The line the run's output says it with.
    pub fn describe(&self) -> String {
        format!(
            "The {} account hit its rate limit (resets at {}); moved to {}.",
            self.from, self.until, self.to
        )
    }
}

/// Moves a queued runner agent run off its paused account, when fail-over
/// is on and its slot is one of DevSpace's accounts: to another of them that
/// has a token, is open to fail-over (`FAILOVER=1`), isn't paused and is
/// under the per-account limit, fewest running first, then by name. Its
/// slot changes; the runner then starts agent mode on that account. `None`
/// when it stays: a script, a run that has started, an account that isn't
/// paused or isn't DevSpace's, or nowhere to go.
pub fn fail_over(
    conn: &Connection,
    run_id: &str,
    store: &crate::clients::Store,
    now: &str,
) -> rusqlite::Result<Option<Moved>> {
    if !failover_enabled(conn) {
        return Ok(None);
    }
    let row: Option<(String, String, Option<String>)> = conn
        .query_row(
            "SELECT status, argv_json, slot FROM runs WHERE id = ?1",
            [run_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((status, argv, Some(slot))) = row else {
        return Ok(None);
    };
    let argv: Vec<String> = serde_json::from_str(&argv).unwrap_or_default();
    if status != "queued" || argv.get(1).map(String::as_str) != Some(crate::agents::AGENT_ARG) {
        return Ok(None);
    }
    let Decision::Paused { account, until } = decide(conn, run_id, now)? else {
        return Ok(None);
    };
    let accounts = store.accounts().unwrap_or_default();
    if !accounts.iter().any(|a| a.name.eq_ignore_ascii_case(&slot)) {
        return Ok(None);
    }
    let paused: Vec<String> = pauses(conn)
        .into_iter()
        .filter(|(_, until)| until.as_str() > now)
        .map(|(a, _)| a)
        .collect();
    let limit = limits(conn).per_account;
    let running = |name: &str| -> u32 {
        slotted(conn)
            .unwrap_or_default()
            .iter()
            .filter(|r| r.running && r.account.eq_ignore_ascii_case(name))
            .count() as u32
    };
    let mut open: Vec<(u32, String)> = accounts
        .iter()
        .filter(|a| a.failover && a.token.is_some())
        .filter(|a| !a.name.eq_ignore_ascii_case(&slot))
        .filter(|a| !paused.iter().any(|p| p.eq_ignore_ascii_case(&a.name)))
        .map(|a| (running(&a.name), a.name.clone()))
        .filter(|(n, _)| limit == 0 || *n < limit)
        .collect();
    open.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase()))
    });
    let Some((_, to)) = open.into_iter().next() else {
        return Ok(None);
    };
    set_slot(conn, run_id, &to)?;
    Ok(Some(Moved {
        from: account,
        to,
        until,
    }))
}

/// What a queued run waits for, on the Runs page.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct QueuedRun {
    pub run_id: String,
    pub tool_name: String,
    pub account: String,
    pub created_at: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Queue {
    pub limits: RunLimits,
    /// Agent runs going now.
    pub running: u32,
    pub queued: Vec<QueuedRun>,
    /// Accounts paused after a rate-limit rejection, with when they reset.
    pub paused: BTreeMap<String, String>,
}

pub fn queue(conn: &Connection) -> rusqlite::Result<Queue> {
    let now = now(conn)?;
    let decisions = decide_all(conn, &now)?;
    let mut queued = Vec::new();
    for (id, d) in decisions {
        let (tool_name, account, created_at): (String, String, String) = conn.query_row(
            "SELECT tool_name, slot, created_at FROM runs WHERE id = ?1",
            [&id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        queued.push(QueuedRun {
            run_id: id,
            tool_name,
            account,
            created_at,
            reason: d.describe(),
        });
    }
    Ok(Queue {
        limits: limits(conn),
        running: slotted(conn)?.iter().filter(|r| r.running).count() as u32,
        queued,
        paused: pauses(conn)
            .into_iter()
            .filter(|(_, until)| until.as_str() > now.as_str())
            .collect(),
    })
}

/// The `resetsAt` of a rejected `rate_limit_event` line of Claude Code's
/// `stream-json`, if it is one.
pub fn rejected_until(line: &str) -> Option<i64> {
    if !line.contains("rate_limit_event") {
        return None;
    }
    let v: serde_json::Value = serde_json::from_str(line).ok()?;
    let info = v.get("rate_limit_info")?;
    (v.get("type")?.as_str()? == "rate_limit_event" && info.get("status")?.as_str()? == "rejected")
        .then(|| info.get("resetsAt")?.as_i64())
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::command::RunInputs;
    use crate::runs::{NewRun, Trigger, insert};
    use std::path::Path;

    fn add(conn: &Connection, id: &str, slot: Option<&str>) {
        insert(
            conn,
            id,
            Path::new("/tmp/x.log"),
            &NewRun {
                project_id: "p",
                tool_id: "t",
                tool_name: "Pickup",
                trigger: Trigger::Manual,
                inputs: &RunInputs::default(),
                client: None,
                argv: &[],
                env: &BTreeMap::new(),
                cwd: Path::new("/"),
                redact_files: &[],
                interactive: false,
                schedule_id: None,
            },
        )
        .unwrap();
        if let Some(s) = slot {
            set_slot(conn, id, s).unwrap();
        }
    }

    fn running(conn: &Connection, id: &str) {
        conn.execute("UPDATE runs SET status = 'running' WHERE id = ?1", [id])
            .unwrap();
    }

    #[test]
    fn starts_runs_in_order_within_the_limits() {
        let tmp = tempfile::tempdir().unwrap();
        let conn = crate::db::open(&tmp.path().join("db")).unwrap();
        set_limits(
            &conn,
            &RunLimits {
                agents: 3,
                per_account: 2,
            },
        )
        .unwrap();
        for (id, acct) in [
            ("a1", "work"),
            ("a2", "work"),
            ("a3", "work"),
            ("b1", "home"),
            ("c1", "home"),
        ] {
            add(&conn, id, Some(acct));
        }
        add(&conn, "script", None);
        let now = "2026-11-05T10:00:00.000Z";
        let d: BTreeMap<String, Decision> = decide_all(&conn, now).unwrap().into_iter().collect();
        assert_eq!(d["a1"], Decision::Go);
        assert_eq!(d["a2"], Decision::Go);
        assert_eq!(
            d["a3"],
            Decision::AccountFull {
                account: "work".into(),
                limit: 2
            }
        );
        assert_eq!(d["b1"], Decision::Go, "another account isn't held up");
        assert_eq!(d["c1"], Decision::Behind { ahead: 1 });
        assert_eq!(decide(&conn, "script", now).unwrap(), Decision::Go);

        for id in ["a1", "a2", "b1"] {
            running(&conn, id);
        }
        assert_eq!(
            decide(&conn, "a3", now).unwrap(),
            Decision::Full { limit: 3 }
        );
        conn.execute("UPDATE runs SET status = 'succeeded' WHERE id = 'a1'", [])
            .unwrap();
        assert_eq!(decide(&conn, "a3", now).unwrap(), Decision::Go);
        assert_eq!(
            decide(&conn, "c1", now).unwrap(),
            Decision::Full { limit: 3 }
        );
    }

    #[test]
    fn a_paused_account_waits_and_others_carry_on() {
        let tmp = tempfile::tempdir().unwrap();
        let conn = crate::db::open(&tmp.path().join("db")).unwrap();
        add(&conn, "w", Some("work"));
        add(&conn, "h", Some("home"));
        pause(&conn, "work", 1_762_337_000).unwrap();
        let until = pauses(&conn)["work"].clone();
        let before = "2025-01-01T00:00:00.000Z";
        assert_eq!(
            decide(&conn, "w", before).unwrap(),
            Decision::Paused {
                account: "work".into(),
                until: until.clone()
            }
        );
        assert_eq!(decide(&conn, "h", before).unwrap(), Decision::Go);
        assert_eq!(
            decide(&conn, "w", "2099-01-01T00:00:00.000Z").unwrap(),
            Decision::Go
        );
        resume(&conn, "work").unwrap();
        assert_eq!(decide(&conn, "w", before).unwrap(), Decision::Go);
    }

    fn add_agent_run(conn: &Connection, id: &str, slot: &str, argv: &[&str]) {
        let argv: Vec<String> = argv.iter().map(|a| a.to_string()).collect();
        insert(
            conn,
            id,
            Path::new("/tmp/x.log"),
            &NewRun {
                project_id: "p",
                tool_id: "t",
                tool_name: "Triage",
                trigger: Trigger::Manual,
                inputs: &RunInputs::default(),
                client: None,
                argv: &argv,
                env: &BTreeMap::new(),
                cwd: Path::new("/"),
                redact_files: &[],
                interactive: false,
                schedule_id: None,
            },
        )
        .unwrap();
        set_slot(conn, id, slot).unwrap();
    }

    const AGENT: &[&str] = &["/Applications/DevSpace.app/DevSpace", "__agent", "triage"];

    #[test]
    fn fail_over_moves_a_queued_runner_agent_run_to_a_free_account() {
        let tmp = tempfile::tempdir().unwrap();
        let conn = crate::db::open(&tmp.path().join("db")).unwrap();
        let store = crate::clients::Store::in_data_dir(tmp.path());
        for name in ["work", "a-spare", "b-spare", "c-off", "d-paused"] {
            store
                .add_account(name, "sk-ant-oat01-fixture-1234", "2026-11-06")
                .unwrap();
        }
        let v =
            |n: &str| crate::config::version(&store.dir.join(format!("claude-accounts/{n}.env")));
        store
            .save_account(
                "c-off",
                &v("c-off"),
                &crate::clients::accounts::AccountChanges {
                    failover: Some(false),
                    ..Default::default()
                },
                "2026-11-06",
            )
            .unwrap();
        set_limits(
            &conn,
            &RunLimits {
                agents: 0,
                per_account: 2,
            },
        )
        .unwrap();
        // a-spare has a run going; b-spare has none.
        add_agent_run(&conn, "busy", "a-spare", AGENT);
        running(&conn, "busy");
        add_agent_run(&conn, "q", "work", AGENT);
        let now = "2026-11-06T10:00:00.000Z";
        pause(&conn, "work", 4_102_444_800).unwrap();
        pause(&conn, "d-paused", 4_102_444_800).unwrap();

        // Off by default: the run waits for its account.
        assert!(!failover_enabled(&conn));
        assert_eq!(fail_over(&conn, "q", &store, now).unwrap(), None);
        assert_eq!(slot_of(&conn, "q").as_deref(), Some("work"));

        set_failover(&conn, true).unwrap();
        let moved = fail_over(&conn, "q", &store, now).unwrap().unwrap();
        assert_eq!(
            (moved.from.as_str(), moved.to.as_str()),
            ("work", "b-spare")
        );
        assert!(
            moved
                .describe()
                .starts_with("The work account hit its rate limit (resets at 2100-"),
            "{}",
            moved.describe()
        );
        assert!(moved.describe().ends_with("; moved to b-spare."));
        assert_eq!(slot_of(&conn, "q").as_deref(), Some("b-spare"));
        assert_eq!(decide(&conn, "q", now).unwrap(), Decision::Go);
        // Not paused any more: nothing to do.
        assert_eq!(fail_over(&conn, "q", &store, now).unwrap(), None);

        // Fewest running first: with b-spare full, a-spare (one going).
        add_agent_run(&conn, "q2", "work", AGENT);
        for id in ["b1", "b2"] {
            add_agent_run(&conn, id, "b-spare", AGENT);
            running(&conn, id);
        }
        assert_eq!(
            fail_over(&conn, "q2", &store, now).unwrap().unwrap().to,
            "a-spare"
        );

        // Nowhere to go: every open account is full or paused, so it waits.
        add_agent_run(&conn, "q3", "work", AGENT);
        add_agent_run(&conn, "a2", "a-spare", AGENT);
        conn.execute(
            "UPDATE runs SET status = 'running' WHERE id IN ('q2', 'a2')",
            [],
        )
        .unwrap();
        assert_eq!(fail_over(&conn, "q3", &store, now).unwrap(), None);
        assert_eq!(slot_of(&conn, "q3").as_deref(), Some("work"));
    }

    #[test]
    fn fail_over_leaves_scripts_started_runs_and_other_logins() {
        let tmp = tempfile::tempdir().unwrap();
        let conn = crate::db::open(&tmp.path().join("db")).unwrap();
        let store = crate::clients::Store::in_data_dir(tmp.path());
        for name in ["work", "spare"] {
            store
                .add_account(name, "sk-ant-oat01-fixture-1234", "2026-11-06")
                .unwrap();
        }
        set_failover(&conn, true).unwrap();
        let now = "2026-11-06T10:00:00.000Z";
        for account in ["work", "pickup-login"] {
            pause(&conn, account, 4_102_444_800).unwrap();
        }
        // A hand-written agent (not `__agent`).
        add_agent_run(&conn, "script", "work", &["./agent-pickup.sh", "acme"]);
        // A run that has started.
        add_agent_run(&conn, "started", "work", AGENT);
        running(&conn, "started");
        // An account that's login.sh's, not DevSpace's.
        add_agent_run(&conn, "login", "pickup-login", AGENT);
        for id in ["script", "started", "login"] {
            assert_eq!(fail_over(&conn, id, &store, now).unwrap(), None, "{id}");
        }
        assert_eq!(slot_of(&conn, "started").as_deref(), Some("work"));
        assert_eq!(slot_of(&conn, "login").as_deref(), Some("pickup-login"));
        assert_eq!(fail_over(&conn, "nope", &store, now).unwrap(), None);
    }

    #[test]
    fn reads_rate_limit_rejections() {
        assert_eq!(
            rejected_until(
                r#"{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":1762337000,"rateLimitType":"five_hour"}}"#
            ),
            Some(1_762_337_000)
        );
        assert_eq!(
            rejected_until(
                r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","resetsAt":1}}"#
            ),
            None
        );
        assert_eq!(rejected_until(r#"{"type":"assistant"}"#), None);
    }
}
