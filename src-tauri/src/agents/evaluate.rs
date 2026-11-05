//! Evaluate: an agent's test set (tickets with what a good answer says), and
//! comparisons that run the agent and its variants over it, a few at a time,
//! scored automatically (cost, time, refusals, report fields against the
//! expected answer) and by the user's blind ratings.
//!
//! Test sets are client data, so they stay in the agent's git-ignored `out/`.
//! A comparison is run by `DevSpace __evaluate <id> --db <path>`, detached
//! like a run, so quitting DevSpace doesn't stop it: it starts each pair's run
//! when there's room (`concurrency`), and finishes when they're all done.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use regex::Regex;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use specta::Type;

use super::Found;
use crate::manifest::command::{InputValue, RunInputs};

/// The binary argument for a comparison's coordinator.
pub const EVALUATE_ARG: &str = "__evaluate";

const TESTS_FILE: &str = "tests.json";

/// One test ticket: what to run the agent on, and what a good answer says.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TestCase {
    /// `t1`, `t2`…, unique in the set.
    pub id: String,
    pub client: String,
    /// The Jira ticket, for agents that fetch one.
    #[serde(default)]
    pub ticket: Option<String>,
    /// The agent's inputs for this test, by name.
    #[serde(default)]
    pub inputs: BTreeMap<String, String>,
    /// What the report's fields should say, e.g. `size: S`.
    #[serde(default)]
    pub expected: BTreeMap<String, String>,
    /// Things a good report does ("names the component"), for the judge.
    #[serde(default)]
    pub checks: Vec<String>,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TestSet {
    /// The agent whose set it is: a variant uses its original's.
    pub agent_id: String,
    pub display_file: String,
    pub version: String,
    pub tests: Vec<TestCase>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct TestsFile {
    tests: Vec<TestCase>,
}

/// The agent whose test set and comparisons `agent` shares: its original, if
/// it's a variant.
pub fn original<'a>(agent: &'a Found, all: &'a [Found]) -> &'a Found {
    agent
        .def
        .variant_of
        .as_ref()
        .and_then(|o| all.iter().find(|a| &a.id == o))
        .unwrap_or(agent)
}

fn tests_path(agent: &Found) -> PathBuf {
    agent.dir.join("out").join(TESTS_FILE)
}

pub fn read_tests(agent: &Found) -> Result<TestSet, String> {
    let path = tests_path(agent);
    if fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err("tests.json is a symbolic link; DevSpace only reads real files.".into());
    }
    let tests = match fs::read_to_string(&path) {
        Ok(text) => {
            serde_json::from_str::<TestsFile>(&text)
                .map_err(|e| format!("tests.json can't be read: {e}"))?
                .tests
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(e.to_string()),
    };
    Ok(TestSet {
        agent_id: agent.id.clone(),
        display_file: crate::paths::tilde(&path),
        version: crate::config::version(&path),
        tests,
    })
}

fn is_ticket(t: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[A-Z][A-Z0-9]+-[0-9]+$").expect("valid regex"))
        .is_match(t)
}

/// Writes the test set (mode 600, in the agent's `out/`), checked against the
/// version it was opened at.
pub fn save_tests(agent: &Found, version: &str, tests: &[TestCase]) -> Result<TestSet, String> {
    let mut ids = std::collections::HashSet::new();
    for t in tests {
        if !super::is_slug(&t.id) || !ids.insert(t.id.as_str()) {
            return Err(format!("Test ids must be unique slugs (`{}`).", t.id));
        }
        if t.client.trim().is_empty() {
            return Err(format!("Test {} needs a client.", t.id));
        }
        if let Some(k) = &t.ticket
            && !k.is_empty()
            && !is_ticket(k)
        {
            return Err(format!(
                "Test {}: `{k}` isn't a ticket key like DE-3215.",
                t.id
            ));
        }
        if agent.def.context.ticket && t.ticket.as_deref().unwrap_or("").is_empty() {
            return Err(format!(
                "Test {} needs a ticket: this agent works on one.",
                t.id
            ));
        }
    }
    let path = tests_path(agent);
    if crate::config::version(&path) != version {
        return Err("The test set changed since it was opened. Reload and try again.".into());
    }
    let out = agent.dir.join("out");
    fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(&TestsFile {
        tests: tests.to_vec(),
    })
    .map_err(|e| e.to_string())?;
    crate::envfile::write_atomic(&path, &format!("{text}\n"), 0o600).map_err(|e| e.to_string())?;
    read_tests(agent)
}

/// What a comparison would run, and what it may cost.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Estimate {
    pub runs: u32,
    /// The total, from each agent's average so far; `None` when an agent
    /// has never finished a run.
    pub cost: Option<f64>,
    pub agents: Vec<AgentEstimate>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AgentEstimate {
    pub agent_id: String,
    /// Average cost of its finished runs so far.
    pub average_cost: Option<f64>,
    /// How many finished runs that average is from.
    pub history: u32,
}

/// Estimates a comparison from each agent's past costs (`costs`: agent id →
/// costs of its finished sessions).
pub fn estimate(agents: &[String], tests: usize, costs: &BTreeMap<String, Vec<f64>>) -> Estimate {
    let per: Vec<AgentEstimate> = agents
        .iter()
        .map(|a| {
            let c = costs.get(a).map(Vec::as_slice).unwrap_or(&[]);
            AgentEstimate {
                agent_id: a.clone(),
                average_cost: (!c.is_empty()).then(|| c.iter().sum::<f64>() / c.len() as f64),
                history: c.len() as u32,
            }
        })
        .collect();
    let cost = per
        .iter()
        .map(|e| e.average_cost.map(|c| c * tests as f64))
        .sum::<Option<f64>>();
    Estimate {
        runs: (agents.len() * tests) as u32,
        cost,
        agents: per,
    }
}

/// Records a comparison: one pair per agent and test, in order (tests
/// first, so each ticket's versions run close together).
pub fn create(
    conn: &Connection,
    project_id: &str,
    agent_id: &str,
    agents: &[String],
    tests: &[TestCase],
    concurrency: u32,
    estimated_cost: Option<f64>,
) -> rusqlite::Result<String> {
    let id = crate::runs::new_id();
    conn.execute(
        "INSERT INTO evaluations (id, project_id, agent_id, status, concurrency, estimated_cost) VALUES (?1, ?2, ?3, 'running', ?4, ?5)",
        params![id, project_id, agent_id, concurrency.clamp(1, 4), estimated_cost],
    )?;
    let mut position = 0;
    for t in tests {
        for a in agents {
            conn.execute(
                "INSERT INTO evaluation_runs (evaluation_id, position, agent_id, test_id, test_json) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![id, position, a, t.id, serde_json::to_string(t).unwrap_or_default()],
            )?;
            position += 1;
        }
    }
    Ok(id)
}

/// A pair of a comparison: an agent on a test, and its run once started.
#[derive(Debug, Clone)]
pub struct Pair {
    pub position: i64,
    pub agent_id: String,
    pub test: TestCase,
    pub run_id: Option<String>,
    pub error: Option<String>,
}

pub fn pairs(conn: &Connection, evaluation: &str) -> rusqlite::Result<Vec<Pair>> {
    let mut stmt = conn.prepare(
        "SELECT position, agent_id, test_json, run_id, error FROM evaluation_runs WHERE evaluation_id = ?1 ORDER BY position",
    )?;
    let rows = stmt.query_map([evaluation], |r| {
        let json: String = r.get(2)?;
        Ok(Pair {
            position: r.get(0)?,
            agent_id: r.get(1)?,
            test: serde_json::from_str(&json).unwrap_or(TestCase {
                id: "?".into(),
                client: String::new(),
                ticket: None,
                inputs: BTreeMap::new(),
                expected: BTreeMap::new(),
                checks: Vec::new(),
                note: None,
            }),
            run_id: r.get(3)?,
            error: r.get(4)?,
        })
    })?;
    rows.collect()
}

/// A comparison's own row.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Evaluation {
    pub id: String,
    pub project_id: String,
    pub agent_id: String,
    /// `running`, `finished` or `stopped`.
    pub status: String,
    pub concurrency: u32,
    pub estimated_cost: Option<f64>,
    pub created_at: String,
}

