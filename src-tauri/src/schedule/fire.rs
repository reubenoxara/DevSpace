//! `DevSpace __schedule <id> --db <path>`: what a schedule's LaunchAgent runs.
//! It reads the schedule, finds its tool by scanning the workspace folders,
//! reads the login shell's environment and starts the run the same way the app
//! does (a detached runner), with the `schedule` trigger. Whatever happens is
//! one line in the schedule's log, and a problem that stops the run is also a
//! failed run in history, so it isn't missed.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::Connection;

use super::launchd::SCHEDULE_ARG;
use crate::db;
use crate::manifest::scan;
use crate::runs::{self, Run, Trigger, launch};
use crate::shell_env::ShellEnv;
use crate::workspaces;

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Started(String),
    /// The previous run from this schedule is still going.
    Skipped,
    /// It couldn't run; recorded as a failed run with this id.
    Failed {
        run_id: String,
        reason: String,
    },
    /// Deleted or turned off since its agent was written.
    NotActive,
}

/// Entry point for `DevSpace __schedule <id> --db <path>`. Returns the exit code.
pub fn main(args: &[String]) -> i32 {
    let (id, db_path) = match args {
        [id, flag, db] if flag == "--db" => (id, db),
        _ => {
            eprintln!("usage: DevSpace {SCHEDULE_ARG} <schedule id> --db <path>");
            return 2;
        }
    };
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(e) => {
            log(&format!("can't find the DevSpace binary: {e}"));
            return 1;
        }
    };
    match fire(Path::new(db_path), id, &exe, None) {
        Ok(Outcome::Started(run)) => log(&format!("started run {run}")),
        Ok(Outcome::Skipped) => log("skipped: the previous run is still going"),
        Ok(Outcome::Failed { run_id, reason }) => {
            log(&format!("run {run_id} failed: {reason}"));
            return 1;
        }
        Ok(Outcome::NotActive) => log("not run: the schedule is off or deleted"),
        Err(e) => {
            log(&format!("error: {e}"));
            return 1;
        }
    }
    0
}

fn log(line: &str) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    println!("[{now}] {line}");
}

/// Fires schedule `id`. `shell_env` is read from the login shell when `None`.
pub fn fire(
    db_path: &Path,
    id: &str,
    exe: &Path,
    shell_env: Option<BTreeMap<String, String>>,
) -> Result<Outcome, String> {
    let conn = db::open(db_path).map_err(|e| format!("couldn't open the database: {e}"))?;
    let Some(schedule) = super::get(&conn, id).map_err(|e| e.to_string())? else {
        return Ok(Outcome::NotActive);
    };
    if !schedule.enabled {
        return Ok(Outcome::NotActive);
    }
    runs::reconcile(&conn).map_err(|e| e.to_string())?;
    if schedule.skip_if_running
        && super::has_unfinished_run(&conn, id).map_err(|e| e.to_string())?
    {
        super::mark_skipped(&conn, id).map_err(|e| e.to_string())?;
        return Ok(Outcome::Skipped);
    }

    let runs_dir = db_path.parent().unwrap_or(Path::new(".")).join("runs");
    let fail = |conn: &Connection, tool_name: &str, reason: String| -> Result<Outcome, String> {
        let run = record_failure(conn, &runs_dir, &schedule, tool_name, &reason)
            .map_err(|e| e.to_string())?;
        Ok(Outcome::Failed {
            run_id: run.id,
            reason,
        })
    };

    let workspaces = workspaces::list(&conn).map_err(|e| e.to_string())?;
    let projects = scan::scan_all(&workspaces);
    let Some(project) = projects
        .iter()
        .find(|p| p.id == schedule.project_id)
        .cloned()
    else {
        return fail(
            &conn,
            &schedule.tool_id,
            missing_project_reason(&projects, &schedule.project_id),
        );
    };
    if !project.errors.is_empty() {
        return fail(
            &conn,
            &schedule.tool_id,
            format!(
                "{}'s manifest has problems: {}",
                project.name,
                project.errors.join("; ")
            ),
        );
    }
    let Some(tool) = project
        .manifest
        .as_ref()
        .and_then(|m| m.tools.iter().find(|t| t.id == schedule.tool_id))
        .cloned()
    else {
        return fail(
            &conn,
            &schedule.tool_id,
            format!("{} has no tool {} now.", project.name, schedule.tool_id),
        );
    };
    if tool.interactive {
        return fail(
            &conn,
            &tool.name,
            "This tool asks questions while it runs, so it can't run on a schedule.".into(),
        );
    }
    if tool.confirm.is_some() && !schedule.confirmed {
        return fail(&conn, &tool.name, "This tool now asks before it runs. Open the schedule and accept its warning to keep it.".into());
    }

    let env = shell_env.unwrap_or_else(|| ShellEnv::default().get());
    let setup = launch::RunnerSetup {
        exe,
        db_path,
        runs_dir: &runs_dir,
        shell_env: &env,
    };
    match launch::start(
        &conn,
        &setup,
        &project,
        &tool,
        schedule.inputs.clone(),
        Trigger::Schedule,
        Some(id),
    ) {
        Ok(run) => Ok(Outcome::Started(run.id)),
        Err(crate::error::AppError::InvalidInputs(errors)) => {
            let detail = errors
                .iter()
                .map(|(k, v)| format!("{k}: {v}"))
                .collect::<Vec<_>>()
                .join("; ");
            fail(
                &conn,
                &tool.name,
                format!("Its inputs don't fit the tool any more ({detail})."),
            )
        }
        Err(e) => fail(&conn, &tool.name, e.to_string()),
    }
}

