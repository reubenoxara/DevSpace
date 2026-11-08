use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, params};

use super::*;
use crate::manifest::command::{InputValue, RunInputs};
use crate::pipelines::{self, StepStatus};
use crate::runs::{NewRun, Trigger};

struct Fixture {
    _tmp: tempfile::TempDir,
    conn: Connection,
    runs_dir: PathBuf,
}

fn fixture() -> Fixture {
    let tmp = tempfile::tempdir().unwrap();
    let conn = crate::db::open(&tmp.path().join("devspace.db")).unwrap();
    let runs_dir = tmp.path().join("runs");
    std::fs::create_dir_all(&runs_dir).unwrap();
    Fixture {
        _tmp: tmp,
        conn,
        runs_dir,
    }
}

fn ticket(key: &str) -> RunInputs {
    let mut inputs = RunInputs::default();
    inputs
        .params
        .insert("ticket".into(), InputValue::Text(key.into()));
    inputs
}

struct RunSpec<'a> {
    id: &'a str,
    tool: &'a str,
    status: &'a str,
    trigger: Trigger,
    agent: bool,
    inputs: RunInputs,
    /// Minutes ago it ended (or was created, for unfinished runs).
    ago: i64,
}

impl Default for RunSpec<'_> {
    fn default() -> Self {
        Self {
            id: "r",
            tool: "Pickup",
            status: "failed",
            trigger: Trigger::Manual,
            agent: false,
            inputs: RunInputs::default(),
            ago: 10,
        }
    }
}

/// Records a run as the runner would have left it, with its folder.
fn add_run(f: &Fixture, spec: RunSpec) -> PathBuf {
    let dir = f.runs_dir.join(spec.id);
    std::fs::create_dir_all(&dir).unwrap();
    let log = dir.join("output.log");
    std::fs::write(&log, "").unwrap();
    let argv: Vec<String> = if spec.agent {
        vec![
            "/Applications/DevSpace.app/DevSpace".into(),
            "__agent".into(),
        ]
    } else {
        vec!["./run.sh".into()]
    };
    crate::runs::insert(
        &f.conn,
        spec.id,
        &log,
        &NewRun {
            project_id: "p",
            tool_id: spec.tool,
            tool_name: spec.tool,
            trigger: spec.trigger,
            inputs: &spec.inputs,
            client: Some("ACME"),
            argv: &argv,
            env: &BTreeMap::new(),
            cwd: Path::new("/"),
            redact_files: &[],
            interactive: false,
            schedule_id: None,
        },
    )
    .unwrap();
    let at = iso(now_secs() - spec.ago * 60);
    let finished = !matches!(spec.status, "queued" | "running");
    f.conn
        .execute(
            "UPDATE runs SET status = ?2, created_at = ?3, started_at = ?3,
               ended_at = CASE WHEN ?4 THEN ?3 END,
               exit_code = CASE WHEN ?2 = 'failed' THEN 1 WHEN ?2 = 'succeeded' THEN 0 END
             WHERE id = ?1",
            params![spec.id, spec.status, at, finished],
        )
        .unwrap();
    dir
}

fn kinds(list: &[NeedsYou]) -> Vec<(NeedKind, String)> {
    list.iter().map(|n| (n.kind, n.key.clone())).collect()
}

fn add_orchestration(conn: &Connection, id: &str, inputs: &RunInputs) {
    conn.execute(
        "INSERT INTO orchestrations (id, project_id, agent_id, inputs_json, status, max_spawns, max_cost,
                                     pipeline_run_id, step_id)
         VALUES (?1, 'agents', 'conductor', ?2, 'waiting', 5, 5.0, 'pr1', 'conduct')",
        params![id, serde_json::to_string(inputs).unwrap()],
    )
    .unwrap();
}

fn add_item(conn: &Connection, id: &str, position: u32, status: &str, question: Option<&str>) {
    conn.execute(
        "INSERT INTO orchestration_items (orchestration_id, position, round, kind, tool, question, status)
         VALUES (?1, ?2, 1, ?3, ?4, ?5, ?6)",
        params![
            id,
            position,
            if question.is_some() { "ask" } else { "run" },
            question.is_none().then_some("workflows/publish"),
            question,
            status
        ],
    )
    .unwrap();
}

