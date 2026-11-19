//! The runner: `DevSpace __run <id> --db <path>`, started detached by the app
//! (or by a schedule's `DevSpace __schedule`, a pipeline's coordinator…). It
//! owns one run from start to finish, so the run
//! survives DevSpace quitting:
//!
//! - waits as `queued` while its concurrency keys are held or, for an agent
//!   run, until it has a slot (`slots.rs`);
//! - starts the command in a PTY; the tool leads its own session, so its pid
//!   is its process group;
//! - writes its output, with secrets masked, to `output.log`;
//! - feeds keystrokes and resizes from `input.fifo` into the PTY;
//! - on SIGTERM/SIGINT/SIGHUP, stops the run's process group;
//! - records the pid, the exit code and how the run ended, then sends the
//!   run's notification (`notify::after_run`).

use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use portable_pty::{CommandBuilder, PtySize, native_pty_system};

use super::RunStatus;
use super::pipe::{self, Frame};
use super::redact::{self, Redactor};
use crate::db;

/// The first argument that switches the DevSpace binary into runner mode.
pub const RUNNER_ARG: &str = "__run";

/// Recorded with a run's environment: the names (never the values) of the
/// variables its tool takes from DevSpace's clients (`envFromClients`),
/// comma-separated. The runner takes it out and sets those it finds: the
/// logins, then, when the tool has a `client` param naming a repo in the store,
/// its client's and its own values, only keys with a value, before env inputs
/// and `setEnv` (which win). The values never reach SQLite, the window or a
/// plist. Node's `process.loadEnvFile` keeps a variable already set, so these
/// win over a script's own `.env`.
pub const FROM_CLIENTS_ENV: &str = "DEVSPACE_ENV_FROM_CLIENTS";

/// How long to wait for the last output after the process exits. Longer only
/// if a background process it started keeps the terminal open.
const DRAIN_TIMEOUT: Duration = Duration::from_secs(3);
/// How often a queued agent run checks whether it may start.
const QUEUE_POLL: Duration = Duration::from_secs(2);

/// Entry point for `DevSpace __run <id> --db <path>`. Returns the exit code.
pub fn main(args: &[String]) -> i32 {
    let (id, db_path) = match args {
        [id, flag, db] if flag == "--db" => (id, db),
        _ => {
            eprintln!("usage: DevSpace {RUNNER_ARG} <run id> --db <path>");
            return 2;
        }
    };
    let code = match execute(Path::new(db_path), id) {
        Ok(_) => 0,
        Err(err) => {
            eprintln!("run {id}: {err}");
            1
        }
    };
    // The run has ended and is recorded; tell the user if they asked to be told.
    if let Ok(conn) = db::open(Path::new(db_path))
        && let Err(e) = crate::notify::after_run(&conn, id)
    {
        eprintln!("run {id}: couldn't send its notification: {e}");
    }
    code
}

