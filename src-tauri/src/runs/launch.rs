//! The app's side of a run: starting the detached runner, stopping it,
//! streaming its log to the run view and passing keystrokes to it.
//!
//! [`start`] checks the inputs with `manifest::command::build` (the same
//! function as the Run form's preview), records the run and starts the runner
//! in its own session (`setsid`), so quitting DevSpace never kills a job.
//! [`stream`] sends the log as base64 chunks and status changes over a Tauri
//! channel until the run view closes; reopening the app reattaches to a run
//! that's still going. [`stop`] sends `SIGTERM` to the process group, then
//! `SIGKILL` after 10 seconds.

use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine;
use rusqlite::Connection;
use serde::Serialize;
use specta::Type;

use super::pipe::{self, Frame};
use super::runner::{RUNNER_ARG, group_alive, signal_group};
use super::{Run, Trigger};
use crate::error::{AppError, AppResult};
use crate::manifest::Project;
use crate::manifest::command::{self, InputValue, RunInputs};
use crate::manifest::types::{ParamType, Tool};

/// How long a stopped run gets to exit after SIGTERM before it is killed.
const KILL_AFTER: Duration = Duration::from_secs(10);

/// Where a run's runner comes from and what it gets.
pub struct RunnerSetup<'a> {
    /// The DevSpace binary, which runs tools when started as `DevSpace __run`.
    pub exe: &'a Path,
    pub db_path: &'a Path,
    pub runs_dir: &'a Path,
    /// The user's login-shell environment, passed to the runner in memory.
    pub shell_env: &'a BTreeMap<String, String>,
}

/// Validates the inputs, records the run and starts its runner.
pub fn start(
    conn: &Connection,
    setup: &RunnerSetup,
    project: &Project,
    tool: &Tool,
    inputs: RunInputs,
    trigger: Trigger,
    schedule_id: Option<&str>,
) -> AppResult<Run> {
    let manifest = project
        .manifest
        .as_ref()
        .filter(|_| project.errors.is_empty())
        .ok_or_else(|| {
            AppError::Invalid(
                "This tool's manifest has problems. Fix them on the Tools page first.".into(),
            )
        })?;
    let built =
        command::build(tool, &project.client_options, &inputs).map_err(AppError::InvalidInputs)?;

    let root = PathBuf::from(&project.dir);
    let cwd = root.join(tool.cwd.as_deref().unwrap_or("."));
    let redact_files = crate::config::secret_files(project, manifest);
    let client = tool
        .params
        .iter()
        .find(|p| p.kind == ParamType::Client)
        .and_then(|p| inputs.params.get(&p.name))
        .and_then(|v| match v {
            InputValue::Text(t) if !t.trim().is_empty() => Some(t.trim().to_string()),
            _ => None,
        });

    // Only the names of the variables to take from DevSpace's clients are
    // recorded; the runner reads their values when the run starts.
    let mut env = built.env.clone();
    if !tool.env_from_clients.is_empty() {
        env.insert(
            super::runner::FROM_CLIENTS_ENV.into(),
            tool.env_from_clients.join(","),
        );
    }

    let id = super::new_id();
    let run_dir = setup.runs_dir.join(&id);
    fs::create_dir_all(&run_dir)?;
    fs::set_permissions(&run_dir, fs::Permissions::from_mode(0o700))?;
    let log_path = run_dir.join("output.log");

    super::insert(
        conn,
        &id,
        &log_path,
        &super::NewRun {
            project_id: &project.id,
            tool_id: &tool.id,
            tool_name: &tool.name,
            trigger,
            inputs: &inputs,
            client: client.as_deref(),
            argv: &built.argv,
            env: &env,
            cwd: &cwd,
            redact_files: &redact_files,
            interactive: tool.interactive,
            schedule_id,
        },
    )?;

    if let Some(slot) =
        super::slots::account_for(project, manifest, tool, &inputs, client.as_deref())
    {
        super::slots::set_slot(conn, &id, &slot)?;
    }
    super::concurrency::set(conn, &id, &super::concurrency::keys_for(tool, &inputs))?;

    match spawn_runner(setup, &id, &run_dir) {
        Ok(pid) => super::set_runner_pid(conn, &id, pid)?,
        Err(e) => {
            super::mark_ended(
                conn,
                &id,
                None,
                Some(&format!("DevSpace couldn't start the runner: {e}")),
            )?;
        }
    }
    super::get(conn, &id)?.ok_or_else(|| AppError::NotFound(format!("run {id}")))
}