#[test]
fn lists_each_kind_that_waits_with_paused_accounts_and_scheduled_failures_first() {
    let f = fixture();
    let now = now_secs();

    // A pipeline step waiting for Continue.
    let def = pipelines::tests::def(vec![pipelines::tests::step("publish", &[], &[])]);
    let mut inputs = BTreeMap::new();
    inputs.insert("ticket".to_string(), "DE-3215".to_string());
    let pr = pipelines::create_run(&f.conn, "bug-to-pr", &def, &inputs, None).unwrap();
    pipelines::set_step(&f.conn, &pr, "publish", StepStatus::Waiting, None, None).unwrap();
    f.conn
        .execute(
            "UPDATE pipeline_steps SET waiting_since = ?1",
            [iso(now - 30 * 60)],
        )
        .unwrap();

    // An orchestrator's question, an approval and a cap.
    add_orchestration(&f.conn, "o1", &ticket("DE-77"));
    add_item(&f.conn, "o1", 0, "question", Some("Is this in scope?"));
    add_item(&f.conn, "o1", 1, "approval", None);
    add_item(&f.conn, "o1", 2, "cap", None);
    add_item(&f.conn, "o1", 3, "running", None);

    // Runs that failed, were lost, refused calls or wrote an incomplete report.
    add_run(
        &f,
        RunSpec {
            id: "manual-failed",
            ago: 50,
            inputs: ticket("DE-1"),
            ..Default::default()
        },
    );
    add_run(
        &f,
        RunSpec {
            id: "sched-failed",
            trigger: Trigger::Schedule,
            ago: 5,
            ..Default::default()
        },
    );
    add_run(
        &f,
        RunSpec {
            id: "lost",
            status: "lost",
            ago: 40,
            ..Default::default()
        },
    );
    let refused = add_run(
        &f,
        RunSpec {
            id: "refused",
            tool: "Security Auditor",
            status: "succeeded",
            agent: true,
            ago: 20,
            ..Default::default()
        },
    );
    std::fs::write(
        refused.join(crate::agents::run::RUN_REFUSALS),
        r#"[{"tool":"Bash","input":{"command":"node x.cjs"}},{"tool":"Bash","input":{"command":"git -C /w log"}}]"#,
    )
    .unwrap();
    std::fs::write(
        refused.join(crate::agents::run::RUN_REPORT),
        "status: incomplete: validators_refused\n\n# Audit\n",
    )
    .unwrap();
    // Succeeded and complete, and a script's succeeded run: nothing to do.
    let fine = add_run(
        &f,
        RunSpec {
            id: "fine",
            status: "succeeded",
            agent: true,
            ..Default::default()
        },
    );
    std::fs::write(
        fine.join(crate::agents::run::RUN_REPORT),
        "status: complete\n",
    )
    .unwrap();
    std::fs::write(fine.join(crate::agents::run::RUN_REFUSALS), "[]").unwrap();
    add_run(
        &f,
        RunSpec {
            id: "script-ok",
            status: "succeeded",
            ..Default::default()
        },
    );
    // A failed run that's still going isn't failed yet.
    add_run(
        &f,
        RunSpec {
            id: "going",
            status: "running",
            ..Default::default()
        },
    );

    slots::pause(&f.conn, "work", now + 3600).unwrap();
    slots::pause(&f.conn, "old", now - 3600).unwrap();

    let list = needs_you(&f.conn, &f.runs_dir, now).unwrap();
    let got = kinds(&list);
    assert_eq!(got[0], (NeedKind::Paused, "paused:work".into()));
    assert_eq!(got[1], (NeedKind::Failed, "run:sched-failed".into()));
    // The rest oldest first.
    let rest: Vec<&str> = got[2..].iter().map(|(_, k)| k.as_str()).collect();
    assert_eq!(&rest[..2], ["run:manual-failed", "run:lost"]);
    assert!(rest.iter().any(|k| k.starts_with("gate:")));
    for key in [
        "orchestration:o1:0",
        "orchestration:o1:1",
        "orchestration:o1:2",
        "refusals:refused",
        "report:refused",
    ] {
        assert!(rest.contains(&key), "{key} in {rest:?}");
    }
    assert_eq!(list.len(), 10, "{got:?}");
    let mut sorted = list[2..].to_vec();
    sorted.sort_by(|a, b| a.since.cmp(&b.since));
    assert_eq!(sorted, list[2..], "oldest first after the first two");

    let by_key = |k: &str| list.iter().find(|n| n.key == k).unwrap();
    let gate = list.iter().find(|n| n.kind == NeedKind::Gate).unwrap();
    assert_eq!(gate.title, "Bug to draft PR waits for Continue");
    assert_eq!(gate.detail.as_deref(), Some("Step publish"));
    assert_eq!(gate.ticket.as_deref(), Some("DE-3215"));
    assert_eq!(gate.link, format!("/pipelines/runs/{pr}"));
    assert_eq!(gate.since, Some(iso(now - 30 * 60)));

    let question = by_key("orchestration:o1:0");
    assert_eq!(question.kind, NeedKind::Question);
    assert_eq!(question.title, "conductor asks: Is this in scope?");
    assert_eq!(question.ticket.as_deref(), Some("DE-77"));
    assert_eq!(question.link, "/pipelines/runs/pr1");
    assert!(question.since.is_some(), "the trigger sets waiting_since");
    assert_eq!(by_key("orchestration:o1:1").kind, NeedKind::Approval);
    assert_eq!(
        by_key("orchestration:o1:1").title,
        "conductor asks to run publish"
    );
    assert_eq!(by_key("orchestration:o1:2").kind, NeedKind::Cap);

    let paused = by_key("paused:work");
    assert_eq!(
        paused.action,
        Some(HomeAction::ResumeAccount {
            account: "work".into()
        })
    );
    assert!(paused.until.is_some() && paused.since.is_none());

    let failed = by_key("run:manual-failed");
    assert_eq!(failed.title, "Pickup failed");
    assert_eq!(failed.detail.as_deref(), Some("ACME · exit code 1"));
    assert_eq!(failed.ticket.as_deref(), Some("DE-1"));
    assert_eq!(failed.link, "/runs/manual-failed");
    assert_eq!(
        by_key("run:sched-failed").detail.as_deref(),
        Some("Scheduled · ACME · exit code 1")
    );
    assert_eq!(by_key("run:lost").kind, NeedKind::Lost);

    let refusals = by_key("refusals:refused");
    assert_eq!(refusals.title, "Security Auditor was refused 2 calls");
    assert_eq!(refusals.link, "/runs/refused?tab=refused");
    let report = by_key("report:refused");
    assert_eq!(report.kind, NeedKind::Incomplete);
    assert_eq!(
        report.detail.as_deref(),
        Some("incomplete: validators_refused")
    );
}

