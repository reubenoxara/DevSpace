//! `DevSpace __pipeline <id> --db <path>`: drives one pipeline run. Every few
//! seconds it records steps whose runs ended, starts the steps that are ready
//! (each a normal detached run), and leaves gates waiting. It exits once
//! nothing is running: when the pipeline is over, or every remaining step
//! waits for Continue, which starts it again. A lock file keeps it to one
//! coordinator per pipeline run.
//!
//! An orchestrator step runs an orchestration (`crate::orchestrations`):
//! while the step runs, each pass ticks it, so what the orchestrator asks for
//! is checked and run, and its session resumed with the results. When it
//! waits for the user (Approve, an answer, Allow more) the step is `asking`
//! and the coordinator exits until the user decides on the run's page.

use std::collections::BTreeMap;
use std::fs;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::Connection;

use super::{
    Fields, PipelineRun, PipelineStatus, Step, StepStatus, get_run, is_orchestrator, run_inputs,
    set_status, set_step,
};
use crate::agents::Orchestrates;
use crate::manifest::command::RunInputs;
use crate::manifest::types::Tool;
use crate::orchestrations::{self, Orchestration, OrchestrationStatus};
use crate::runs::{Run, RunStatus};

pub const PIPELINE_ARG: &str = "__pipeline";

/// What the coordinator does outside the pipeline's own records.
pub trait Ops {
    /// A step's tool, as its project's manifest has it now.
    fn tool(&mut self, project_id: &str, tool_id: &str) -> Option<Tool>;
    /// The client names a project's `client` params take.
    fn clients(&mut self, project_id: &str) -> Vec<String>;
    /// An orchestrator's list of tools and caps, from its `agent.json`.
    fn orchestrates(&mut self, project_id: &str, tool_id: &str) -> Option<Orchestrates>;
    /// Starts a run of a project's tool (a step's, or one an orchestrator
    /// step asked for), returning its id.
    fn start(&mut self, project_id: &str, tool: &Tool, inputs: RunInputs)
    -> Result<String, String>;
    fn run(&mut self, run_id: &str) -> Option<Run>;
    /// Says a step is waiting for Continue.
    fn notify_waiting(&mut self, pipeline: &PipelineRun, step: &Step, tool: &Tool);
    /// Says a step finished and waits for Approve or Request changes.
    fn notify_review(&mut self, pipeline: &PipelineRun, step: &Step);
    /// Says an orchestrator step waits for the user.
    fn notify_asking(&mut self, pipeline: &PipelineRun, step_id: &str, what: &str);
    /// Where an orchestrator step's results for its next round are written.
    fn round_file(
        &mut self,
        pipeline_id: &str,
        step_id: &str,
        orchestration_id: &str,
        round: u32,
    ) -> PathBuf;
    /// Writes the message a revised step's session is resumed with,
    /// returning its path.
    fn resume_message(
        &mut self,
        pipeline_id: &str,
        step_id: &str,
        n: u32,
        text: &str,
    ) -> Result<PathBuf, String>;
}

/// What a step's agent is told when the user asks for changes.
pub fn changes_message(feedback: &str) -> String {
    format!(
        "The user reviewed what you did and asked for changes:\n\n{feedback}\n\n\
         Make these changes, then update your report, keeping its fields at the top."
    )
}