pub fn execute(db_path: &Path, id: &str) -> Result<RunStatus, String> {
    // Registered first so a stop that arrives while starting isn't lost.
    let stop = Arc::new(AtomicBool::new(false));
    for signal in [
        signal_hook::consts::SIGTERM,
        signal_hook::consts::SIGINT,
        signal_hook::consts::SIGHUP,
    ] {
        signal_hook::flag::register(signal, stop.clone()).map_err(|e| e.to_string())?;
    }

    let conn = db::open(db_path).map_err(|e| format!("couldn't open the database: {e}"))?;
    let spec = super::spec(&conn, id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("no run with id {id}"))?;
    super::set_runner_pid(&conn, id, std::process::id()).map_err(|e| e.to_string())?;

    let run_dir = spec
        .log_path
        .parent()
        .ok_or("the log path has no folder")?
        .to_path_buf();
    let mut log = OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(&spec.log_path)
        .map_err(|e| format!("couldn't open the log: {e}"))?;

    let fail = |log: &mut fs::File, message: String| -> Result<RunStatus, String> {
        let _ = write!(log, "\x1b[31m{message}\x1b[0m\r\n");
        super::mark_ended(&conn, id, None, Some(&message)).map_err(|e| e.to_string())
    };

    if stop.load(Ordering::SeqCst) {
        let _ = super::request_stop(&conn, id);
        return super::mark_ended(&conn, id, None, None).map_err(|e| e.to_string());
    }

    let store = crate::clients::Store::in_data_dir(db_path.parent().unwrap_or(Path::new("/")));

    // An agent run waits, queued, until it fits the limits on agent runs
    // at once and per account, and its account isn't paused. With fail-over
    // on, a runner agent's run on a paused account of DevSpace's moves to
    // another with room, and agent mode is told which.
    let mut said = String::new();
    let mut moved_to: Option<String> = None;
    loop {
        if stop.load(Ordering::SeqCst) {
            let _ = super::request_stop(&conn, id);
            return super::mark_ended(&conn, id, None, None).map_err(|e| e.to_string());
        }
        let now = super::slots::now(&conn).ok();
        let decision = now
            .as_deref()
            .and_then(|now| super::slots::decide(&conn, id, now).ok())
            .unwrap_or(super::slots::Decision::Go);
        if decision == super::slots::Decision::Go {
            break;
        }
        if let (super::slots::Decision::Paused { .. }, Some(now)) = (&decision, &now)
            && let Ok(Some(moved)) = super::slots::fail_over(&conn, id, &store, now)
        {
            let _ = write!(log, "\x1b[2m{}\x1b[0m\r\n", moved.describe());
            moved_to = Some(moved.to);
            said.clear();
            continue;
        }
        // A run holding the key may have died without ending: reconciling
        // marks it lost, so this one doesn't wait for it for ever.
        if matches!(decision, super::slots::Decision::Held { .. }) {
            let _ = super::reconcile(&conn);
        }
        let message = decision.describe();
        if message != said {
            let _ = write!(log, "\x1b[2m{message}\x1b[0m\r\n");
            said = message;
        }
        std::thread::sleep(QUEUE_POLL);
    }

    // Variables the tool takes from DevSpace's clients, read now so a queued
    // run gets the latest; never written anywhere but the tool's environment.
    let mut env = spec.env.clone();
    if let Some(account) = moved_to {
        env.insert(crate::agents::ACCOUNT_ENV.into(), account);
    }
    let from_clients: Vec<String> = env
        .remove(FROM_CLIENTS_ENV)
        .map(|keys| {
            keys.split(',')
                .filter(|k| !k.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let client_env =
        match crate::clients::env_for_run(&store, &from_clients, spec.client.as_deref()) {
            Ok(env) => env,
            Err(e) => {
                return fail(
                    &mut log,
                    format!("DevSpace couldn't read its clients' settings: {e}"),
                );
            }
        };
    if !client_env.is_empty() {
        let keys: Vec<&str> = client_env.keys().map(String::as_str).collect();
        let _ = write!(
            log,
            "\x1b[2mFrom DevSpace's clients: {}\x1b[0m\r\n",
            keys.join(", ")
        );
    }

    // Every secret in DevSpace's clients is masked in every run's output.
    let mut secrets = redact::secrets_from_env(std::env::vars());
    secrets.extend(redact::secrets_from_files(&spec.redact_files));
    secrets.extend(redact::secrets_from_files(&store.files()));
    secrets.extend(redact::secrets_from_env(client_env.clone()));
    let report_redactor = Redactor::new(secrets.clone());
    let redactor = Redactor::new(secrets);

    let fifo_path = run_dir.join("input.fifo");
    let _ = fs::remove_file(&fifo_path);
    if let Err(e) = pipe::create(&fifo_path) {
        return fail(
            &mut log,
            format!("DevSpace couldn't create the input pipe: {e}"),
        );
    }

    let size = PtySize {
        rows: 32,
        cols: 120,
        pixel_width: 0,
        pixel_height: 0,
    };
    let pty = match native_pty_system().openpty(size) {
        Ok(pty) => pty,
        Err(e) => return fail(&mut log, format!("DevSpace couldn't open a terminal: {e}")),
    };

    let mut cmd = CommandBuilder::from_argv(spec.argv.iter().map(OsString::from).collect());
    cmd.cwd(&spec.cwd);
    cmd.env_clear();
    for (k, v) in std::env::vars().filter(|(k, _)| !k.starts_with("DEVSPACE_")) {
        cmd.env(k, v);
    }
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    for (k, v) in client_env.iter().chain(&env) {
        cmd.env(k, v);
    }
    // Every run can leave a report in its folder: a runner agent keeps a copy
    // of its own there, and a script's `report.md` gives its pipeline step's
    // fields.
    cmd.env(crate::agents::run::RUN_DIR_ENV, &run_dir);

    let program = spec.argv.first().cloned().unwrap_or_default();
    let mut child = match pty.slave.spawn_command(cmd) {
        Ok(child) => child,
        Err(e) => {
            let _ = fs::remove_file(&fifo_path);
            return fail(
                &mut log,
                format!("DevSpace couldn't start `{program}`: {e}"),
            );
        }
    };
    // Close our copy of the terminal's other end, so reading sees end-of-file
    // once the process (and anything it started) has closed theirs.
    drop(pty.slave);

    // The child leads its own session, so its pid is its process group.
    let pgid = child.process_id().unwrap_or(0) as i32;
    super::mark_running(&conn, id, pgid as u32).map_err(|e| e.to_string())?;

    let (drained_tx, drained_rx) = mpsc::channel();
    let mut reader = pty.master.try_clone_reader().map_err(|e| e.to_string())?;
    thread::spawn(move || {
        let mut redactor = redactor;
        let mut buf = [0u8; 8192];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let out = redactor.feed(&buf[..n]);
                    if !out.is_empty() {
                        let _ = log.write_all(&out);
                    }
                }
            }
        }
        let _ = log.write_all(&redactor.finish());
        let _ = log.flush();
        let _ = drained_tx.send(());
    });

    let mut writer = pty.master.take_writer().map_err(|e| e.to_string())?;
    let master = pty.master;
    let input_path = fifo_path.clone();
    thread::spawn(move || {
        let Ok(mut fifo) = pipe::open_reader(&input_path) else {
            return;
        };
        while let Ok(Some(frame)) = Frame::read(&mut fifo) {
            match frame {
                Frame::Input(data) => {
                    let _ = writer.write_all(&data);
                    let _ = writer.flush();
                }
                Frame::Resize { cols, rows } => {
                    let _ = master.resize(PtySize {
                        rows,
                        cols,
                        pixel_width: 0,
                        pixel_height: 0,
                    });
                }
            }
        }
    });

    let finished = Arc::new(AtomicBool::new(false));
    let stop_db = db_path.to_path_buf();
    let stop_id = id.to_string();
    let stop_flag = stop.clone();
    let stop_done = finished.clone();
    thread::spawn(move || {
        while !stop_flag.load(Ordering::SeqCst) {
            if stop_done.load(Ordering::SeqCst) {
                return;
            }
            thread::sleep(Duration::from_millis(100));
        }
        if let Ok(conn) = db::open(&stop_db) {
            let _ = super::request_stop(&conn, &stop_id);
        }
        if pgid > 0 {
            signal_group(pgid, libc::SIGTERM);
        }
    });

    let status = child.wait().map_err(|e| e.to_string())?;
    finished.store(true, Ordering::SeqCst);
    let _ = drained_rx.recv_timeout(DRAIN_TIMEOUT);
    let _ = fs::remove_file(&fifo_path);

    let (code, error) = match status.signal() {
        Some(signal) => (None, Some(format!("Ended by {signal}"))),
        None => (Some(status.exit_code() as i32), None),
    };
    mask_report(&run_dir, &report_redactor);
    super::slots::after_run(&conn, id, &run_dir);
    super::mark_ended(&conn, id, code, error.as_deref()).map_err(|e| e.to_string())
}