#[test]
fn opening_a_run_or_its_refused_tab_takes_it_off() {
    let f = fixture();
    let now = now_secs();
    add_run(
        &f,
        RunSpec {
            id: "failed",
            ago: 30,
            ..Default::default()
        },
    );
    let dir = add_run(
        &f,
        RunSpec {
            id: "agent",
            status: "failed",
            agent: true,
            ..Default::default()
        },
    );
    std::fs::write(
        dir.join(crate::agents::run::RUN_REFUSALS),
        r#"[{"tool":"WebFetch"}]"#,
    )
    .unwrap();
    add_run(
        &f,
        RunSpec {
            id: "going",
            status: "running",
            ..Default::default()
        },
    );
    let keys = |f: &Fixture| {
        let mut keys = needs_you(&f.conn, &f.runs_dir, now)
            .unwrap()
            .into_iter()
            .map(|n| n.key)
            .collect::<Vec<_>>();
        keys.sort();
        keys
    };
    assert_eq!(keys(&f), ["refusals:agent", "run:agent", "run:failed"]);

    assert!(mark_seen(&f.conn, "failed").unwrap());
    assert!(!mark_seen(&f.conn, "failed").unwrap(), "marked once");
    assert!(!mark_seen(&f.conn, "going").unwrap(), "not while it runs");
    assert_eq!(keys(&f), ["refusals:agent", "run:agent"]);

    // Opening the run doesn't count as looking at its refused calls.
    assert!(mark_seen(&f.conn, "agent").unwrap());
    assert_eq!(keys(&f), ["refusals:agent"]);
    assert!(mark_refusals_seen(&f.conn, "agent").unwrap());
    assert!(keys(&f).is_empty());

    // Answering an orchestration's question takes it off too.
    add_orchestration(&f.conn, "o", &RunInputs::default());
    add_item(&f.conn, "o", 0, "question", Some("Which repo?"));
    assert_eq!(keys(&f), ["orchestration:o:0"]);
    assert!(crate::orchestrations::decide(&f.conn, "o", 0, true, Some("web")).unwrap());
    assert!(keys(&f).is_empty());
}