/// The session a finished runner agent's run kept (`session.json` in its
/// folder, written by agent mode).
pub fn session_of(run: &Run) -> Option<String> {
    let dir = Path::new(&run.log_path).parent()?;
    let text = fs::read_to_string(dir.join(crate::agents::run::RUN_SESSION)).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    v["sessionId"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Starts a revised step: its last run's session resumed, with the same
/// inputs, told the user's feedback.
fn revise(
    conn: &Connection,
    pipeline: &PipelineRun,
    step: &Step,
    last_run: Option<&str>,
    ops: &mut dyn Ops,
) -> Result<String, String> {
    use crate::manifest::command::InputValue;
    let last_id = last_run.ok_or("Its earlier run is gone.")?;
    let last = ops.run(last_id).ok_or("Its earlier run is gone.")?;
    let session = session_of(&last).ok_or("Its session wasn't kept, so it can't be resumed.")?;
    let (feedback, n) = super::last_feedback(conn, &pipeline.id, &step.id)
        .map_err(|e| e.to_string())?
        .ok_or("There's no feedback to resume it with.")?;
    let tool = ops.tool(&step.project_id, &step.tool_id).ok_or_else(|| {
        format!(
            "There's no tool {} in {} now.",
            step.tool_id, step.project_id
        )
    })?;
    let file = ops.resume_message(&pipeline.id, &step.id, n, &changes_message(&feedback))?;
    let mut inputs = last.inputs.clone();
    inputs.env.insert(
        crate::agents::RESUME_SESSION_ENV.into(),
        InputValue::Text(session),
    );
    inputs.env.insert(
        crate::agents::RESUME_MESSAGE_ENV.into(),
        InputValue::Text(file.to_string_lossy().into_owned()),
    );
    ops.start(&step.project_id, &tool, inputs)
}

/// The orchestration side of `Ops`, for one orchestrator step.
struct StepOps<'a> {
    ops: &'a mut dyn Ops,
    pipeline: &'a PipelineRun,
    step_id: &'a str,
}

impl orchestrations::Ops for StepOps<'_> {
    fn tool(&mut self, key: &str) -> Option<(Tool, Vec<String>)> {
        let (project, tool) = key.split_once('/')?;
        let t = self.ops.tool(project, tool)?;
        Some((t, self.ops.clients(project)))
    }
    fn start(&mut self, key: &str, inputs: RunInputs) -> Result<String, String> {
        let (project, tool) = key
            .split_once('/')
            .ok_or_else(|| format!("{key} isn't a project/tool."))?;
        let t = self
            .ops
            .tool(project, tool)
            .ok_or_else(|| format!("There's no tool {key} now."))?;
        self.ops.start(project, &t, inputs)
    }
    fn run(&mut self, run_id: &str) -> Option<Run> {
        self.ops.run(run_id)
    }
    fn message_file(&mut self, id: &str, round: u32) -> PathBuf {
        self.ops
            .round_file(&self.pipeline.id, self.step_id, id, round)
    }
    fn notify_waiting(&mut self, _: &Orchestration, what: &str) {
        self.ops.notify_asking(self.pipeline, self.step_id, what);
    }
}

/// Where an orchestrator step is, from its orchestration: its status, its
/// latest orchestrator run and why.
fn orchestrator_state(
    o: Option<&Orchestration>,
    review: bool,
) -> (StepStatus, Option<String>, Option<String>) {
    let Some(o) = o else {
        return (
            StepStatus::Failed,
            None,
            Some("Its orchestration is gone.".into()),
        );
    };
    let run = o.latest_run().map(str::to_string);
    match o.status {
        OrchestrationStatus::Running => (StepStatus::Running, run, None),
        OrchestrationStatus::Waiting => (StepStatus::Asking, run, o.reason.clone()),
        OrchestrationStatus::Finished if review => (StepStatus::Review, run, None),
        OrchestrationStatus::Finished => (StepStatus::Succeeded, run, None),
        OrchestrationStatus::Failed => (
            StepStatus::Failed,
            run,
            Some(
                o.reason
                    .clone()
                    .unwrap_or_else(|| "Its orchestration failed.".into()),
            ),
        ),
        OrchestrationStatus::Stopped => (StepStatus::Failed, run, Some("It was stopped.".into())),
    }
}

/// Ticks an orchestrator step's orchestration once and records where the
/// step is. Returns its new status.
fn drive_orchestrator(
    conn: &Connection,
    run: &PipelineRun,
    step_id: &str,
    orchestration_id: &str,
    ops: &mut dyn Ops,
) -> rusqlite::Result<StepStatus> {
    let mut step_ops = StepOps {
        ops,
        pipeline: run,
        step_id,
    };
    orchestrations::tick(conn, orchestration_id, &mut step_ops)?;
    settle_orchestrator(conn, run, step_id, orchestration_id, ops)
}

fn settle_orchestrator(
    conn: &Connection,
    run: &PipelineRun,
    step_id: &str,
    orchestration_id: &str,
    ops: &mut dyn Ops,
) -> rusqlite::Result<StepStatus> {
    let review = run
        .def
        .steps
        .iter()
        .find(|d| d.id == step_id)
        .is_some_and(|d| d.gate.review);
    let o = orchestrations::get(conn, orchestration_id)?;
    let (status, step_run, reason) = orchestrator_state(o.as_ref(), review);
    let before = run
        .steps
        .iter()
        .find(|s| s.step_id == step_id)
        .map(|s| s.status);
    set_step(
        conn,
        &run.id,
        step_id,
        status,
        step_run.as_deref(),
        reason.as_deref(),
    )?;
    if status == StepStatus::Review
        && before != Some(StepStatus::Review)
        && let Some(step) = run.def.steps.iter().find(|d| d.id == step_id)
    {
        ops.notify_review(run, step);
    }
    Ok(status)
}