/// Starts `DevSpace __run <id>` in its own session, so it outlives the app.
/// The user's shell environment goes to it in memory, never to disk.
fn spawn_runner(setup: &RunnerSetup, id: &str, run_dir: &Path) -> io::Result<u32> {
    let runner_log = File::create(run_dir.join("runner.log"))?;
    let mut cmd = Command::new(setup.exe);
    cmd.arg(RUNNER_ARG)
        .arg(id)
        .arg("--db")
        .arg(setup.db_path)
        .env_clear()
        .envs(setup.shell_env)
        .env("DEVSPACE_RUNNER", "1")
        .stdin(Stdio::null())
        .stdout(runner_log.try_clone()?)
        .stderr(runner_log);
    // SAFETY: setsid is async-signal-safe and only affects the child.
    unsafe {
        cmd.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = cmd.spawn()?;
    let pid = child.id();
    // Reap it when it exits, so it doesn't linger as a zombie while the app runs.
    thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(pid)
}

/// Asks a run to stop: SIGTERM to its process group, then SIGKILL if it is
/// still going after 10 seconds. Stopping a finished run does nothing.
pub fn stop(conn: &Connection, id: &str) -> AppResult<()> {
    let Some((pgid, runner_pid)) = super::process_ids(conn, id)? else {
        return Ok(());
    };
    super::request_stop(conn, id)?;
    match (pgid, runner_pid) {
        (Some(pgid), _) if pgid > 0 => {
            signal_group(pgid, libc::SIGTERM);
            thread::spawn(move || {
                thread::sleep(KILL_AFTER);
                if group_alive(pgid) {
                    signal_group(pgid, libc::SIGKILL);
                }
            });
        }
        (_, Some(runner)) if super::process_alive(runner) => {
            // Not started yet: the runner sees the signal and ends the run as cancelled.
            // SAFETY: plain signal to one process.
            unsafe { libc::kill(runner, libc::SIGTERM) };
        }
        _ => {
            super::mark_ended(conn, id, None, None)?;
        }
    }
    Ok(())
}

/// What the run view receives while a run is open.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RunEvent {
    /// New bytes from the log, base64-encoded (terminal output isn't always valid UTF-8).
    Output { data: String },
    /// The run's status changed, including once at the start.
    Status { run: Box<Run> },
}

/// Open log streams, so the run view can stop its stream when it closes.
#[derive(Default)]
pub struct Streams {
    next: AtomicU32,
    open: Mutex<HashMap<u32, Arc<AtomicBool>>>,
}

impl Streams {
    fn open(&self) -> (u32, Arc<AtomicBool>) {
        let token = self.next.fetch_add(1, Ordering::Relaxed);
        let cancelled = Arc::new(AtomicBool::new(false));
        if let Ok(mut open) = self.open.lock() {
            open.insert(token, cancelled.clone());
        }
        (token, cancelled)
    }

    pub fn cancel(&self, token: u32) {
        if let Ok(mut open) = self.open.lock()
            && let Some(flag) = open.remove(&token)
        {
            flag.store(true, Ordering::SeqCst);
        }
    }
}

/// Sends the run's log from the start and then as it grows, plus status
/// changes, until the run has ended and the log is fully sent, the stream is
/// cancelled, or `send` fails. Returns the token that cancels it.
pub fn stream(
    streams: &Streams,
    db_path: PathBuf,
    id: String,
    send: impl Fn(RunEvent) -> bool + Send + 'static,
) -> u32 {
    let (token, cancelled) = streams.open();
    thread::spawn(move || {
        let Ok(conn) = crate::db::open(&db_path) else {
            return;
        };
        let mut file: Option<File> = None;
        let mut last_status = None;
        let mut last_check = Instant::now() - Duration::from_secs(1);
        let mut finished = false;
        let mut buf = vec![0u8; 64 * 1024];

        loop {
            if cancelled.load(Ordering::SeqCst) {
                return;
            }
            let mut read_any = false;
            if file.is_none() {
                file = super::get(&conn, &id)
                    .ok()
                    .flatten()
                    .and_then(|r| File::open(r.log_path).ok());
            }
            if let Some(f) = file.as_mut() {
                while let Ok(n) = f.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    read_any = true;
                    let data = base64::engine::general_purpose::STANDARD.encode(&buf[..n]);
                    if !send(RunEvent::Output { data }) {
                        return;
                    }
                }
            }

            if finished && !read_any {
                return;
            }
            if last_check.elapsed() >= Duration::from_millis(250) {
                last_check = Instant::now();
                let _ = super::reconcile(&conn);
                match super::get(&conn, &id) {
                    Ok(Some(run)) => {
                        if last_status != Some(run.status) {
                            last_status = Some(run.status);
                            finished = run.status.is_finished();
                            if !send(RunEvent::Status { run: Box::new(run) }) {
                                return;
                            }
                        }
                    }
                    _ => return,
                }
            }
            thread::sleep(Duration::from_millis(40));
        }
    });
    token
}