pub fn get(conn: &Connection, id: &str) -> rusqlite::Result<Option<Evaluation>> {
    conn.query_row(
        "SELECT id, project_id, agent_id, status, concurrency, estimated_cost, created_at FROM evaluations WHERE id = ?1",
        [id],
        row_to_evaluation,
    )
    .optional()
}

fn row_to_evaluation(r: &rusqlite::Row) -> rusqlite::Result<Evaluation> {
    Ok(Evaluation {
        id: r.get(0)?,
        project_id: r.get(1)?,
        agent_id: r.get(2)?,
        status: r.get(3)?,
        concurrency: r.get(4)?,
        estimated_cost: r.get(5)?,
        created_at: r.get(6)?,
    })
}

pub fn list(
    conn: &Connection,
    project_id: &str,
    agent_id: &str,
) -> rusqlite::Result<Vec<Evaluation>> {
    let mut stmt = conn.prepare(
        "SELECT id, project_id, agent_id, status, concurrency, estimated_cost, created_at FROM evaluations WHERE project_id = ?1 AND agent_id = ?2 ORDER BY created_at DESC",
    )?;
    let rows = stmt.query_map([project_id, agent_id], row_to_evaluation)?;
    rows.collect()
}

pub fn set_status(conn: &Connection, id: &str, status: &str) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE evaluations SET status = ?2 WHERE id = ?1",
        [id, status],
    )?;
    Ok(())
}

