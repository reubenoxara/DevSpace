//! `DevSpace __pipeline <id> --db <path>`: drives one pipeline run. Every few
//! seconds it records steps whose runs ended, starts the steps that are ready
//! (each a normal detached run), and leaves gates waiting. It exits once
//! nothing is running: when the pipeline is over, or every remaining step
//! waits for Continue, which starts it again. A lock file keeps it to one
//! coordinator per pipeline run.

use std::collections::BTreeMap;
use std::fs;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::Connection;

use super::{
    Fields, PipelineRun, PipelineStatus, Step, StepStatus, get_run, run_inputs, set_status,
    set_step,
};
use crate::manifest::command::RunInputs;
use crate::manifest::types::Tool;
use crate::runs::{Run, RunStatus};

pub const PIPELINE_ARG: &str = "__pipeline";

/// What the coordinator does outside the pipeline's own records.
pub trait Ops {
    /// A step's tool, as its project's manifest has it now.
    fn tool(&mut self, project_id: &str, tool_id: &str) -> Option<Tool>;
    /// Starts a step's run, returning its id.
    fn start(&mut self, step: &Step, tool: &Tool, inputs: RunInputs) -> Result<String, String>;
    fn run(&mut self, run_id: &str) -> Option<Run>;
    /// Says a step is waiting for Continue.
    fn notify_waiting(&mut self, pipeline: &PipelineRun, step: &Step, tool: &Tool);
}

/// One pass over a pipeline run. Returns whether the coordinator can stop.
pub fn tick(conn: &Connection, id: &str, ops: &mut dyn Ops) -> rusqlite::Result<bool> {
    let Some(mut run) = get_run(conn, id)? else {
        return Ok(true);
    };
    if run.status.is_over() {
        return Ok(true);
    }

    // Steps whose runs ended, and what every finished step offers.
    let mut fields: BTreeMap<String, Fields> = BTreeMap::new();
    for s in &mut run.steps {
        let Some(run_id) = s.run_id.clone() else {
            continue;
        };
        if !matches!(s.status, StepStatus::Running | StepStatus::Succeeded) {
            continue;
        }
        match ops.run(&run_id) {
            Some(r) if matches!(r.status, RunStatus::Queued | RunStatus::Running) => {}
            Some(r) => {
                if s.status == StepStatus::Running {
                    let (status, reason) = match r.status {
                        RunStatus::Succeeded => (StepStatus::Succeeded, None),
                        RunStatus::Cancelled => (StepStatus::Failed, Some("Its run was stopped.")),
                        RunStatus::Lost => (StepStatus::Failed, Some("Its run was lost.")),
                        _ => (StepStatus::Failed, Some("Its run failed.")),
                    };
                    set_step(conn, id, &s.step_id, status, Some(&run_id), reason)?;
                    s.status = status;
                }
                if s.status == StepStatus::Succeeded {
                    fields.insert(s.step_id.clone(), super::fields_of(&r));
                }
            }
            None if s.status == StepStatus::Running => {
                set_step(
                    conn,
                    id,
                    &s.step_id,
                    StepStatus::Failed,
                    Some(&run_id),
                    Some("Its run is gone."),
                )?;
                s.status = StepStatus::Failed;
            }
            None => {}
        }
    }

    // Steps that can start, in order, so a step that's passed over passes
    // over the steps after it in the same pass.
    let order: Vec<Step> = match super::order(&run.def) {
        Ok(o) => o.into_iter().cloned().collect(),
        Err(_) => {
            set_status(conn, id, PipelineStatus::Failed)?;
            return Ok(true);
        }
    };
    for step in &order {
        let status_of = |sid: &str, run: &PipelineRun| {
            run.steps
                .iter()
                .find(|s| s.step_id == sid)
                .map(|s| s.status)
        };
        let Some(state) = run.steps.iter().find(|s| s.step_id == step.id).cloned() else {
            continue;
        };
        if !matches!(state.status, StepStatus::Pending | StepStatus::Waiting) {
            continue;
        }
        let set = |run: &mut PipelineRun,
                   status: StepStatus,
                   step_run: Option<&str>,
                   reason: Option<&str>|
         -> rusqlite::Result<()> {
            set_step(conn, id, &step.id, status, step_run, reason)?;
            if let Some(s) = run.steps.iter_mut().find(|s| s.step_id == step.id) {
                s.status = status;
            }
            Ok(())
        };
        if let Some(stuck) = step.after.iter().find(|a| {
            matches!(
                status_of(a, &run),
                Some(StepStatus::Failed | StepStatus::NotRun)
            )
        }) {
            set(
                &mut run,
                StepStatus::NotRun,
                None,
                Some(&format!("{stuck} didn't finish.")),
            )?;
            continue;
        }
        if !step
            .after
            .iter()
            .all(|a| status_of(a, &run).is_none_or(StepStatus::lets_others_go))
        {
            continue;
        }
        if let Some(c) = &step.gate.condition {
            let got = fields.get(&c.step).and_then(|f| f.get(&c.field));
            if !c.passes(got.map(String::as_str)) {
                let reason = format!(
                    "{}'s {} is {}, so the condition didn't pass.",
                    c.step,
                    c.field,
                    got.map_or("missing".to_string(), |g| format!("\"{g}\""))
                );
                set(&mut run, StepStatus::NotRun, None, Some(&reason))?;
                continue;
            }
        }
        let Some(tool) = ops.tool(&step.project_id, &step.tool_id) else {
            let reason = format!(
                "There's no tool {} in {} now.",
                step.tool_id, step.project_id
            );
            set(&mut run, StepStatus::Failed, None, Some(&reason))?;
            continue;
        };
        if tool.interactive {
            set(
                &mut run,
                StepStatus::Failed,
                None,
                Some("This tool asks questions while it runs."),
            )?;
            continue;
        }
        let inputs = match run_inputs(step, &tool, &run.inputs, &fields) {
            Ok(i) => i,
            Err(e) => {
                set(&mut run, StepStatus::Failed, None, Some(&e))?;
                continue;
            }
        };
        // A publishing tool always waits, whatever the pipeline says.
        let gated = step.gate.manual || tool.publishes;
        if gated && state.continued_at.is_none() {
            if state.status != StepStatus::Waiting {
                set(&mut run, StepStatus::Waiting, None, None)?;
                ops.notify_waiting(&run, step, &tool);
            }
            continue;
        }
        match ops.start(step, &tool, inputs) {
            Ok(r) => set(&mut run, StepStatus::Running, Some(&r), None)?,
            Err(e) => set(&mut run, StepStatus::Failed, None, Some(&e))?,
        }
    }

    let has = |st: StepStatus| run.steps.iter().any(|s| s.status == st);
    // Steps still pending wait behind a running or waiting step: in step
    // order, every other pending step was settled above.
    let status = if has(StepStatus::Running) {
        PipelineStatus::Running
    } else if has(StepStatus::Waiting) {
        PipelineStatus::Waiting
    } else if has(StepStatus::Failed) {
        PipelineStatus::Failed
    } else {
        PipelineStatus::Finished
    };
    set_status(conn, id, status)?;
    Ok(status != PipelineStatus::Running)
}