/// The most of a run's `report.md` that's kept: what the run page shows.
const MAX_REPORT: u64 = 2 * 1024 * 1024;

/// Masks the secrets in the report the run left in its folder, as its output
/// is, so neither the run page nor a pipeline's fields show one. Anything there
/// that isn't a plain file (a symbolic link to somewhere else) is removed, and a
/// report past 2 MB is cut there.
fn mask_report(run_dir: &Path, redactor: &Redactor) {
    use std::io::Read;
    let path = run_dir.join(crate::agents::run::RUN_REPORT);
    let Ok(meta) = fs::symlink_metadata(&path) else {
        return;
    };
    if !meta.is_file() {
        let _ = if meta.is_dir() {
            fs::remove_dir_all(&path)
        } else {
            fs::remove_file(&path)
        };
        return;
    }
    let mut bytes = Vec::new();
    let read = fs::File::open(&path).and_then(|f| f.take(MAX_REPORT).read_to_end(&mut bytes));
    let masked = match read {
        Ok(_) => redactor.mask_text(&String::from_utf8_lossy(&bytes)),
        Err(_) => String::new(),
    };
    if crate::envfile::write_atomic(&path, &masked, 0o600).is_err() {
        let _ = fs::remove_file(&path);
    }
}

/// Sends `signal` to every process in the group.
pub fn signal_group(pgid: i32, signal: i32) -> bool {
    // SAFETY: kill with a negative pid signals the process group; no memory is touched.
    unsafe { libc::kill(-pgid, signal) == 0 }
}