#[test]
fn old_runs_and_history_from_before_home_are_left_out() {
    let f = fixture();
    let now = now_secs();
    // Ended eight days ago: past the window.
    add_run(
        &f,
        RunSpec {
            id: "old",
            ago: 8 * 24 * 60,
            ..Default::default()
        },
    );
    // A refusals file outside the runs folder is never read.
    add_run(
        &f,
        RunSpec {
            id: "elsewhere",
            status: "succeeded",
            agent: true,
            ..Default::default()
        },
    );
    let outside = f._tmp.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join(crate::agents::run::RUN_REFUSALS), r#"[{}]"#).unwrap();
    f.conn
        .execute(
            "UPDATE runs SET log_path = ?1 WHERE id = 'elsewhere'",
            [outside.join("output.log").to_string_lossy()],
        )
        .unwrap();
    assert!(needs_you(&f.conn, &f.runs_dir, now).unwrap().is_empty());
}

#[test]
fn the_migration_counts_finished_runs_as_seen_and_times_waiting_requests() {
    let mut conn = Connection::open_in_memory().unwrap();
    let tx = conn.transaction().unwrap();
    for sql in &crate::db::MIGRATIONS[..9] {
        tx.execute_batch(sql).unwrap();
    }
    tx.commit().unwrap();
    for (id, status) in [("done", "failed"), ("going", "running")] {
        conn.execute(
            "INSERT INTO runs (id, tool_id, trigger, status, inputs_json, log_path, ended_at)
             VALUES (?1, 't', 'manual', ?2, '{}', '/x', CASE WHEN ?2 = 'failed' THEN '2026-11-01T10:00:00.000Z' END)",
            params![id, status],
        )
        .unwrap();
    }
    conn.execute_batch(crate::db::MIGRATIONS[9]).unwrap();
    let seen = |id: &str| -> (Option<String>, Option<String>) {
        conn.query_row(
            "SELECT seen_at, refusals_seen_at FROM runs WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
    };
    assert_eq!(
        seen("done"),
        (
            Some("2026-11-01T10:00:00.000Z".into()),
            Some("2026-11-01T10:00:00.000Z".into())
        )
    );
    assert_eq!(seen("going"), (None, None));

    // Requests get `waiting_since` when they start waiting, and lose it after.
    conn.execute(
        "INSERT INTO orchestrations (id, project_id, agent_id, inputs_json, status, max_spawns, max_cost)
         VALUES ('o', 'p', 'a', '{}', 'running', 5, 5)",
        [],
    )
    .unwrap();
    add_item(&conn, "o", 0, "pending", None);
    let since = |conn: &Connection| -> Option<String> {
        conn.query_row(
            "SELECT waiting_since FROM orchestration_items WHERE position = 0",
            [],
            |r| r.get(0),
        )
        .unwrap()
    };
    assert_eq!(since(&conn), None);
    crate::orchestrations::set_item(
        &conn,
        "o",
        0,
        crate::orchestrations::ItemStatus::Cap,
        None,
        None,
    )
    .unwrap();
    let waiting = since(&conn).expect("set when it waits");
    // The same status again keeps the time it started waiting.
    conn.execute(
        "UPDATE orchestration_items SET waiting_since = '2026-01-01T00:00:00.000Z'",
        [],
    )
    .unwrap();
    crate::orchestrations::set_item(
        &conn,
        "o",
        0,
        crate::orchestrations::ItemStatus::Cap,
        None,
        None,
    )
    .unwrap();
    assert_eq!(since(&conn).as_deref(), Some("2026-01-01T00:00:00.000Z"));
    assert!(!waiting.is_empty());
    crate::orchestrations::set_item(
        &conn,
        "o",
        0,
        crate::orchestrations::ItemStatus::Done,
        None,
        None,
    )
    .unwrap();
    assert_eq!(since(&conn), None);
}

/// Seconds for a local date and time.
fn local(year: i32, month: i32, day: i32, hour: i32, minute: i32) -> i64 {
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    tm.tm_year = year - 1900;
    tm.tm_mon = month - 1;
    tm.tm_mday = day;
    tm.tm_hour = hour;
    tm.tm_min = minute;
    local_secs(&tm)
}

#[test]
fn works_out_later_today_and_the_week_in_local_time() {
    // Wednesday 4 November 2026, 09:30.
    let now = local(2026, 11, 4, 9, 30);
    let daily = |hour, minute| Shape::Daily { hour, minute };
    assert_eq!(
        next_today(&daily(17, 0), now),
        Some(local(2026, 11, 4, 17, 0))
    );
    assert_eq!(next_today(&daily(8, 0), now), None, "already fired today");
    assert_eq!(
        next_today(
            &Shape::Weekdays {
                hour: 10,
                minute: 0
            },
            now
        ),
        Some(local(2026, 11, 4, 10, 0))
    );
    assert_eq!(
        next_today(
            &Shape::Days {
                days: vec![4],
                hour: 10,
                minute: 0
            },
            now
        ),
        None,
        "Thursdays only"
    );
    assert_eq!(
        next_today(&Shape::Hourly { minute: 45 }, now),
        Some(local(2026, 11, 4, 9, 45))
    );
    assert_eq!(
        next_today(&Shape::Hourly { minute: 15 }, now),
        Some(local(2026, 11, 4, 10, 15))
    );
    assert_eq!(
        next_today(&Shape::Hourly { minute: 15 }, local(2026, 11, 4, 23, 30)),
        None,
        "the next is tomorrow"
    );
    // Saturday: no weekday schedule.
    assert_eq!(
        next_today(
            &Shape::Weekdays {
                hour: 10,
                minute: 0
            },
            local(2026, 11, 7, 9, 0)
        ),
        None
    );

    assert_eq!(week_start(now), local(2026, 11, 2, 0, 0));
    assert_eq!(
        week_start(local(2026, 11, 8, 23, 0)),
        local(2026, 11, 2, 0, 0)
    );
    assert_eq!(
        week_start(local(2026, 11, 2, 0, 0)),
        local(2026, 11, 2, 0, 0)
    );
}

#[test]
fn sums_up_runs_accounts_schedules_and_the_week() {
    let f = fixture();
    let now = now_secs();
    add_run(
        &f,
        RunSpec {
            id: "a-running",
            status: "running",
            inputs: ticket("DE-10"),
            ..Default::default()
        },
    );
    slots::set_slot(&f.conn, "a-running", "work").unwrap();
    add_run(
        &f,
        RunSpec {
            id: "b-queued",
            status: "queued",
            ago: 1,
            ..Default::default()
        },
    );
    slots::set_slot(&f.conn, "b-queued", "work").unwrap();
    slots::set_limits(
        &f.conn,
        &slots::RunLimits {
            agents: 3,
            per_account: 1,
        },
    )
    .unwrap();
    add_run(
        &f,
        RunSpec {
            id: "c-ok",
            status: "succeeded",
            inputs: ticket("DE-11"),
            ..Default::default()
        },
    );
    add_run(
        &f,
        RunSpec {
            id: "d-cancelled",
            status: "cancelled",
            inputs: ticket("DE-10"),
            ..Default::default()
        },
    );
    add_run(
        &f,
        RunSpec {
            id: "e-failed",
            ..Default::default()
        },
    );
    slots::pause(&f.conn, "home", now + 600).unwrap();

    let all_day = Shape::Daily {
        hour: 23,
        minute: 59,
    };
    for (enabled, shape) in [
        (true, all_day.clone()),
        (false, all_day),
        (true, Shape::EveryMinutes { minutes: 15 }),
    ] {
        crate::schedule::save(
            &f.conn,
            &crate::schedule::ScheduleInput {
                id: None,
                project_id: "p".into(),
                tool_id: "Pickup".into(),
                name: Some("Nightly".into()),
                shape,
                inputs: RunInputs::default(),
                enabled,
                skip_if_running: true,
                confirmed: false,
                pipeline: None,
            },
        )
        .unwrap();
    }

    let s = summary(
        &f.conn,
        &Context {
            now,
            runs_dir: &f.runs_dir,
            projects: &[],
        },
    )
    .unwrap();

    assert_eq!((s.running, s.queued), (1, 1));
    let ids: Vec<&str> = s.active.iter().map(|r| r.run_id.as_str()).collect();
    assert_eq!(ids, ["a-running", "b-queued"]);
    assert_eq!(s.active[0].ticket.as_deref(), Some("DE-10"));
    assert_eq!(s.active[0].account.as_deref(), Some("work"));
    assert!(
        s.active[1]
            .reason
            .as_deref()
            .unwrap()
            .contains("work account"),
        "{:?}",
        s.active[1].reason
    );

    let accounts: Vec<(&str, u32, u32, bool)> = s
        .accounts
        .iter()
        .map(|a| {
            (
                a.name.as_str(),
                a.running,
                a.queued,
                a.paused_until.is_some(),
            )
        })
        .collect();
    assert_eq!(accounts, [("home", 0, 0, true), ("work", 1, 1, false)]);
    assert_eq!(s.per_account_limit, 1);

    // 23:59 is later today unless the test runs in its last minute.
    let at_night = s.coming_up.iter().filter(|c| c.at.is_some()).count();
    assert!(at_night <= 1);
    let every = s.coming_up.last().unwrap();
    assert_eq!((every.at.as_deref(), every.every_minutes), (None, Some(15)));
    assert_eq!(every.tool_name, "Pickup", "named from its latest run");
    assert_eq!(every.name.as_deref(), Some("Nightly"));
    assert_eq!(
        s.coming_up.len(),
        at_night + 1,
        "disabled schedules aren't listed"
    );

    // The runs were all made in the last ten minutes, so they're this week
    // unless the week began since.
    if week_start(now) <= now - 15 * 60 {
        assert_eq!(s.week.runs, 5);
        assert_eq!((s.week.succeeded, s.week.failed), (1, 1));
        assert_eq!(s.week.success_share, Some(0.5));
        assert_eq!(s.week.tickets, ["DE-10", "DE-11"]);
    }
    assert_eq!(
        s.setup,
        HomeSetup {
            workspaces: 0,
            projects: 0,
            projects_with_errors: 0,
            tools: 0,
            runs: 5
        }
    );
    // The paused account and the failed run wait on the user.
    assert_eq!(s.needs_you.len(), 2);
}

#[test]
fn adds_up_this_weeks_agent_spend() {
    let session = |started: &str, cost: Option<f64>| AgentSession {
        id: started.into(),
        ticket: None,
        repo: None,
        started_at: Some(started.into()),
        ended_at: None,
        run_id: None,
        finished: cost.is_some(),
        is_error: false,
        cost_usd: cost,
        turns: None,
        agents: 1,
        model_calls: 0,
        peak_context: 0,
        refusals: 0,
        refused_tools: vec![],
        rate_limited: false,
    };
    let since = crate::runs::iso_seconds("2026-11-02T00:00:00.000Z").unwrap();
    let list = [
        session("2026-11-01T23:59:00.000Z", Some(5.0)),
        session("2026-11-02T08:00:00.000Z", Some(1.25)),
        session("2026-11-04T08:00:00.000Z", Some(2.0)),
        session("2026-11-05T08:00:00.000Z", None),
    ];
    assert_eq!(spend_since(&list, since), (3.25, 3));
}

#[test]
fn lists_devspaces_accounts_and_warns_before_their_tokens_expire() {
    let f = fixture();
    let now = now_secs();
    let today = crate::clients::accounts::local_date(now);
    let days = crate::clients::accounts::parse_date(&today).unwrap();
    let date = |offset: i64| crate::clients::accounts::format_date(days + offset);
    // Beside the runs' folder, as in the data folder.
    let store = crate::clients::Store::in_data_dir(f.runs_dir.parent().unwrap());
    let token = "sk-ant-oat01-home-fixture-1234";
    // Expires in 10 days; expired 5 days ago; a fresh one; one with no date.
    store.add_account("soon", token, &date(10 - 365)).unwrap();
    store.add_account("gone", token, &date(-5 - 365)).unwrap();
    store.add_account("fresh", token, &today).unwrap();
    store.add_account("Work", token, &today).unwrap();
    let path = store.dir.join("claude-accounts/Work.env");
    store
        .save_account(
            "Work",
            &crate::config::version(&path),
            &crate::clients::accounts::AccountChanges {
                model: Some("opus".into()),
                effort: Some("high".into()),
                ..Default::default()
            },
            &today,
        )
        .unwrap();

    let list = needs_you(&f.conn, &f.runs_dir, now).unwrap();
    let rows: Vec<(&str, &str, &str)> = list
        .iter()
        .map(|n| (n.key.as_str(), n.title.as_str(), n.link.as_str()))
        .collect();
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert!(list.iter().all(|n| n.kind == NeedKind::TokenExpiry));
    let soon = list.iter().find(|n| n.key == "token:soon").unwrap();
    assert_eq!(
        soon.title,
        format!("The soon account's Claude token expires on {}", date(10))
    );
    assert_eq!(soon.link, CLAUDE_ACCOUNTS_PAGE);
    let gone = list.iter().find(|n| n.key == "token:gone").unwrap();
    assert_eq!(
        gone.title,
        format!("The gone account's Claude token expired on {}", date(-5))
    );
    assert!(!serde_json::to_string(&list).unwrap().contains(token));

    // Home's accounts: DevSpace's with their defaults, and slot names in use,
    // matched to DevSpace's spelling.
    add_run(
        &f,
        RunSpec {
            id: "r",
            status: "running",
            ..Default::default()
        },
    );
    slots::set_slot(&f.conn, "r", "work").unwrap();
    add_run(
        &f,
        RunSpec {
            id: "q",
            status: "queued",
            ..Default::default()
        },
    );
    slots::set_slot(&f.conn, "q", "pickup-login").unwrap();
    // A finished run on Claude Code's own login: idle, so not listed beside
    // DevSpace's accounts.
    add_run(
        &f,
        RunSpec {
            id: "d",
            status: "succeeded",
            ..Default::default()
        },
    );
    slots::set_slot(&f.conn, "d", slots::DEFAULT_ACCOUNT).unwrap();
    let s = summary(
        &f.conn,
        &Context {
            now,
            runs_dir: &f.runs_dir,
            projects: &[],
        },
    )
    .unwrap();
    let names: Vec<&str> = s.accounts.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["Work", "fresh", "gone", "pickup-login", "soon"]);
    let work = &s.accounts[0];
    assert!(work.devspace);
    assert_eq!((work.running, work.queued), (1, 0));
    assert_eq!(work.model.as_deref(), Some("Opus (latest)"), "by its name");
    assert_eq!(work.effort.as_deref(), Some("high"));
    assert_eq!(work.expires_on, Some(date(365)));
    let login = s
        .accounts
        .iter()
        .find(|a| a.name == "pickup-login")
        .unwrap();
    assert!(!login.devspace && login.model.is_none() && login.queued == 1);
    // While it has a run going, Claude Code's own login is listed.
    add_run(
        &f,
        RunSpec {
            id: "d2",
            status: "running",
            ..Default::default()
        },
    );
    slots::set_slot(&f.conn, "d2", slots::DEFAULT_ACCOUNT).unwrap();
    let again = summary(
        &f.conn,
        &Context {
            now,
            runs_dir: &f.runs_dir,
            projects: &[],
        },
    )
    .unwrap();
    assert!(
        again
            .accounts
            .iter()
            .any(|a| a.name == slots::DEFAULT_ACCOUNT && a.running == 1)
    );
    assert_eq!(s.needs_you.len(), 2, "the menu bar counts the same rows");
}