/// Starts an orchestrator step: its orchestration, with the agent's caps
/// lowered by the step's, then its first round.
fn start_orchestrator(
    conn: &Connection,
    run: &PipelineRun,
    step: &Step,
    tool: &Tool,
    inputs: &RunInputs,
    ops: &mut dyn Ops,
) -> Result<StepStatus, String> {
    let agent = ops
        .orchestrates(&step.project_id, &step.tool_id)
        .ok_or_else(|| format!("{} isn't an orchestrator now.", tool.name))?;
    let caps = super::step_caps(step, &agent);
    let id = orchestrations::create(
        conn,
        &step.project_id,
        &step.tool_id,
        inputs,
        &caps,
        Some((&run.id, &step.id)),
    )
    .map_err(|e| e.to_string())?;
    super::set_step_orchestration(conn, &run.id, &step.id, &id).map_err(|e| e.to_string())?;
    drive_orchestrator(conn, run, &step.id, &id, ops).map_err(|e| e.to_string())
}

/// Resumes an orchestrator step the user asked to change: its session,
/// told the feedback, as a new round of the same orchestration.
fn revise_orchestrator(
    conn: &Connection,
    run: &PipelineRun,
    step_id: &str,
    orchestration_id: &str,
    ops: &mut dyn Ops,
) -> Result<StepStatus, String> {
    let (feedback, n) = super::last_feedback(conn, &run.id, step_id)
        .map_err(|e| e.to_string())?
        .ok_or("There's no feedback to resume it with.")?;
    let file = ops.resume_message(&run.id, step_id, n, &changes_message(&feedback))?;
    let mut step_ops = StepOps {
        ops,
        pipeline: run,
        step_id,
    };
    orchestrations::resume(conn, orchestration_id, &file, &mut step_ops)
        .map_err(|e| e.to_string())?;
    settle_orchestrator(conn, run, step_id, orchestration_id, ops).map_err(|e| e.to_string())
}