pub fn group_alive(pgid: i32) -> bool {
    // SAFETY: signal 0 only checks the group exists.
    unsafe { libc::kill(-pgid, 0) == 0 }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    use super::*;
    use crate::manifest::command::RunInputs;
    use crate::runs::{self, NewRun, Trigger};

    struct Fixture {
        _dir: tempfile::TempDir,
        db_path: PathBuf,
        root: PathBuf,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let db_path = root.join("t.db");
        db::open(&db_path).unwrap();
        Fixture {
            _dir: dir,
            db_path,
            root,
        }
    }

    fn script(f: &Fixture, name: &str, body: &str) {
        let path = f.root.join(name);
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    }

    fn create(
        f: &Fixture,
        id: &str,
        argv: &[&str],
        env: &[(&str, &str)],
        redact: &[PathBuf],
    ) -> PathBuf {
        let conn = db::open(&f.db_path).unwrap();
        let run_dir = f.root.join("runs").join(id);
        fs::create_dir_all(&run_dir).unwrap();
        let log = run_dir.join("output.log");
        let argv: Vec<String> = argv.iter().map(|s| s.to_string()).collect();
        let env: BTreeMap<String, String> = env
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        let inputs = RunInputs::default();
        runs::insert(
            &conn,
            id,
            &log,
            &NewRun {
                project_id: "p",
                tool_id: "t",
                tool_name: "T",
                trigger: Trigger::Manual,
                inputs: &inputs,
                client: None,
                argv: &argv,
                env: &env,
                cwd: &f.root,
                redact_files: redact,
                interactive: false,
                schedule_id: None,
            },
        )
        .unwrap();
        log
    }

    /// A runner agent's run on a paused account of DevSpace's: with fail-over
    /// on it moves to a free account and agent mode is told; with nowhere to
    /// go it keeps waiting.
    #[test]
    fn fail_over_moves_a_queued_agent_run_off_a_paused_account() {
        let f = fixture();
        script(&f, "agent.sh", "echo \"account=${CLAUDE_ACCOUNT-unset}\"");
        let store = crate::clients::Store::in_data_dir(&f.root);
        for name in ["work", "spare"] {
            store
                .add_account(name, "sk-ant-oat01-fixture-0001", "2026-11-06")
                .unwrap();
        }
        let conn = db::open(&f.db_path).unwrap();
        runs::slots::set_failover(&conn, true).unwrap();
        runs::slots::pause(&conn, "work", 4_102_444_800).unwrap();
        let agent = f.root.join("agent.sh").to_string_lossy().into_owned();

        let log = create(&f, "moved", &[&agent, "__agent", "triage"], &[], &[]);
        runs::slots::set_slot(&conn, "moved", "work").unwrap();
        assert_eq!(execute(&f.db_path, "moved").unwrap(), RunStatus::Succeeded);
        let out = fs::read_to_string(&log).unwrap();
        assert!(
            out.contains("The work account hit its rate limit (resets at 2100-01-01T00:00:00Z); moved to spare."),
            "{out}"
        );
        assert!(out.contains("account=spare"), "{out}");
        assert_eq!(
            runs::slots::slot_of(&conn, "moved").as_deref(),
            Some("spare")
        );
        assert_eq!(run(&f, "moved").account.as_deref(), Some("spare"));

        // Nowhere to go: it waits on its own account until that resumes.
        runs::slots::pause(&conn, "spare", 4_102_444_800).unwrap();
        let log = create(&f, "stays", &[&agent, "__agent", "triage"], &[], &[]);
        runs::slots::set_slot(&conn, "stays", "work").unwrap();
        let db_path = f.db_path.clone();
        let waiter = std::thread::spawn(move || execute(&db_path, "stays"));
        std::thread::sleep(Duration::from_millis(700));
        assert_eq!(run(&f, "stays").status, RunStatus::Queued);
        assert!(
            fs::read_to_string(&log)
                .unwrap()
                .contains("Paused: the work account")
        );
        runs::slots::resume(&conn, "work").unwrap();
        assert_eq!(waiter.join().unwrap().unwrap(), RunStatus::Succeeded);
        let out = fs::read_to_string(&log).unwrap();
        assert!(
            out.contains("account=unset") && !out.contains("moved to"),
            "{out}"
        );
        assert_eq!(run(&f, "stays").account.as_deref(), Some("work"));
    }

    #[test]
    fn an_agent_run_waits_for_a_slot_then_runs() {
        let f = fixture();
        script(&f, "go.sh", "echo started");
        let conn = db::open(&f.db_path).unwrap();
        runs::slots::set_limits(
            &conn,
            &runs::slots::RunLimits {
                agents: 1,
                per_account: 1,
            },
        )
        .unwrap();
        create(&f, "busy", &["true"], &[], &[]);
        runs::slots::set_slot(&conn, "busy", "work").unwrap();
        conn.execute("UPDATE runs SET status = 'running' WHERE id = 'busy'", [])
            .unwrap();
        let go = f.root.join("go.sh").to_string_lossy().into_owned();
        let log = create(&f, "next", &[&go], &[], &[]);
        runs::slots::set_slot(&conn, "next", "home").unwrap();

        let db_path = f.db_path.clone();
        let waiter = std::thread::spawn(move || execute(&db_path, "next"));
        std::thread::sleep(Duration::from_millis(700));
        assert_eq!(run(&f, "next").status, RunStatus::Queued);
        assert!(
            fs::read_to_string(&log)
                .unwrap()
                .contains("1 agent run is going")
        );
        conn.execute("UPDATE runs SET status = 'succeeded' WHERE id = 'busy'", [])
            .unwrap();
        assert_eq!(waiter.join().unwrap().unwrap(), RunStatus::Succeeded);
        assert!(fs::read_to_string(&log).unwrap().contains("started"));
    }

    fn run(f: &Fixture, id: &str) -> runs::Run {
        db::open(&f.db_path)
            .map(|c| runs::get(&c, id).unwrap().unwrap())
            .unwrap()
    }

    #[test]
    fn runs_a_command_and_records_how_it_ended() {
        let f = fixture();
        script(
            &f,
            "fail.sh",
            "echo \"hello from $(pwd)\"\necho \"max=$MAX\"\nexit 3",
        );
        let log = create(&f, "r1", &["./fail.sh"], &[("MAX", "2")], &[]);

        assert_eq!(execute(&f.db_path, "r1").unwrap(), RunStatus::Failed);

        let output = fs::read_to_string(log).unwrap();
        assert!(
            output.contains(&format!("hello from {}", f.root.display())),
            "{output}"
        );
        assert!(output.contains("max=2"), "{output}");
        let r = run(&f, "r1");
        assert_eq!(r.status, RunStatus::Failed);
        assert_eq!(r.exit_code, Some(3));
        assert!(r.started_at.is_some() && r.ended_at.is_some());
    }

    #[test]
    fn tells_every_run_where_its_folder_is() {
        let f = fixture();
        script(&f, "show.sh", "echo \"dir=[$DEVSPACE_RUN_DIR]\"");
        let agent = create(&f, "r1", &["./show.sh", crate::agents::AGENT_ARG], &[], &[]);
        let tool = create(&f, "r2", &["./show.sh", "other"], &[], &[]);
        execute(&f.db_path, "r1").unwrap();
        execute(&f.db_path, "r2").unwrap();
        for (log, id) in [(agent, "r1"), (tool, "r2")] {
            let dir = f.root.join("runs").join(id);
            assert!(
                fs::read_to_string(log)
                    .unwrap()
                    .contains(&format!("dir=[{}]", dir.display()))
            );
        }
    }

    #[test]
    fn masks_secrets_in_a_scripts_report() {
        let f = fixture();
        script(
            &f,
            "report.sh",
            "printf 'prs: 41 44\\ntoken: %s\\n' \"$MY_TOKEN\" > \"$DEVSPACE_RUN_DIR/report.md\"",
        );
        let secrets = f.root.join("tool.env");
        fs::write(&secrets, "MY_TOKEN=tok-0123456789abc\n").unwrap();
        create(
            &f,
            "r1",
            &["./report.sh"],
            &[("MY_TOKEN", "tok-0123456789abc")],
            &[secrets],
        );
        execute(&f.db_path, "r1").unwrap();
        let path = f.root.join("runs/r1/report.md");
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("prs: 41 44"), "{text}");
        assert!(!text.contains("tok-0123456789abc"), "{text}");
        let mode =
            std::os::unix::fs::PermissionsExt::mode(&fs::metadata(&path).unwrap().permissions());
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn removes_a_report_that_links_elsewhere() {
        let f = fixture();
        let elsewhere = f.root.join("elsewhere.md");
        fs::write(&elsewhere, "status: done\n").unwrap();
        script(
            &f,
            "link.sh",
            &format!(
                "ln -s '{}' \"$DEVSPACE_RUN_DIR/report.md\"",
                elsewhere.display()
            ),
        );
        create(&f, "r1", &["./link.sh"], &[], &[]);
        execute(&f.db_path, "r1").unwrap();
        assert!(fs::symlink_metadata(f.root.join("runs/r1/report.md")).is_err());
        assert_eq!(fs::read_to_string(elsewhere).unwrap(), "status: done\n");
    }

    #[test]
    fn sets_only_the_keys_devspaces_clients_have_and_masks_them() {
        let f = fixture();
        // DevSpace's clients beside the database, as in the data folder.
        let store = f.root.join("clients");
        fs::create_dir_all(&store).unwrap();
        fs::write(
            store.join("logins.env"),
            "JIRA_EMAIL=me@example.com\nJIRA_API_TOKEN='tok-shared-0123456'\nFIGMA_TOKEN=\nNOT_ASKED=nope-123456\n",
        )
        .unwrap();
        // Clients' and repos' files and Claude accounts are masked too.
        for (rel, text) in [
            ("Acme/Acme_Api.env", "SLACK_TOKEN='xoxb-only-in-acme-99'\n"),
            ("Chill/client.env", "FIGMA_TOKEN='fig-in-a-client-77'\n"),
            (
                "Chill/Chill_Web.env",
                "DATABASE_URL='postgres://u:pw-in-a-repo-88@db/x'\n",
            ),
            (
                "claude-accounts/work.env",
                "CLAUDE_CODE_OAUTH_TOKEN='sk-ant-oat-fixture-66'\n",
            ),
        ] {
            fs::create_dir_all(store.join(rel).parent().unwrap()).unwrap();
            fs::write(store.join(rel), text).unwrap();
        }
        script(
            &f,
            "show.sh",
            "echo \"email=$JIRA_EMAIL token=$JIRA_API_TOKEN figma=${FIGMA_TOKEN-unset} other=${NOT_ASKED-unset} keys=${DEVSPACE_ENV_FROM_CLIENTS-gone} kept=$KEPT\"; echo xoxb-only-in-acme-99 fig-in-a-client-77 postgres://u:pw-in-a-repo-88@db/x sk-ant-oat-fixture-66",
        );
        let log = create(
            &f,
            "r1",
            &["./show.sh"],
            &[
                (FROM_CLIENTS_ENV, "JIRA_EMAIL,JIRA_API_TOKEN,FIGMA_TOKEN"),
                ("KEPT", "yes"),
            ],
            &[],
        );

        assert_eq!(execute(&f.db_path, "r1").unwrap(), RunStatus::Succeeded);
        let output = fs::read_to_string(log).unwrap();
        assert!(
            output.contains("From DevSpace's clients: JIRA_API_TOKEN, JIRA_EMAIL"),
            "{output}"
        );
        assert!(
            output.contains(
                "email=me@example.com token=•••• figma=unset other=unset keys=gone kept=yes"
            ),
            "{output}"
        );
        assert!(!output.contains("tok-shared-0123456"));
        // Every secret in DevSpace's clients is masked, asked for or not.
        assert!(!output.contains("xoxb-only-in-acme-99"), "{output}");
        for secret in [
            "fig-in-a-client-77",
            "pw-in-a-repo-88",
            "sk-ant-oat-fixture-66",
        ] {
            assert!(!output.contains(secret), "{secret}: {output}");
        }
        // Only the names were recorded.
        let conn = db::open(&f.db_path).unwrap();
        let env: String = conn
            .query_row("SELECT env_json FROM runs WHERE id = 'r1'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert!(!env.contains("tok-shared") && !env.contains("me@example.com"));
    }

    #[test]
    fn masks_secrets_from_dotenv_files() {
        let f = fixture();
        fs::write(f.root.join(".env"), "JIRA_API_TOKEN='tok-abcdef123'\n").unwrap();
        script(&f, "leak.sh", "echo token is tok-abcdef123");
        let log = create(&f, "r1", &["./leak.sh"], &[], &[f.root.join(".env")]);

        assert_eq!(execute(&f.db_path, "r1").unwrap(), RunStatus::Succeeded);
        let output = fs::read_to_string(log).unwrap();
        assert!(output.contains("token is ••••"), "{output}");
        assert!(!output.contains("tok-abcdef123"));
    }

    #[test]
    fn reports_a_program_that_cannot_start() {
        let f = fixture();
        let log = create(&f, "r1", &["./missing.sh"], &[], &[]);

        assert_eq!(execute(&f.db_path, "r1").unwrap(), RunStatus::Failed);
        let r = run(&f, "r1");
        assert!(
            r.error
                .as_deref()
                .unwrap()
                .contains("couldn't start `./missing.sh`"),
            "{:?}",
            r.error
        );
        assert!(fs::read_to_string(log).unwrap().contains("couldn't start"));
    }

    #[test]
    fn takes_input_through_the_pipe() {
        let f = fixture();
        script(
            &f,
            "ask.sh",
            "printf 'Create it? '\nread answer\necho \"you said $answer\"",
        );
        let log = create(&f, "r1", &["./ask.sh"], &[], &[]);

        let db_path = f.db_path.clone();
        let handle = thread::spawn(move || execute(&db_path, "r1"));
        let fifo = log.parent().unwrap().join("input.fifo");
        let mut writer = wait_for(|| pipe::open_writer(&fifo).ok());
        wait_for(|| {
            fs::read_to_string(&log)
                .ok()
                .filter(|o| o.contains("Create it?"))
        });
        pipe::send(&mut writer, &Frame::Input(b"c\r".to_vec())).unwrap();

        assert_eq!(handle.join().unwrap().unwrap(), RunStatus::Succeeded);
        assert!(fs::read_to_string(&log).unwrap().contains("you said c"));
    }

    #[test]
    fn stopping_kills_the_whole_process_group() {
        let f = fixture();
        // A background child, as tools that start servers or watchers do.
        script(&f, "slow.sh", "sleep 30 &\necho started\nwait");
        let log = create(&f, "r1", &["./slow.sh"], &[], &[]);

        let db_path = f.db_path.clone();
        let handle = thread::spawn(move || execute(&db_path, "r1"));
        wait_for(|| {
            fs::read_to_string(&log)
                .ok()
                .filter(|o| o.contains("started"))
        });

        let conn = db::open(&f.db_path).unwrap();
        let (pgid, _) = runs::process_ids(&conn, "r1").unwrap().unwrap();
        let pgid = pgid.unwrap();
        runs::request_stop(&conn, "r1").unwrap();
        assert!(signal_group(pgid, libc::SIGTERM));

        assert_eq!(handle.join().unwrap().unwrap(), RunStatus::Cancelled);
        wait_for(|| (!group_alive(pgid)).then_some(()));
    }

    fn wait_for<T>(mut f: impl FnMut() -> Option<T>) -> T {
        for _ in 0..200 {
            if let Some(v) = f() {
                return v;
            }
            thread::sleep(Duration::from_millis(25));
        }
        panic!("timed out");
    }
}