#[test]
fn warns_before_the_sigrid_token_expires() {
    let f = fixture();
    let now = now_secs();
    let store = crate::clients::Store::in_data_dir(f.runs_dir.parent().unwrap());
    let token = "sigrid-home-fixture-token-5678";
    let version = crate::config::version(&store.dir.join("logins.env"));
    store
        .save_logins(
            &version,
            &[crate::config::EnvChange::Set {
                key: "SIGRID_TOKEN".into(),
                value: token.into(),
            }],
        )
        .unwrap();
    let values = store.logins_values().unwrap();
    let today = crate::clients::accounts::local_date(now);
    assert_eq!(
        values.get(crate::clients::SIGRID_ADDED).map(String::as_str),
        Some(today.as_str()),
        "saving a token records the day"
    );
    // A token saved today has a year left.
    assert!(needs_you(&f.conn, &f.runs_dir, now).unwrap().is_empty());

    // Saved 340 days ago: 25 days left.
    let days = crate::clients::accounts::parse_date(&today).unwrap();
    let version = crate::config::version(&store.dir.join("logins.env"));
    store
        .save_logins(
            &version,
            &[crate::config::EnvChange::Set {
                key: crate::clients::SIGRID_ADDED.into(),
                value: crate::clients::accounts::format_date(days - 340),
            }],
        )
        .unwrap();
    let list = needs_you(&f.conn, &f.runs_dir, now).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].key, "token:sigrid");
    assert_eq!(list[0].link, "/settings/connectors/sigrid");
    assert_eq!(
        list[0].title,
        format!(
            "Your Sigrid token expires on {}",
            crate::clients::accounts::format_date(days + 25)
        )
    );
    assert!(!serde_json::to_string(&list).unwrap().contains(token));
}