/// Why no project has the schedule's id. A manifest that couldn't be parsed has
/// no id, but is named after its file (`fp-wf.devspace.json`) or folder, so one
/// named like the project is the likely culprit and its error says why. An
/// unknown field usually means the manifest is newer than the DevSpace that ran
/// the schedule, which is always the installed app.
fn missing_project_reason(projects: &[scan::Project], project_id: &str) -> String {
    let unreadable = projects
        .iter()
        .find(|p| p.manifest.is_none() && p.name == project_id);
    let Some(p) = unreadable else {
        return format!("No manifest has the project {project_id}.");
    };
    let errors = p.errors.join("; ");
    let mut reason = format!(
        "The manifest for {project_id} ({}) couldn't be read: {errors}",
        p.display_manifest_path
    );
    if errors.contains("unknown field") {
        let exe = std::env::current_exe()
            .map(|e| e.display().to_string())
            .unwrap_or_else(|_| "DevSpace".into());
        reason.push_str(&format!(
            ". Schedules run {exe}, which may be older than the manifest: rebuild and reinstall DevSpace."
        ));
    }
    reason
}

/// A failed run in history for a schedule that couldn't start its tool, with
/// the reason in its log too.
fn record_failure(
    conn: &Connection,
    runs_dir: &Path,
    schedule: &super::Schedule,
    tool_name: &str,
    reason: &str,
) -> std::io::Result<Run> {
    let id = runs::new_id();
    let dir: PathBuf = runs_dir.join(&id);
    fs::create_dir_all(&dir)?;
    let log_path = dir.join("output.log");
    fs::write(
        &log_path,
        format!("DevSpace couldn't run this schedule: {reason}\r\n"),
    )?;
    let env = BTreeMap::new();
    let to_io = |e: rusqlite::Error| std::io::Error::other(e.to_string());
    runs::insert(
        conn,
        &id,
        &log_path,
        &runs::NewRun {
            project_id: &schedule.project_id,
            tool_id: &schedule.tool_id,
            tool_name,
            trigger: Trigger::Schedule,
            inputs: &schedule.inputs,
            client: None,
            argv: &[],
            env: &env,
            cwd: runs_dir,
            redact_files: &[],
            interactive: false,
            schedule_id: Some(&schedule.id),
        },
    )
    .map_err(to_io)?;
    runs::mark_ended(conn, &id, None, Some(reason)).map_err(to_io)?;
    runs::get(conn, &id)
        .map_err(to_io)?
        .ok_or_else(|| std::io::Error::other("run vanished"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runs::RunStatus;
    use crate::schedule::{self, Shape};

    struct Fixture {
        dir: tempfile::TempDir,
        db_path: PathBuf,
    }

    /// A workspace with one manifest whose tool echoes its argument.
    fn setup(tool_extra: &str) -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let tools = dir.path().join("ws/echoer");
        fs::create_dir_all(&tools).unwrap();
        fs::write(
            tools.join("devspace.json"),
            format!(
                r#"{{"id":"echoer","name":"Echoer","tools":[{{"id":"say","name":"Say","kind":"script",
                    "command":["/bin/echo","{{word}}"],
                    "params":[{{"name":"word","type":"string","required":true}}]{tool_extra}}}]}}"#
            ),
        )
        .unwrap();
        let data = dir.path().join("data");
        fs::create_dir_all(data.join("runs")).unwrap();
        let db_path = data.join("devspace.db");
        let conn = db::open(&db_path).unwrap();
        workspaces::add(&conn, &dir.path().join("ws"), Path::new("/no-home")).unwrap();
        Fixture { dir, db_path }
    }

    fn add_schedule(f: &Fixture, word: &str) -> String {
        let conn = db::open(&f.db_path).unwrap();
        let mut input = schedule::tests::input(Shape::Daily {
            hour: 8,
            minute: 30,
        });
        input.project_id = "echoer".into();
        input.tool_id = "say".into();
        input.inputs =
            serde_json::from_value(serde_json::json!({ "params": { "word": word } })).unwrap();
        schedule::save(&conn, &input).unwrap()
    }

    fn exe() -> PathBuf {
        // The test binary can't act as the runner, so runs it starts end lost
        // or failed; these tests check what fire records, not the run itself.
        PathBuf::from("/usr/bin/true")
    }

    #[test]
    fn starts_a_run_with_the_schedule_trigger() {
        let f = setup("");
        let id = add_schedule(&f, "hello");
        let env: BTreeMap<String, String> = std::env::vars().collect();

        let outcome = fire(&f.db_path, &id, &exe(), Some(env)).unwrap();
        let Outcome::Started(run_id) = outcome else {
            panic!("{outcome:?}");
        };
        let conn = db::open(&f.db_path).unwrap();
        let run = runs::get(&conn, &run_id).unwrap().unwrap();
        assert_eq!(run.trigger, Trigger::Schedule);
        assert_eq!(run.schedule_id.as_deref(), Some(id.as_str()));
        assert_eq!(run.argv, ["/bin/echo", "hello"]);
        assert_eq!(schedule::last_run(&conn, &id).unwrap().unwrap().id, run_id);
        let _ = &f.dir;
    }

    #[test]
    fn skips_while_the_last_run_is_going() {
        let f = setup("");
        let id = add_schedule(&f, "hello");
        let conn = db::open(&f.db_path).unwrap();
        // A run from this schedule whose runner is this (live) test process.
        let env = BTreeMap::new();
        runs::insert(
            &conn,
            "going",
            &f.db_path,
            &runs::NewRun {
                project_id: "echoer",
                tool_id: "say",
                tool_name: "Say",
                trigger: Trigger::Schedule,
                inputs: &Default::default(),
                client: None,
                argv: &[],
                env: &env,
                cwd: f.dir.path(),
                redact_files: &[],
                interactive: false,
                schedule_id: Some(&id),
            },
        )
        .unwrap();
        runs::set_runner_pid(&conn, "going", std::process::id()).unwrap();

        assert_eq!(
            fire(&f.db_path, &id, &exe(), Some(BTreeMap::new())).unwrap(),
            Outcome::Skipped
        );
        assert!(
            schedule::get(&conn, &id)
                .unwrap()
                .unwrap()
                .last_skipped_at
                .is_some()
        );

        // Without the option it runs anyway.
        let mut s = schedule::get(&conn, &id).unwrap().unwrap();
        s.skip_if_running = false;
        let mut input = schedule::tests::input(s.shape.clone());
        input.id = Some(id.clone());
        input.project_id = s.project_id;
        input.tool_id = s.tool_id;
        input.inputs = s.inputs;
        input.skip_if_running = false;
        schedule::save(&conn, &input).unwrap();
        assert!(matches!(
            fire(&f.db_path, &id, &exe(), Some(BTreeMap::new())).unwrap(),
            Outcome::Started(_)
        ));
    }

    #[test]
    fn records_why_it_couldnt_run() {
        let f = setup("");
        let conn = db::open(&f.db_path).unwrap();

        // Inputs that no longer fit: the required word is empty.
        let id = add_schedule(&f, "");
        let Outcome::Failed { run_id, reason } =
            fire(&f.db_path, &id, &exe(), Some(BTreeMap::new())).unwrap()
        else {
            panic!();
        };
        assert!(reason.contains("inputs don't fit"), "{reason}");
        let run = runs::get(&conn, &run_id).unwrap().unwrap();
        assert_eq!(
            (run.status, run.trigger),
            (RunStatus::Failed, Trigger::Schedule)
        );
        assert!(
            fs::read_to_string(&run.log_path)
                .unwrap()
                .contains("inputs don't fit")
        );

        // A tool that's gone.
        let id = add_schedule(&f, "x");
        conn.execute("UPDATE schedules SET tool_id = 'gone' WHERE id = ?1", [&id])
            .unwrap();
        let outcome = fire(&f.db_path, &id, &exe(), Some(BTreeMap::new())).unwrap();
        assert!(
            matches!(outcome, Outcome::Failed { reason, .. } if reason.contains("no tool gone"))
        );

        // Turned off, or deleted.
        schedule::set_enabled(&conn, &id, false).unwrap();
        assert_eq!(
            fire(&f.db_path, &id, &exe(), None).unwrap(),
            Outcome::NotActive
        );
        assert_eq!(
            fire(&f.db_path, "nope", &exe(), None).unwrap(),
            Outcome::NotActive
        );
    }

    #[test]
    fn says_why_a_manifest_it_cant_read_has_no_project() {
        let f = setup(r#","fromTheFuture":true"#);
        let id = add_schedule(&f, "x");
        let Outcome::Failed { reason, .. } =
            fire(&f.db_path, &id, &exe(), Some(BTreeMap::new())).unwrap()
        else {
            panic!();
        };
        assert!(
            reason.contains("manifest for echoer")
                && reason.contains("unknown field `fromTheFuture`"),
            "{reason}"
        );
        assert!(
            reason.contains("rebuild and reinstall DevSpace"),
            "{reason}"
        );
    }

    #[test]
    fn wont_run_a_tool_that_now_asks_first() {
        let f = setup(r#","confirm":"Deletes things.""#);
        let id = add_schedule(&f, "x");
        let outcome = fire(&f.db_path, &id, &exe(), Some(BTreeMap::new())).unwrap();
        assert!(
            matches!(outcome, Outcome::Failed { reason, .. } if reason.contains("asks before it runs"))
        );
    }

    /// Fires a schedule through the real launchd: loads a temporary agent
    /// (plist in a temp folder, not ~/Library/LaunchAgents) that runs the built
    /// binary, kickstarts it, waits for the run to succeed, then unloads it.
    /// `cargo build && cargo test real_launchd -- --ignored --nocapture`
    #[test]
    #[ignore = "loads a temporary job into launchd"]
    fn real_launchd() {
        use crate::schedule::launchd::{Agents, Launchctl, PlistEnv, System, label};
        use std::time::{Duration, Instant};

        let exe = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/debug/devspace");
        assert!(exe.exists(), "cargo build first");
        let f = setup("");
        let id = add_schedule(&f, "from-launchd");
        let conn = db::open(&f.db_path).unwrap();
        let s = schedule::get(&conn, &id).unwrap().unwrap();
        let agents = Agents {
            dir: f.dir.path().join("LaunchAgents"),
            logs_dir: f.dir.path().join("schedules"),
            exe: exe.clone(),
            db_path: f.db_path.clone(),
            launchctl: Box::new(System),
        };
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
        let env = PlistEnv {
            path: std::env::var("PATH").unwrap(),
            shell,
            home: std::env::var("HOME").unwrap(),
        };
        agents.apply(&s, &env).unwrap();
        let result = (|| {
            assert!(System.is_loaded(&label(&id)), "not loaded");
            agents.run_now(&id).unwrap();
            let deadline = Instant::now() + Duration::from_secs(30);
            loop {
                if let Some(run) = schedule::last_run(&conn, &id).unwrap()
                    && run.status.is_finished()
                {
                    return run;
                }
                assert!(
                    Instant::now() < deadline,
                    "no finished run; log: {}",
                    fs::read_to_string(agents.log_path(&id)).unwrap_or_default()
                );
                std::thread::sleep(Duration::from_millis(200));
            }
        })();
        agents.remove(&id).unwrap();
        assert!(!System.is_loaded(&label(&id)));

        println!(
            "run {} {:?} trigger {:?} exit {:?}",
            result.id, result.status, result.trigger, result.exit_code
        );
        println!(
            "schedule log: {}",
            fs::read_to_string(agents.log_path(&id))
                .unwrap_or_default()
                .trim()
        );
        assert_eq!(result.status, RunStatus::Succeeded);
        assert_eq!(result.trigger, Trigger::Schedule);
        assert!(
            fs::read_to_string(&result.log_path)
                .unwrap()
                .contains("from-launchd")
        );
    }
}