fn set_pair(
    conn: &Connection,
    id: &str,
    position: i64,
    run: Option<&str>,
    error: Option<&str>,
) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE evaluation_runs SET run_id = ?3, error = ?4 WHERE evaluation_id = ?1 AND position = ?2",
        params![id, position, run, error],
    )?;
    Ok(())
}

pub fn rate(
    conn: &Connection,
    evaluation: &str,
    run_id: &str,
    score: u8,
    note: Option<&str>,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO ratings (run_id, evaluation_id, score, note) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(run_id) DO UPDATE SET score = excluded.score, note = excluded.note, rated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')",
        params![run_id, evaluation, score.clamp(1, 5), note],
    )?;
    Ok(())
}

pub fn ratings(
    conn: &Connection,
    evaluation: &str,
) -> rusqlite::Result<BTreeMap<String, (u8, Option<String>)>> {
    let mut stmt =
        conn.prepare("SELECT run_id, score, note FROM ratings WHERE evaluation_id = ?1")?;
    let rows = stmt.query_map([evaluation], |r| {
        Ok((r.get::<_, String>(0)?, (r.get::<_, u8>(1)?, r.get(2)?)))
    })?;
    rows.collect()
}

/// The run inputs for a pair: the client, its ticket and the agent's inputs.
pub fn inputs_for(test: &TestCase, agent_takes_ticket: bool) -> RunInputs {
    let mut params = BTreeMap::new();
    params.insert("client".to_string(), InputValue::Text(test.client.clone()));
    if agent_takes_ticket && let Some(t) = test.ticket.as_deref().filter(|t| !t.is_empty()) {
        params.insert("target".to_string(), InputValue::Text(t.to_string()));
    }
    for (name, value) in &test.inputs {
        if !value.trim().is_empty() {
            params.insert(format!("in_{name}"), InputValue::Text(value.clone()));
        }
    }
    RunInputs {
        params,
        env: BTreeMap::new(),
    }
}

/// Whether a run is still going (or waiting to).
fn active(conn: &Connection, run_id: &str) -> bool {
    crate::runs::get(conn, run_id)
        .ok()
        .flatten()
        .is_some_and(|r| {
            matches!(
                r.status,
                crate::runs::RunStatus::Queued | crate::runs::RunStatus::Running
            )
        })
}