/// Open input pipes, kept so each keystroke doesn't reopen the pipe.
#[derive(Default)]
pub struct InputPipes(Mutex<HashMap<String, File>>);

impl InputPipes {
    pub fn send(&self, run_id: &str, log_path: &Path, frame: &Frame) -> AppResult<()> {
        let mut pipes = self
            .0
            .lock()
            .map_err(|_| AppError::Io("input lock poisoned".into()))?;
        if !pipes.contains_key(run_id) {
            let path = log_path.with_file_name("input.fifo");
            let writer = pipe::open_writer(&path)
                .map_err(|_| AppError::Invalid("This run isn't taking input.".into()))?;
            pipes.insert(run_id.to_string(), writer);
        }
        let writer = pipes.get_mut(run_id).expect("just inserted");
        if pipe::send(writer, frame).is_err() {
            pipes.remove(run_id);
            return Err(AppError::Invalid(
                "This run isn't taking input any more.".into(),
            ));
        }
        Ok(())
    }

    pub fn forget(&self, run_id: &str) {
        if let Ok(mut pipes) = self.0.lock() {
            pipes.remove(run_id);
        }
    }
}

#[cfg(test)]
mod e2e {
    use super::*;

    /// Runs a real tool through the real binary's runner mode, detached, as the
    /// app does. Needs `cargo build` first and a workspace with manifests:
    /// `DEVSPACE_E2E_WORKSPACE=~/Workspace/oxara cargo test e2e -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn runs_a_real_tool_detached() {
        let workspace =
            std::env::var("DEVSPACE_E2E_WORKSPACE").expect("set DEVSPACE_E2E_WORKSPACE");
        let project_id =
            std::env::var("DEVSPACE_E2E_PROJECT").unwrap_or_else(|_| "chill-cms".into());
        let tool_id = std::env::var("DEVSPACE_E2E_TOOL").unwrap_or_else(|_| "test".into());

        let projects = crate::manifest::scan::scan_all(&[crate::workspaces::Workspace {
            id: 1,
            path: workspace.clone(),
            display_path: workspace,
            added_at: String::new(),
        }]);
        let project = projects
            .into_iter()
            .find(|p| p.id == project_id)
            .expect("project");
        let tool = project
            .manifest
            .as_ref()
            .unwrap()
            .tools
            .iter()
            .find(|t| t.id == tool_id)
            .unwrap()
            .clone();

        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("e2e.db");
        let conn = crate::db::open(&db_path).unwrap();
        let exe = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/debug/devspace");
        let env = crate::shell_env::ShellEnv::default().get();
        let setup = RunnerSetup {
            exe: &exe,
            db_path: &db_path,
            runs_dir: &dir.path().join("runs"),
            shell_env: &env,
        };

        let run = start(
            &conn,
            &setup,
            &project,
            &tool,
            RunInputs::default(),
            Trigger::Manual,
            None,
        )
        .unwrap();
        let runner_pid: i32 = conn
            .query_row(
                "SELECT runner_pid FROM runs WHERE id = ?1",
                [&run.id],
                |r| r.get(0),
            )
            .unwrap();
        // SAFETY: getsid only reads process info.
        assert_eq!(
            unsafe { libc::getsid(runner_pid) },
            runner_pid,
            "runner leads its own session"
        );

        let started = Instant::now();
        let run = loop {
            let r = super::super::get(&conn, &run.id).unwrap().unwrap();
            if r.status.is_finished() {
                break r;
            }
            assert!(started.elapsed() < Duration::from_secs(120), "timed out");
            thread::sleep(Duration::from_millis(200));
        };
        let log = fs::read_to_string(&run.log_path).unwrap();
        println!(
            "--- argv: {:?}\n--- status: {:?}, exit {:?}, error {:?}\n--- log:\n{log}",
            run.argv, run.status, run.exit_code, run.error
        );
        assert!(!log.is_empty());
    }
}