/// One pass over a pipeline run. Returns whether the coordinator can stop.
pub fn tick(conn: &Connection, id: &str, ops: &mut dyn Ops) -> rusqlite::Result<bool> {
    let Some(mut run) = get_run(conn, id)? else {
        return Ok(true);
    };
    if run.status.is_over() {
        return Ok(true);
    }

    // Orchestrator steps under way: each orchestration goes round once.
    let driving: Vec<(String, String)> = run
        .steps
        .iter()
        .filter(|s| matches!(s.status, StepStatus::Running | StepStatus::Asking))
        .filter_map(|s| {
            let o = s.orchestration.as_ref()?;
            Some((s.step_id.clone(), o.id.clone()))
        })
        .collect();
    for (step_id, orchestration_id) in driving {
        let snapshot = run.clone();
        let status = drive_orchestrator(conn, &snapshot, &step_id, &orchestration_id, ops)?;
        if let Some(s) = run.steps.iter_mut().find(|s| s.step_id == step_id) {
            s.status = status;
            s.run_id = orchestrations::get(conn, &orchestration_id)?
                .and_then(|o| o.latest_run().map(str::to_string));
        }
    }

    // Steps whose runs ended, and what every finished step offers.
    let mut fields: BTreeMap<String, Fields> = BTreeMap::new();
    let mut to_review = Vec::new();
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
                // An orchestrator step ends with its orchestration, above.
                if s.status == StepStatus::Running && s.orchestration.is_none() {
                    let review = run
                        .def
                        .steps
                        .iter()
                        .find(|d| d.id == s.step_id)
                        .is_some_and(|d| d.gate.review);
                    let (status, reason) = match r.status {
                        RunStatus::Succeeded if review => (StepStatus::Review, None),
                        RunStatus::Succeeded => (StepStatus::Succeeded, None),
                        RunStatus::Cancelled => (StepStatus::Failed, Some("Its run was stopped.")),
                        RunStatus::Lost => (StepStatus::Failed, Some("Its run was lost.")),
                        _ => (StepStatus::Failed, Some("Its run failed.")),
                    };
                    set_step(conn, id, &s.step_id, status, Some(&run_id), reason)?;
                    s.status = status;
                    if status == StepStatus::Review {
                        to_review.push(s.step_id.clone());
                    }
                }
                if s.status == StepStatus::Succeeded {
                    fields.insert(s.step_id.clone(), super::fields_of(&r));
                }
            }
            None if s.status == StepStatus::Running && s.orchestration.is_none() => {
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

    for step_id in to_review {
        if let Some(step) = run.def.steps.iter().find(|d| d.id == step_id) {
            ops.notify_review(&run, step);
        }
    }

    // Steps the user asked to change: their sessions resumed with the
    // feedback.
    let revising: Vec<(String, Option<String>, Option<String>)> = run
        .steps
        .iter()
        .filter(|s| s.status == StepStatus::Revise)
        .map(|s| {
            (
                s.step_id.clone(),
                s.run_id.clone(),
                s.orchestration.as_ref().map(|o| o.id.clone()),
            )
        })
        .collect();
    for (step_id, last_run, orchestration) in revising {
        let Some(step) = run.def.steps.iter().find(|d| d.id == step_id).cloned() else {
            continue;
        };
        if let Some(orchestration_id) = orchestration {
            let snapshot = run.clone();
            let status =
                match revise_orchestrator(conn, &snapshot, &step_id, &orchestration_id, ops) {
                    Ok(st) => st,
                    Err(e) => {
                        set_step(
                            conn,
                            id,
                            &step_id,
                            StepStatus::Failed,
                            last_run.as_deref(),
                            Some(&e),
                        )?;
                        StepStatus::Failed
                    }
                };
            if let Some(s) = run.steps.iter_mut().find(|s| s.step_id == step_id) {
                s.status = status;
            }
            continue;
        }
        let (status, step_run, reason) = match revise(conn, &run, &step, last_run.as_deref(), ops) {
            Ok(r) => (StepStatus::Running, Some(r), None),
            Err(e) => (StepStatus::Failed, last_run, Some(e)),
        };
        set_step(
            conn,
            id,
            &step_id,
            status,
            step_run.as_deref(),
            reason.as_deref(),
        )?;
        if let Some(s) = run.steps.iter_mut().find(|s| s.step_id == step_id) {
            s.status = status;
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
        if is_orchestrator(&tool) {
            let snapshot = run.clone();
            match start_orchestrator(conn, &snapshot, step, &tool, &inputs, ops) {
                Ok(status) => {
                    if let Some(s) = run.steps.iter_mut().find(|s| s.step_id == step.id) {
                        s.status = status;
                    }
                }
                Err(e) => set(&mut run, StepStatus::Failed, None, Some(&e))?,
            }
            continue;
        }
        match ops.start(&step.project_id, &tool, inputs) {
            Ok(r) => set(&mut run, StepStatus::Running, Some(&r), None)?,
            Err(e) => set(&mut run, StepStatus::Failed, None, Some(&e))?,
        }
    }

    let has = |st: StepStatus| run.steps.iter().any(|s| s.status == st);
    // Steps still pending wait behind a running or waiting step: in step
    // order, every other pending step was settled above.
    let status = if has(StepStatus::Running) {
        PipelineStatus::Running
    } else if has(StepStatus::Waiting) || has(StepStatus::Review) || has(StepStatus::Asking) {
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
        if let Some(o) = &s.orchestration
            && !o.status.is_over()
        {
            orchestrations::stop(conn, o)?;
        }
        match s.status {
            StepStatus::Running | StepStatus::Asking => {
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
            StepStatus::Pending | StepStatus::Waiting | StepStatus::Review | StepStatus::Revise => {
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

    fn clients(&mut self, project_id: &str) -> Vec<String> {
        self.project(project_id)
            .map(|p| p.clients)
            .unwrap_or_default()
    }

    fn orchestrates(&mut self, project_id: &str, tool_id: &str) -> Option<Orchestrates> {
        let p = self.project(project_id)?;
        super::start::find_orchestrates(std::slice::from_ref(&p), project_id, tool_id)
    }

    fn start(
        &mut self,
        project_id: &str,
        tool: &Tool,
        inputs: RunInputs,
    ) -> Result<String, String> {
        let project = self
            .project(project_id)
            .ok_or_else(|| format!("There's no project {project_id} now."))?;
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

    fn notify_review(&mut self, pipeline: &PipelineRun, step: &Step) {
        let message = crate::notify::Message {
            run_id: format!("{}{}", crate::notify::PIPELINE_PREFIX, pipeline.id),
            title: format!("{} is waiting for your review", pipeline.def.name),
            subtitle: Some(format!("After {}", step.id)),
            body: "Approve it or ask for changes on the pipeline's page.".into(),
            thread: "pipelines".into(),
        };
        if let Err(e) = crate::notify::send(&message) {
            eprintln!("couldn't send the notification: {e}");
        }
    }

    fn notify_asking(&mut self, pipeline: &PipelineRun, step_id: &str, what: &str) {
        let message = crate::notify::Message {
            run_id: format!("{}{}", crate::notify::PIPELINE_PREFIX, pipeline.id),
            title: format!("{} is waiting for you", pipeline.def.name),
            subtitle: Some(format!("Step {step_id}")),
            body: what.to_string(),
            thread: "pipelines".into(),
        };
        if let Err(e) = crate::notify::send(&message) {
            eprintln!("couldn't send the notification: {e}");
        }
    }

    fn round_file(
        &mut self,
        pipeline_id: &str,
        step_id: &str,
        orchestration_id: &str,
        round: u32,
    ) -> PathBuf {
        data_dir(&self.db_path)
            .join(pipeline_id)
            .join(format!("{step_id}-{orchestration_id}-round-{round}.md"))
    }

    fn resume_message(
        &mut self,
        pipeline_id: &str,
        step_id: &str,
        n: u32,
        text: &str,
    ) -> Result<PathBuf, String> {
        let dir = data_dir(&self.db_path).join(pipeline_id);
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let file = dir.join(format!("{step_id}-changes-{n}.md"));
        crate::envfile::write_atomic(&file, text, 0o600).map_err(|e| e.to_string())?;
        Ok(file)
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
        reviews: Vec<String>,
        messages: Vec<String>,
        orchestrators: BTreeMap<String, Orchestrates>,
        asking: Vec<String>,
        dir: PathBuf,
        n: u32,
    }

    impl Ops for Fake {
        fn tool(&mut self, _: &str, tool_id: &str) -> Option<Tool> {
            self.tools.get(tool_id).cloned()
        }
        fn clients(&mut self, _: &str) -> Vec<String> {
            vec![]
        }
        fn orchestrates(&mut self, _: &str, tool_id: &str) -> Option<Orchestrates> {
            self.orchestrators.get(tool_id).cloned()
        }
        fn start(&mut self, _: &str, tool: &Tool, inputs: RunInputs) -> Result<String, String> {
            self.n += 1;
            // An orchestrator's rounds each get their own run.
            let id = if self.orchestrators.contains_key(&tool.id) {
                format!("run-{}-{}", tool.id, self.n)
            } else {
                format!("run-{}", tool.id)
            };
            self.started.push((tool.id.clone(), inputs));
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
        fn notify_review(&mut self, _: &PipelineRun, step: &Step) {
            self.reviews.push(step.id.clone());
        }
        fn notify_asking(&mut self, _: &PipelineRun, step_id: &str, what: &str) {
            self.asking.push(format!("{step_id}: {what}"));
        }
        fn round_file(&mut self, _: &str, step_id: &str, _: &str, round: u32) -> PathBuf {
            self.dir.join(format!("{step_id}-round-{round}.md"))
        }
        fn resume_message(
            &mut self,
            _: &str,
            step_id: &str,
            n: u32,
            text: &str,
        ) -> Result<PathBuf, String> {
            self.messages.push(text.to_string());
            Ok(PathBuf::from(format!("/msg/{step_id}-{n}.md")))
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
    fn a_review_gate_waits_and_resumes_the_session_with_changes() {
        use crate::manifest::command::InputValue;
        let tmp = tempfile::tempdir().unwrap();
        let conn = crate::db::open(&tmp.path().join("db.sqlite")).unwrap();
        let mut fake = Fake::default();
        let mut build = tool("build", vec![param("target", false)]);
        build.env = vec![
            param(crate::agents::RESUME_SESSION_ENV, false),
            param(crate::agents::RESUME_MESSAGE_ENV, false),
        ];
        fake.tools.insert("build".into(), build);
        fake.tools.insert("ship".into(), tool("ship", vec![]));
        let mut d = def(vec![
            step("build", &[], &[("target", "DE-1")]),
            step("ship", &["build"], &[]),
        ]);
        d.steps[0].gate.review = true;
        let id = create_run(&conn, "pl", &d, &BTreeMap::new(), None).unwrap();

        tick(&conn, &id, &mut fake).unwrap();
        finish(
            &mut fake,
            "build",
            RunStatus::Succeeded,
            Some((tmp.path(), "status: done")),
        );
        fs::write(
            tmp.path().join("build/session.json"),
            r#"{"sessionId":"sess-1","costUsd":0.2}"#,
        )
        .unwrap();

        // It succeeded, so it waits for review and ship doesn't start.
        assert!(tick(&conn, &id, &mut fake).unwrap());
        assert_eq!(status(&conn, &id, "build"), StepStatus::Review);
        assert_eq!(status(&conn, &id, "ship"), StepStatus::Pending);
        assert_eq!(fake.reviews, ["build"]);
        assert_eq!(
            get_run(&conn, &id).unwrap().unwrap().status,
            PipelineStatus::Waiting
        );

        // Changes need feedback, then resume the same session with it.
        assert!(!decide_step(&conn, &id, "build", DecisionKind::Changes, Some(" ")).unwrap());
        assert!(
            decide_step(
                &conn,
                &id,
                "build",
                DecisionKind::Changes,
                Some("Add a test.")
            )
            .unwrap()
        );
        assert!(!tick(&conn, &id, &mut fake).unwrap());
        assert_eq!(status(&conn, &id, "build"), StepStatus::Running);
        let (sid, inputs) = fake.started.last().unwrap();
        assert_eq!(sid, "build");
        assert_eq!(
            inputs.env.get(crate::agents::RESUME_SESSION_ENV),
            Some(&InputValue::Text("sess-1".into()))
        );
        assert_eq!(
            inputs.env.get(crate::agents::RESUME_MESSAGE_ENV),
            Some(&InputValue::Text("/msg/build-0.md".into()))
        );
        assert!(fake.messages[0].contains("Add a test."));

        // The revised run finishes: review again, then approve, then ship.
        let revised = get_run(&conn, &id).unwrap().unwrap().steps[0]
            .run_id
            .clone()
            .unwrap();
        fake.runs.insert(
            revised,
            (
                RunStatus::Succeeded,
                tmp.path().join("build/output.log").to_string_lossy().into(),
            ),
        );
        tick(&conn, &id, &mut fake).unwrap();
        assert_eq!(status(&conn, &id, "build"), StepStatus::Review);
        assert!(decide_step(&conn, &id, "build", DecisionKind::Approved, None).unwrap());
        assert!(!decide_step(&conn, &id, "build", DecisionKind::Approved, None).unwrap());
        tick(&conn, &id, &mut fake).unwrap();
        assert_eq!(status(&conn, &id, "build"), StepStatus::Succeeded);
        assert_eq!(fake.started.last().unwrap().0, "ship");

        let ds = decisions(&conn, &id).unwrap();
        assert_eq!(ds.len(), 2);
        assert_eq!(
            (ds[0].decision, ds[0].feedback.as_deref(), ds[0].position),
            (DecisionKind::Changes, Some("Add a test."), 0)
        );
        assert_eq!(
            (ds[1].decision, ds[1].position),
            (DecisionKind::Approved, 1)
        );
        assert!(ds[0].waiting_since.is_some());
    }

    #[test]
    fn a_review_without_a_kept_session_fails_the_step() {
        let tmp = tempfile::tempdir().unwrap();
        let conn = crate::db::open(&tmp.path().join("db.sqlite")).unwrap();
        let mut fake = Fake::default();
        fake.tools.insert("build".into(), tool("build", vec![]));
        let mut d = def(vec![step("build", &[], &[])]);
        d.steps[0].gate.review = true;
        let id = create_run(&conn, "pl", &d, &BTreeMap::new(), None).unwrap();
        tick(&conn, &id, &mut fake).unwrap();
        finish(
            &mut fake,
            "build",
            RunStatus::Succeeded,
            Some((tmp.path(), "ok")),
        );
        tick(&conn, &id, &mut fake).unwrap();
        assert!(decide_step(&conn, &id, "build", DecisionKind::Changes, Some("More.")).unwrap());
        tick(&conn, &id, &mut fake).unwrap();
        let run = get_run(&conn, &id).unwrap().unwrap();
        assert_eq!(run.steps[0].status, StepStatus::Failed);
        assert!(
            run.steps[0]
                .reason
                .as_deref()
                .unwrap()
                .contains("session wasn't kept")
        );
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

    /// Ends a run, leaving files in its folder (`<dir>/<run id>/`).
    fn end_with(fake: &mut Fake, run_id: &str, ok: bool, files: &[(&str, &str)]) {
        let folder = fake.dir.join(run_id);
        for (name, text) in files {
            let path = folder.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        let status = if ok {
            RunStatus::Succeeded
        } else {
            RunStatus::Failed
        };
        fake.runs.insert(
            run_id.into(),
            (
                status,
                folder.join("output.log").to_string_lossy().into_owned(),
            ),
        );
    }

    /// An orchestrator `conduct` that may ask for `triage` and `qa`, then a
    /// `ship` step taking its report's verdict.
    fn orchestrated(tmp: &Path, max_spawns: u32) -> (Fake, PipelineDef) {
        let mut fake = Fake {
            dir: tmp.to_path_buf(),
            ..Fake::default()
        };
        let mut conduct = tool("conduct", vec![param("target", false)]);
        conduct.env = vec![
            param(crate::agents::ORCHESTRATION_ENV, false),
            param(crate::agents::RESUME_SESSION_ENV, false),
            param(crate::agents::RESUME_MESSAGE_ENV, false),
        ];
        fake.tools.insert("conduct".into(), conduct);
        for t in ["triage", "qa", "ship"] {
            fake.tools
                .insert(t.into(), tool(t, vec![param("target", false)]));
        }
        fake.orchestrators.insert(
            "conduct".into(),
            Orchestrates {
                tools: vec!["p/triage".into(), "p/qa".into()],
                max_spawns,
                max_cost_usd: 5.0,
            },
        );
        let d = def(vec![
            step("conduct", &[], &[("target", "DE-1")]),
            step("ship", &["conduct"], &[("target", "{conduct.verdict}")]),
        ]);
        (fake, d)
    }

    fn orchestration_of(conn: &Connection, id: &str, step: &str) -> Orchestration {
        get_run(conn, id)
            .unwrap()
            .unwrap()
            .steps
            .into_iter()
            .find(|s| s.step_id == step)
            .unwrap()
            .orchestration
            .unwrap()
    }

    fn env_of(inputs: &RunInputs, name: &str) -> Option<String> {
        match inputs.env.get(name) {
            Some(crate::manifest::command::InputValue::Text(t)) => Some(t.clone()),
            _ => None,
        }
    }

    #[test]
    fn an_orchestrator_step_runs_its_requests_asks_and_hands_its_fields_on() {
        use crate::orchestrations::{ItemKind, ItemStatus};
        let tmp = tempfile::tempdir().unwrap();
        let conn = crate::db::open(&tmp.path().join("db.sqlite")).unwrap();
        let (mut fake, d) = orchestrated(tmp.path(), 5);
        let id = create_run(&conn, "pl", &d, &BTreeMap::new(), None).unwrap();

        // The step starts its orchestration's first round.
        assert!(!tick(&conn, &id, &mut fake).unwrap());
        assert_eq!(status(&conn, &id, "conduct"), StepStatus::Running);
        let o = orchestration_of(&conn, &id, "conduct");
        assert_eq!(o.pipeline_run_id.as_deref(), Some(id.as_str()));
        assert_eq!(fake.started.len(), 1);
        assert_eq!(
            env_of(&fake.started[0].1, crate::agents::ORCHESTRATION_ENV),
            Some(o.id.clone())
        );

        // It asks for triage and QA notes, and asks the user something.
        let first = o.latest_run().unwrap().to_string();
        end_with(
            &mut fake,
            &first,
            true,
            &[
                (
                    "requests/1.json",
                    r#"{"kind":"run","tool":"p/triage","inputs":{"target":"DE-1"}}"#,
                ),
                (
                    "requests/2.json",
                    r#"{"kind":"run","tool":"p/qa","inputs":{"target":"DE-1"}}"#,
                ),
                (
                    "requests/3.json",
                    r#"{"kind":"ask","question":"Is the old API in scope?"}"#,
                ),
                ("session.json", r#"{"sessionId":"s1","costUsd":0.1}"#),
            ],
        );
        assert!(!tick(&conn, &id, &mut fake).unwrap());
        let started: Vec<&str> = fake.started.iter().map(|(t, _)| t.as_str()).collect();
        assert_eq!(started, ["conduct", "triage", "qa"]);
        // Runs it asked for can't orchestrate.
        assert!(
            fake.started[1..]
                .iter()
                .all(|(_, i)| env_of(i, crate::agents::ORCHESTRATION_ENV).is_none())
        );

        // Both finish; the question waits, so the step asks and the
        // coordinator can stop.
        end_with(&mut fake, "run-triage", true, &[("report.md", "triaged")]);
        end_with(&mut fake, "run-qa", true, &[("report.md", "qa notes")]);
        assert!(tick(&conn, &id, &mut fake).unwrap());
        assert_eq!(status(&conn, &id, "conduct"), StepStatus::Asking);
        assert_eq!(status(&conn, &id, "ship"), StepStatus::Pending);
        assert_eq!(
            get_run(&conn, &id).unwrap().unwrap().status,
            PipelineStatus::Waiting
        );
        assert_eq!(fake.asking, ["conduct: It asks you something."]);

        // The user answers on the run's page: the next round resumes the
        // orchestrator's session with the results.
        let o = orchestration_of(&conn, &id, "conduct");
        let question = o.items.iter().find(|i| i.kind == ItemKind::Ask).unwrap();
        assert_eq!(question.status, ItemStatus::Question);
        assert!(
            orchestrations::decide(&conn, &o.id, question.position, true, Some("yes")).unwrap()
        );
        set_step(&conn, &id, "conduct", StepStatus::Running, None, None).unwrap();
        set_status(&conn, &id, PipelineStatus::Running).unwrap();
        assert!(!tick(&conn, &id, &mut fake).unwrap());
        let (tool_id, resumed) = fake.started.last().unwrap();
        assert_eq!(tool_id, "conduct");
        assert_eq!(
            env_of(resumed, crate::agents::RESUME_SESSION_ENV).as_deref(),
            Some("s1")
        );
        let message = env_of(resumed, crate::agents::RESUME_MESSAGE_ENV).unwrap();
        let text = fs::read_to_string(&message).unwrap();
        assert!(text.contains("triaged") && text.contains("The user answered: yes"));

        // It finishes without asking for more: the step succeeds, and ship
        // takes its verdict.
        let last = orchestration_of(&conn, &id, "conduct")
            .latest_run()
            .unwrap()
            .to_string();
        end_with(
            &mut fake,
            &last,
            true,
            &[
                ("report.md", "verdict: ship-it\n\nDone."),
                ("session.json", r#"{"sessionId":"s1","costUsd":0.1}"#),
            ],
        );
        assert!(!tick(&conn, &id, &mut fake).unwrap());
        assert_eq!(status(&conn, &id, "conduct"), StepStatus::Succeeded);
        let run = get_run(&conn, &id).unwrap().unwrap();
        assert_eq!(run.steps[0].run_id.as_deref(), Some(last.as_str()));
        let (tool_id, ship) = fake.started.last().unwrap();
        assert_eq!(tool_id, "ship");
        assert_eq!(
            ship.params.get("target"),
            Some(&crate::manifest::command::InputValue::Text(
                "ship-it".into()
            ))
        );
    }

    #[test]
    fn a_step_lowers_its_orchestrators_caps() {
        use crate::orchestrations::ItemStatus;
        let tmp = tempfile::tempdir().unwrap();
        let conn = crate::db::open(&tmp.path().join("db.sqlite")).unwrap();
        let (mut fake, mut d) = orchestrated(tmp.path(), 5);
        d.steps[0].caps = Some(super::super::Caps {
            max_spawns: Some(1),
            max_cost_usd: Some(9.0),
        });
        let id = create_run(&conn, "pl", &d, &BTreeMap::new(), None).unwrap();
        tick(&conn, &id, &mut fake).unwrap();
        let o = orchestration_of(&conn, &id, "conduct");
        // Lowered by the step; never raised past the agent's.
        assert_eq!((o.max_spawns, o.max_cost_usd), (1, 5.0));

        let first = o.latest_run().unwrap().to_string();
        end_with(
            &mut fake,
            &first,
            true,
            &[
                (
                    "requests/1.json",
                    r#"{"kind":"run","tool":"p/triage","inputs":{"target":"DE-1"}}"#,
                ),
                (
                    "requests/2.json",
                    r#"{"kind":"run","tool":"p/qa","inputs":{"target":"DE-1"}}"#,
                ),
            ],
        );
        tick(&conn, &id, &mut fake).unwrap();
        let o = orchestration_of(&conn, &id, "conduct");
        let statuses: Vec<ItemStatus> = o.items[1..].iter().map(|i| i.status).collect();
        assert_eq!(statuses, [ItemStatus::Running, ItemStatus::Cap]);
    }

    #[test]
    fn stopping_the_pipeline_stops_its_orchestration() {
        let tmp = tempfile::tempdir().unwrap();
        let conn = crate::db::open(&tmp.path().join("db.sqlite")).unwrap();
        let (mut fake, d) = orchestrated(tmp.path(), 5);
        let id = create_run(&conn, "pl", &d, &BTreeMap::new(), None).unwrap();
        tick(&conn, &id, &mut fake).unwrap();
        let run = get_run(&conn, &id).unwrap().unwrap();
        stop(&conn, &run).unwrap();
        assert_eq!(status(&conn, &id, "conduct"), StepStatus::Failed);
        assert_eq!(
            orchestration_of(&conn, &id, "conduct").status,
            OrchestrationStatus::Stopped
        );
        assert!(tick(&conn, &id, &mut fake).unwrap());
    }
}