/// One step of the coordinator: starts pairs while there's room, and says
/// whether the comparison is over. `start` starts one pair's run.
pub fn step(
    conn: &Connection,
    id: &str,
    start: &mut dyn FnMut(&Pair) -> Result<String, String>,
) -> rusqlite::Result<bool> {
    let Some(eval) = get(conn, id)? else {
        return Ok(true);
    };
    if eval.status != "running" {
        return Ok(true);
    }
    let all = pairs(conn, id)?;
    let mut going = all
        .iter()
        .filter(|p| p.run_id.as_deref().is_some_and(|r| active(conn, r)))
        .count() as u32;
    let waiting: Vec<&Pair> = all
        .iter()
        .filter(|p| p.run_id.is_none() && p.error.is_none())
        .collect();
    if waiting.is_empty() && going == 0 {
        set_status(conn, id, "finished")?;
        return Ok(true);
    }
    for pair in waiting {
        if going >= eval.concurrency {
            break;
        }
        match start(pair) {
            Ok(run) => {
                set_pair(conn, id, pair.position, Some(&run), None)?;
                going += 1;
            }
            Err(e) => set_pair(conn, id, pair.position, None, Some(&e))?,
        }
    }
    Ok(false)
}

/// Starts the coordinator, `DevSpace __evaluate <id> --db <path>`, in its own
/// session so it outlives the app, with the user's login-shell environment
/// in memory. Its own log goes to `evaluations/<id>.log` in the data folder.
pub fn spawn(
    exe: &Path,
    db_path: &Path,
    id: &str,
    shell_env: &BTreeMap<String, String>,
) -> std::io::Result<u32> {
    use std::os::unix::process::CommandExt;
    let dir = db_path
        .parent()
        .unwrap_or(Path::new("."))
        .join("evaluations");
    fs::create_dir_all(&dir)?;
    let log = fs::File::create(dir.join(format!("{id}.log")))?;
    let mut cmd = std::process::Command::new(exe);
    cmd.arg(EVALUATE_ARG)
        .arg(id)
        .arg("--db")
        .arg(db_path)
        .env_clear()
        .envs(shell_env)
        .stdin(std::process::Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);
    // SAFETY: setsid is async-signal-safe and only affects the child.
    unsafe {
        cmd.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = cmd.spawn()?;
    let pid = child.id();
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(pid)
}

/// Entry point for `DevSpace __evaluate <id> --db <path>`.
pub fn main(args: &[String]) -> i32 {
    let (id, db_path) = match args {
        [id, flag, db] if flag == "--db" => (id.clone(), PathBuf::from(db)),
        _ => {
            eprintln!("usage: DevSpace {EVALUATE_ARG} <evaluation id> --db <path>");
            return 2;
        }
    };
    let exe = match std::env::current_exe() {
        Ok(e) => e,
        Err(e) => {
            eprintln!("can't find the DevSpace binary: {e}");
            return 1;
        }
    };
    // The app starts this with the user's login-shell environment.
    let env: BTreeMap<String, String> = std::env::vars().collect();
    let runs_dir = db_path.parent().unwrap_or(Path::new(".")).join("runs");
    loop {
        let conn = match crate::db::open(&db_path) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("couldn't open the database: {e}");
                return 1;
            }
        };
        let _ = crate::runs::reconcile(&conn);
        let mut start = |pair: &Pair| -> Result<String, String> {
            let eval = get(&conn, &id).map_err(|e| e.to_string())?.ok_or("gone")?;
            let workspaces = crate::workspaces::list(&conn).map_err(|e| e.to_string())?;
            let project = crate::manifest::scan::scan_all(&workspaces)
                .into_iter()
                .find(|p| p.id == eval.project_id)
                .ok_or_else(|| format!("No project {} now.", eval.project_id))?;
            let tool = project
                .manifest
                .as_ref()
                .and_then(|m| m.tools.iter().find(|t| t.id == pair.agent_id))
                .cloned()
                .ok_or_else(|| format!("No agent {} now.", pair.agent_id))?;
            let takes_ticket = tool.params.iter().any(|p| p.name == "target");
            let setup = crate::runs::launch::RunnerSetup {
                exe: &exe,
                db_path: &db_path,
                runs_dir: &runs_dir,
                shell_env: &env,
            };
            crate::runs::launch::start(
                &conn,
                &setup,
                &project,
                &tool,
                inputs_for(&pair.test, takes_ticket),
                crate::runs::Trigger::Manual,
                None,
            )
            .map(|r| r.id)
            .map_err(|e| e.to_string())
        };
        match step(&conn, &id, &mut start) {
            Ok(true) => return 0,
            Ok(false) => {}
            Err(e) => {
                eprintln!("{e}");
                return 1;
            }
        }
        drop(conn);
        std::thread::sleep(std::time::Duration::from_secs(3));
    }
}