/// Stops a pipeline run: its running steps' runs are stopped and nothing
/// else starts.
pub fn stop(conn: &Connection, run: &PipelineRun) -> Result<(), String> {
    set_status(conn, &run.id, PipelineStatus::Stopped).map_err(|e| e.to_string())?;
    for s in &run.steps {
        match s.status {
            StepStatus::Running => {
                if let Some(r) = &s.run_id {
                    let _ = crate::runs::launch::stop(conn, r);
                }
                set_step(
                    conn,
                    &run.id,
                    &s.step_id,
                    StepStatus::Failed,
                    s.run_id.as_deref(),
                    Some("The pipeline was stopped."),
                )
                .map_err(|e| e.to_string())?;
            }
            StepStatus::Pending | StepStatus::Waiting => {
                set_step(
                    conn,
                    &run.id,
                    &s.step_id,
                    StepStatus::NotRun,
                    None,
                    Some("The pipeline was stopped."),
                )
                .map_err(|e| e.to_string())?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn data_dir(db_path: &Path) -> PathBuf {
    db_path.parent().unwrap_or(Path::new(".")).join("pipelines")
}

/// Starts the coordinator in its own session, so it outlives the app, with
/// the user's login-shell environment in memory. Its log is
/// `pipelines/<id>.log` in the data folder.
pub fn spawn(
    exe: &Path,
    db_path: &Path,
    id: &str,
    shell_env: &BTreeMap<String, String>,
) -> std::io::Result<u32> {
    use std::os::unix::process::CommandExt;
    let dir = data_dir(db_path);
    fs::create_dir_all(&dir)?;
    let log = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(format!("{id}.log")))?;
    let mut cmd = std::process::Command::new(exe);
    cmd.arg(PIPELINE_ARG)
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

/// Holds the pipeline run's lock, waiting up to `wait` for another
/// coordinator to let go of it.
pub(crate) fn lock(path: &Path, wait: Duration) -> Option<fs::File> {
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .ok()?;
    let until = std::time::Instant::now() + wait;
    loop {
        // SAFETY: flock on a file descriptor we own.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
            return Some(file);
        }
        if std::time::Instant::now() >= until {
            return None;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// The real side of `Ops`: the scanned projects, real runs, notifications.
struct Live {
    exe: PathBuf,
    db_path: PathBuf,
    runs_dir: PathBuf,
    env: BTreeMap<String, String>,
    conn: Connection,
    projects: Option<Vec<crate::manifest::Project>>,
}

impl Live {
    fn project(&mut self, project_id: &str) -> Option<crate::manifest::Project> {
        if self.projects.is_none() {
            let workspaces = crate::workspaces::list(&self.conn).ok()?;
            self.projects = Some(crate::manifest::scan::scan_all(&workspaces));
        }
        self.projects
            .as_ref()?
            .iter()
            .find(|p| p.id == project_id)
            .cloned()
    }
}

impl Ops for Live {
    fn tool(&mut self, project_id: &str, tool_id: &str) -> Option<Tool> {
        let p = self.project(project_id)?;
        if !p.errors.is_empty() {
            return None;
        }
        p.manifest?.tools.into_iter().find(|t| t.id == tool_id)
    }

    fn start(&mut self, step: &Step, tool: &Tool, inputs: RunInputs) -> Result<String, String> {
        let project = self
            .project(&step.project_id)
            .ok_or_else(|| format!("There's no project {} now.", step.project_id))?;
        let setup = crate::runs::launch::RunnerSetup {
            exe: &self.exe,
            db_path: &self.db_path,
            runs_dir: &self.runs_dir,
            shell_env: &self.env,
        };
        crate::runs::launch::start(
            &self.conn,
            &setup,
            &project,
            tool,
            inputs,
            crate::runs::Trigger::Manual,
            None,
        )
        .map(|r| r.id)
        .map_err(|e| e.to_string())
    }

    fn run(&mut self, run_id: &str) -> Option<Run> {
        crate::runs::get(&self.conn, run_id).ok().flatten()
    }

    fn notify_waiting(&mut self, pipeline: &PipelineRun, step: &Step, tool: &Tool) {
        let message = crate::notify::Message {
            run_id: format!("{}{}", crate::notify::PIPELINE_PREFIX, pipeline.id),
            title: format!("{} is waiting", pipeline.def.name),
            subtitle: Some(format!("Before {}", tool.name)),
            body: if tool.publishes {
                format!(
                    "{} publishes. Continue it on the pipeline's page.",
                    tool.name
                )
            } else {
                format!("{} waits for Continue.", step.id)
            },
            thread: "pipelines".into(),
        };
        if let Err(e) = crate::notify::send(&message) {
            eprintln!("couldn't send the notification: {e}");
        }
    }
}

/// Entry point for `DevSpace __pipeline <id> --db <path>`.
pub fn main(args: &[String]) -> i32 {
    let (id, db_path) = match args {
        [id, flag, db] if flag == "--db" => (id.clone(), PathBuf::from(db)),
        _ => {
            eprintln!("usage: DevSpace {PIPELINE_ARG} <pipeline run id> --db <path>");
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
    let dir = data_dir(&db_path);
    let _ = fs::create_dir_all(&dir);
    // Another coordinator may be finishing its last pass.
    let Some(_lock) = lock(&dir.join(format!("{id}.lock")), Duration::from_secs(15)) else {
        eprintln!("another coordinator has this pipeline run");
        return 0;
    };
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
        let mut live = Live {
            exe: exe.clone(),
            db_path: db_path.clone(),
            runs_dir: runs_dir.clone(),
            // The app starts this with the user's login-shell environment.
            env: std::env::vars().collect(),
            conn,
            projects: None,
        };
        let conn = match crate::db::open(&db_path) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("couldn't open the database: {e}");
                return 1;
            }
        };
        match tick(&conn, &id, &mut live) {
            Ok(true) => return 0,
            Ok(false) => {}
            Err(e) => {
                eprintln!("{e}");
                return 1;
            }
        }
        drop(live);
        drop(conn);
        std::thread::sleep(Duration::from_secs(3));
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{def, param, step, tool};
    use super::super::*;
    use super::*;

    /// Stand-in runs: started runs stay running until the test ends them.
    #[derive(Default)]
    struct Fake {
        tools: BTreeMap<String, Tool>,
        runs: BTreeMap<String, (RunStatus, String)>,
        started: Vec<(String, RunInputs)>,
        waiting: Vec<String>,
    }

    impl Ops for Fake {
        fn tool(&mut self, _: &str, tool_id: &str) -> Option<Tool> {
            self.tools.get(tool_id).cloned()
        }
        fn start(&mut self, step: &Step, _: &Tool, inputs: RunInputs) -> Result<String, String> {
            let id = format!("run-{}", step.id);
            self.started.push((step.id.clone(), inputs));
            self.runs
                .insert(id.clone(), (RunStatus::Running, String::new()));
            Ok(id)
        }
        fn run(&mut self, run_id: &str) -> Option<Run> {
            let (status, log) = self.runs.get(run_id)?.clone();
            Some(Run {
                id: run_id.into(),
                project_id: "p".into(),
                tool_id: "t".into(),
                tool_name: "T".into(),
                trigger: crate::runs::Trigger::Manual,
                status,
                inputs: RunInputs::default(),
                client: None,
                argv: vec![],
                cwd: "/".into(),
                exit_code: Some(0),
                error: None,
                interactive: false,
                log_path: log,
                created_at: "x".into(),
                started_at: None,
                ended_at: None,
                schedule_id: None,
                report_status: None,
                account: None,
            })
        }
        fn notify_waiting(&mut self, _: &PipelineRun, step: &Step, _: &Tool) {
            self.waiting.push(step.id.clone());
        }
    }

    fn finish(fake: &mut Fake, step: &str, status: RunStatus, report: Option<(&Path, &str)>) {
        let log = report.map(|(dir, text)| {
            let d = dir.join(step);
            fs::create_dir_all(&d).unwrap();
            fs::write(d.join("report.md"), text).unwrap();
            d.join("output.log").to_string_lossy().into_owned()
        });
        fake.runs
            .insert(format!("run-{step}"), (status, log.unwrap_or_default()));
    }

    fn status(conn: &Connection, id: &str, step: &str) -> StepStatus {
        get_run(conn, id)
            .unwrap()
            .unwrap()
            .steps
            .iter()
            .find(|s| s.step_id == step)
            .unwrap()
            .status
    }

    #[test]
    fn runs_steps_in_order_together_where_it_can_and_waits_at_gates() {
        let tmp = tempfile::tempdir().unwrap();
        let conn = crate::db::open(&tmp.path().join("db.sqlite")).unwrap();
        let mut fake = Fake::default();
        for t in ["triage", "review", "qa"] {
            fake.tools
                .insert(t.into(), tool(t, vec![param("target", false)]));
        }
        let mut pickup = tool("pickup", vec![param("tickets", false)]);
        pickup.publishes = true;
        fake.tools.insert("pickup".into(), pickup);

        let mut d = def(vec![
            step("triage", &[], &[("target", "{inputs.ticket}")]),
            step("pickup", &["triage"], &[("tickets", "{inputs.ticket}")]),
            step("review", &["pickup"], &[("target", "{triage.size}")]),
            step("qa", &["pickup"], &[]),
        ]);
        d.steps[1].gate.condition = Some(Condition {
            step: "triage".into(),
            field: "size".into(),
            op: ConditionOp::IsNot,
            value: "L".into(),
        });
        let inputs = BTreeMap::from([("ticket".to_string(), "DE-1".to_string())]);
        let id = create_run(&conn, "pl", &d, &inputs, None).unwrap();

        assert!(!tick(&conn, &id, &mut fake).unwrap());
        assert_eq!(fake.started.len(), 1);
        assert_eq!(
            fake.started[0].1.params.get("target"),
            Some(&crate::manifest::command::InputValue::Text("DE-1".into()))
        );
        finish(
            &mut fake,
            "triage",
            RunStatus::Succeeded,
            Some((tmp.path(), "size: S\n\nok")),
        );

        // Pickup publishes, so it waits, though the pipeline didn't ask.
        assert!(
            tick(&conn, &id, &mut fake).unwrap(),
            "nothing running: the coordinator stops"
        );
        assert_eq!(status(&conn, &id, "pickup"), StepStatus::Waiting);
        assert_eq!(fake.waiting, ["pickup"]);
        assert_eq!(
            get_run(&conn, &id).unwrap().unwrap().status,
            PipelineStatus::Waiting
        );
        assert!(tick(&conn, &id, &mut fake).unwrap());
        assert_eq!(fake.waiting.len(), 1, "notified once");

        assert!(continue_step(&conn, &id, "pickup").unwrap());
        assert!(!continue_step(&conn, &id, "pickup").unwrap(), "only once");
        assert!(!tick(&conn, &id, &mut fake).unwrap());
        finish(&mut fake, "pickup", RunStatus::Succeeded, None);
        // Review and QA don't wait for each other.
        tick(&conn, &id, &mut fake).unwrap();
        let started: Vec<&str> = fake.started.iter().map(|s| s.0.as_str()).collect();
        assert_eq!(started, ["triage", "pickup", "review", "qa"]);
        assert_eq!(
            fake.started[2].1.params.get("target"),
            Some(&crate::manifest::command::InputValue::Text("S".into())),
            "an earlier step's report field"
        );
        finish(&mut fake, "review", RunStatus::Succeeded, None);
        finish(&mut fake, "qa", RunStatus::Failed, None);
        assert!(tick(&conn, &id, &mut fake).unwrap());
        let run = get_run(&conn, &id).unwrap().unwrap();
        assert_eq!(run.status, PipelineStatus::Failed);
        assert!(run.ended_at.is_some());

        // Retry puts it back.
        assert!(reopen_step(&conn, &run, "qa", false).unwrap());
        assert!(!tick(&conn, &id, &mut fake).unwrap());
        assert_eq!(fake.started.len(), 5);
        finish(&mut fake, "qa", RunStatus::Succeeded, None);
        assert!(tick(&conn, &id, &mut fake).unwrap());
        assert_eq!(
            get_run(&conn, &id).unwrap().unwrap().status,
            PipelineStatus::Finished
        );
    }

    #[test]
    fn passes_over_steps_whose_condition_fails_and_what_comes_after() {
        let tmp = tempfile::tempdir().unwrap();
        let conn = crate::db::open(&tmp.path().join("db.sqlite")).unwrap();
        let mut fake = Fake::default();
        for t in ["triage", "fix", "review"] {
            fake.tools.insert(t.into(), tool(t, vec![]));
        }
        let mut d = def(vec![
            step("triage", &[], &[]),
            step("fix", &["triage"], &[]),
            step("review", &["fix"], &[]),
        ]);
        d.steps[1].gate.condition = Some(Condition {
            step: "triage".into(),
            field: "size".into(),
            op: ConditionOp::Is,
            value: "S".into(),
        });
        let id = create_run(&conn, "pl", &d, &BTreeMap::new(), None).unwrap();
        tick(&conn, &id, &mut fake).unwrap();
        finish(
            &mut fake,
            "triage",
            RunStatus::Succeeded,
            Some((tmp.path(), "size: L\n")),
        );
        assert!(tick(&conn, &id, &mut fake).unwrap());
        let run = get_run(&conn, &id).unwrap().unwrap();
        assert_eq!(run.steps[1].status, StepStatus::NotRun);
        assert_eq!(
            run.steps[1].reason.as_deref(),
            Some("triage's size is \"L\", so the condition didn't pass.")
        );
        assert_eq!(run.steps[2].status, StepStatus::NotRun);
        assert_eq!(run.status, PipelineStatus::Finished);
    }

    #[test]
    fn a_failed_step_can_be_skipped_and_the_rest_carry_on() {
        let tmp = tempfile::tempdir().unwrap();
        let conn = crate::db::open(&tmp.path().join("db.sqlite")).unwrap();
        let mut fake = Fake::default();
        for t in ["a", "b"] {
            fake.tools.insert(t.into(), tool(t, vec![]));
        }
        let id = create_run(
            &conn,
            "pl",
            &def(vec![step("a", &[], &[]), step("b", &["a"], &[])]),
            &BTreeMap::new(),
            None,
        )
        .unwrap();
        tick(&conn, &id, &mut fake).unwrap();
        finish(&mut fake, "a", RunStatus::Failed, None);
        assert!(tick(&conn, &id, &mut fake).unwrap());
        assert_eq!(status(&conn, &id, "b"), StepStatus::NotRun);
        let run = get_run(&conn, &id).unwrap().unwrap();
        assert!(reopen_step(&conn, &run, "a", true).unwrap());
        assert_eq!(status(&conn, &id, "b"), StepStatus::Pending);
        assert!(!tick(&conn, &id, &mut fake).unwrap());
        assert_eq!(status(&conn, &id, "b"), StepStatus::Running);
    }
}