/// How one report field compared with the expected answer.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FieldCheck {
    pub field: String,
    pub expected: String,
    pub got: Option<String>,
    /// The same, ignoring case and spaces at the ends. Free-text fields
    /// rarely match word for word; read those side by side.
    pub matches: bool,
}

pub fn check_fields(expected: &BTreeMap<String, String>, report: &str) -> Vec<FieldCheck> {
    let got = super::run::report_fields(report);
    expected
        .iter()
        .filter(|(_, v)| !v.trim().is_empty())
        .map(|(field, want)| {
            let value = got.get(field).cloned();
            FieldCheck {
                field: field.clone(),
                expected: want.clone(),
                matches: value
                    .as_deref()
                    .is_some_and(|v| v.trim().eq_ignore_ascii_case(want.trim())),
                got: value,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(dir: &Path, json: &str) -> Found {
        fs::create_dir_all(dir).unwrap();
        Found {
            id: dir.file_name().unwrap().to_string_lossy().into_owned(),
            dir: dir.to_path_buf(),
            def: serde_json::from_str(json).unwrap(),
        }
    }

    fn insert_running(conn: &Connection, id: &str) -> String {
        let inputs = RunInputs::default();
        let argv: Vec<String> = vec!["DevSpace".into()];
        let env = BTreeMap::new();
        let cwd = PathBuf::from("/");
        crate::runs::insert(
            conn,
            id,
            Path::new("/tmp/x.log"),
            &crate::runs::NewRun {
                project_id: "agents",
                tool_id: "triage",
                tool_name: "Triage",
                trigger: crate::runs::Trigger::Manual,
                inputs: &inputs,
                client: Some("ACME"),
                argv: &argv,
                env: &env,
                cwd: &cwd,
                redact_files: &[],
                interactive: false,
                schedule_id: None,
            },
        )
        .unwrap();
        crate::runs::mark_running(conn, id, 1).unwrap();
        id.to_string()
    }

    fn finish(conn: &Connection, id: &str) {
        crate::runs::mark_ended(conn, id, Some(0), None).unwrap();
    }

    fn test(id: &str, ticket: &str) -> TestCase {
        TestCase {
            id: id.into(),
            client: "ACME".into(),
            ticket: Some(ticket.into()),
            inputs: BTreeMap::new(),
            expected: [("size".to_string(), "S".to_string())].into(),
            checks: vec!["names the component".into()],
            note: None,
        }
    }

    #[test]
    fn keeps_a_test_set_in_the_agents_out_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let a = found(&tmp.path().join("triage"), r#"{"name":"T"}"#);
        let empty = read_tests(&a).unwrap();
        assert!(empty.tests.is_empty());
        let saved = save_tests(
            &a,
            &empty.version,
            &[test("t1", "DE-1"), test("t2", "DE-2")],
        )
        .unwrap();
        assert_eq!(saved.tests.len(), 2);
        let file = tmp.path().join("triage/out/tests.json");
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        // Saving over a changed set is refused.
        assert!(save_tests(&a, &empty.version, &[]).is_err());
        assert!(
            save_tests(
                &a,
                &saved.version,
                &[test("t1", "DE-1"), test("t1", "DE-2")]
            )
            .is_err()
        );
        assert!(save_tests(&a, &saved.version, &[test("t1", "not a key")]).is_err());
        let mut no_ticket = test("t1", "");
        no_ticket.ticket = None;
        assert!(
            save_tests(&a, &saved.version, &[no_ticket])
                .unwrap_err()
                .contains("needs a ticket")
        );

        // A variant shares its original's set.
        let v = found(
            &tmp.path().join("triage-opus"),
            r#"{"name":"V","variantOf":"triage"}"#,
        );
        let all = vec![a.clone(), v.clone()];
        assert_eq!(original(&v, &all).id, "triage");
        assert_eq!(original(&a, &all).id, "triage");
    }

    #[test]
    fn estimates_from_each_agents_past_runs() {
        let costs: BTreeMap<String, Vec<f64>> = [("triage".to_string(), vec![0.5, 0.7])].into();
        let e = estimate(&["triage".into()], 3, &costs);
        assert_eq!(e.runs, 3);
        assert!((e.cost.unwrap() - 1.8).abs() < 1e-9);
        let unknown = estimate(&["triage".into(), "new".into()], 3, &costs);
        assert_eq!(unknown.runs, 6);
        assert_eq!(unknown.cost, None);
        assert_eq!(unknown.agents[1].history, 0);
    }

    #[test]
    fn coordinates_runs_a_few_at_a_time() {
        let dir = tempfile::tempdir().unwrap();
        let conn = crate::db::open(&dir.path().join("t.db")).unwrap();
        let id = create(
            &conn,
            "agents",
            "triage",
            &["triage".into(), "triage-opus".into()],
            &[test("t1", "DE-1"), test("t2", "DE-2")],
            2,
            Some(1.2),
        )
        .unwrap();
        let order: Vec<(String, String)> = pairs(&conn, &id)
            .unwrap()
            .iter()
            .map(|p| (p.test.id.clone(), p.agent_id.clone()))
            .collect();
        assert_eq!(
            order,
            [
                ("t1".into(), "triage".into()),
                ("t1".into(), "triage-opus".into()),
                ("t2".into(), "triage".into()),
                ("t2".into(), "triage-opus".into())
            ]
        );

        // Starts are faked as runs recorded as running; one start fails.
        let mut started = Vec::new();
        let mut start = |p: &Pair| -> Result<String, String> {
            if p.position == 1 {
                return Err("No agent triage-opus now.".into());
            }
            let run = insert_running(&conn, &format!("r{}", p.position));
            started.push(run.clone());
            Ok(run)
        };
        assert!(!step(&conn, &id, &mut start).unwrap());
        // r0 started, the failed one recorded, r2 started: two going, the
        // fourth waits.
        let ps = pairs(&conn, &id).unwrap();
        assert_eq!(ps[0].run_id.as_deref(), Some("r0"));
        assert!(ps[1].error.as_deref().unwrap().contains("triage-opus"));
        assert_eq!(ps[2].run_id.as_deref(), Some("r2"));
        assert!(ps[3].run_id.is_none());
        assert!(!step(&conn, &id, &mut start).unwrap(), "no room yet");
        assert!(pairs(&conn, &id).unwrap()[3].run_id.is_none());

        finish(&conn, "r0");
        assert!(!step(&conn, &id, &mut start).unwrap());
        assert_eq!(pairs(&conn, &id).unwrap()[3].run_id.as_deref(), Some("r3"));
        finish(&conn, "r2");
        finish(&conn, "r3");
        assert!(step(&conn, &id, &mut start).unwrap(), "all done");
        assert_eq!(get(&conn, &id).unwrap().unwrap().status, "finished");

        rate(&conn, &id, "r0", 4, Some("clear")).unwrap();
        rate(&conn, &id, "r0", 5, None).unwrap();
        assert_eq!(ratings(&conn, &id).unwrap()["r0"].0, 5);
    }

    #[test]
    fn checks_report_fields_against_the_expected_answer() {
        let expected: BTreeMap<String, String> = [
            ("size".to_string(), "S".to_string()),
            ("cause".to_string(), "Rounding".to_string()),
            ("empty".to_string(), " ".to_string()),
        ]
        .into();
        let checks = check_fields(&expected, "size: s\ncause: Tax rounding\n\n## Summary\n");
        assert_eq!(checks.len(), 2);
        let by = |f: &str| checks.iter().find(|c| c.field == f).unwrap();
        assert!(by("size").matches);
        assert!(!by("cause").matches);
        assert_eq!(by("cause").got.as_deref(), Some("Tax rounding"));
    }

    #[test]
    fn a_pairs_inputs_are_its_client_ticket_and_inputs() {
        let mut t = test("t1", "DE-1");
        t.inputs.insert("notes".into(), "Only iOS".into());
        let i = inputs_for(&t, true);
        assert_eq!(i.params["client"], InputValue::Text("ACME".into()));
        assert_eq!(i.params["target"], InputValue::Text("DE-1".into()));
        assert_eq!(i.params["in_notes"], InputValue::Text("Only iOS".into()));
        assert!(!inputs_for(&t, false).params.contains_key("target"));
    }
}
