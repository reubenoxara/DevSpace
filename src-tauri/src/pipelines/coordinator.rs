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
    Fields, ForEach, PipelineRun, PipelineStatus, Step, StepStatus, get_run, run_inputs,
    set_status, set_step,
};
use crate::manifest::command::RunInputs;
use crate::manifest::types::Tool;
use crate::runs::{Run, RunStatus};

pub const PIPELINE_ARG: &str = "__pipeline";

/// What the coordinator does outside the pipeline's own records.
pub trait Ops {
    /// A step's tool, as its project's manifest has it now.
    fn tool(&mut self, project_id: &str, tool_id: &str) -> Option<Tool>;
    /// `{folder.<project>}` for the scanned projects (`super::add_folders`).
    fn add_folders(&mut self, _fields: &mut BTreeMap<String, Fields>) {}
    /// The client a repo is in, as the step's project lists it; `None`
    /// for a repo outside DevSpace's clients.
    fn client_of(&mut self, project_id: &str, repo: &str) -> Option<String>;
    /// Starts a step's run, returning its id.
    fn start(&mut self, step: &Step, tool: &Tool, inputs: RunInputs) -> Result<String, String>;
    fn run(&mut self, run_id: &str) -> Option<Run>;
    /// Says a step is waiting for Continue.
    fn notify_waiting(&mut self, pipeline: &PipelineRun, step: &Step, tool: &Tool);
    /// Says a step finished and waits for Approve or Request changes.
    fn notify_review(&mut self, pipeline: &PipelineRun, step: &Step);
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
    ops.start(step, &tool, inputs)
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
    ops.add_folders(&mut fields);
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
                if s.status == StepStatus::Running {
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

    for step_id in to_review {
        if let Some(step) = run.def.steps.iter().find(|d| d.id == step_id) {
            ops.notify_review(&run, step);
        }
    }

    // Steps the user asked to change: their sessions resumed with the
    // feedback.
    let revising: Vec<(String, Option<String>)> = run
        .steps
        .iter()
        .filter(|s| s.status == StepStatus::Revise)
        .map(|s| (s.step_id.clone(), s.run_id.clone()))
        .collect();
    for (step_id, last_run) in revising {
        let Some(step) = run.def.steps.iter().find(|d| d.id == step_id).cloned() else {
            continue;
        };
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

    // Finished boxes' fields.
    for b in &run.def.for_each {
        if run
            .steps
            .iter()
            .any(|s| s.step_id == b.id && s.status == StepStatus::Succeeded)
        {
            fields.insert(b.id.clone(), super::box_fields(&run, &b.id));
        }
    }

    // Steps and boxes that can start, in order, so one that's passed over
    // passes over the ones after it in the same pass.
    let order: Vec<Node> = match super::order(&run.def) {
        Ok(o) => o.into_iter().map(owned).collect(),
        Err(_) => {
            set_status(conn, id, PipelineStatus::Failed)?;
            return Ok(true);
        }
    };
    let mut started_a_box = false;
    for node in &order {
        let node_id = node.id().to_string();
        let status_of = |sid: &str, run: &PipelineRun| {
            run.steps
                .iter()
                .find(|s| s.step_id == sid)
                .map(|s| s.status)
        };
        let Some(state) = run.steps.iter().find(|s| s.step_id == node_id).cloned() else {
            continue;
        };
        let set = |run: &mut PipelineRun,
                   status: StepStatus,
                   step_run: Option<&str>,
                   reason: Option<&str>|
         -> rusqlite::Result<()> {
            set_step(conn, id, &node_id, status, step_run, reason)?;
            if let Some(s) = run.steps.iter_mut().find(|s| s.step_id == node_id) {
                s.status = status;
            }
            Ok(())
        };

        // A box that has started moves on with its items' steps.
        if let Node::Box(b) = node
            && !matches!(state.status, StepStatus::Pending)
        {
            if !matches!(state.status, StepStatus::Running | StepStatus::Failed) {
                continue;
            }
            let outcomes = super::box_outcomes(&run, &b.id);
            let failed = outcomes
                .iter()
                .filter(|(_, o)| *o == Some(StepStatus::Failed))
                .count();
            let next = if outcomes.iter().any(|(_, o)| o.is_none()) {
                (StepStatus::Running, None)
            } else if failed > 0 {
                (
                    StepStatus::Failed,
                    Some(format!("{failed} of {} items failed.", outcomes.len())),
                )
            } else {
                (StepStatus::Succeeded, None)
            };
            if next.0 != state.status || next.1 != state.reason {
                set(&mut run, next.0, None, next.1.as_deref())?;
            }
            if next.0 == StepStatus::Succeeded {
                fields.insert(b.id.clone(), super::box_fields(&run, &b.id));
            }
            continue;
        }

        if !matches!(state.status, StepStatus::Pending | StepStatus::Waiting) {
            continue;
        }
        let after: &[String] = match node {
            Node::Step(s) => &s.after,
            Node::Box(b) => &b.after,
        };
        if let Some(stuck) = after.iter().find(|a| {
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
        if !after
            .iter()
            .all(|a| status_of(a, &run).is_none_or(StepStatus::lets_others_go))
        {
            continue;
        }

        let step = match node {
            Node::Step(s) => s,
            Node::Box(b) => {
                match super::box_items(b, &run.inputs, &fields) {
                    Err(e) => set(&mut run, StepStatus::Failed, None, Some(&e))?,
                    Ok(items) if items.is_empty() => {
                        set(
                            &mut run,
                            StepStatus::Succeeded,
                            None,
                            Some("The list was empty."),
                        )?;
                        fields.insert(b.id.clone(), super::box_fields(&run, &b.id));
                    }
                    Ok(items) => {
                        run.def = super::expand_box(conn, &run, &b.id, &items)?;
                        if let Some(s) = run.steps.iter_mut().find(|s| s.step_id == b.id) {
                            s.status = StepStatus::Running;
                        }
                        started_a_box = true;
                    }
                }
                continue;
            }
        };
        // One at a time, carrying on: the item before has to have ended.
        if let Some(c) = &step.copy
            && c.after_ended
                .iter()
                .any(|a| status_of(a, &run).is_some_and(StepStatus::is_active))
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
        // A pipeline marked for some clients runs no step on another's repo.
        if let Some(why) = super::pipeline_refusal(&run.def, &tool, &inputs, &mut |repo| {
            ops.client_of(&step.project_id, repo)
        }) {
            set(&mut run, StepStatus::Failed, None, Some(&why))?;
            continue;
        }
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

    // Steps only: a box is running while its items' steps are, which these
    // already say. Steps still pending wait behind a running or waiting step:
    // in order, every other pending step was settled above.
    let boxes: Vec<&str> = run.def.for_each.iter().map(|b| b.id.as_str()).collect();
    let has = |st: StepStatus| {
        run.steps
            .iter()
            .any(|s| s.status == st && !boxes.contains(&s.step_id.as_str()))
    };
    let status = if has(StepStatus::Running) || started_a_box {
        // A box that just started has its items' steps to start next pass.
        PipelineStatus::Running
    } else if has(StepStatus::Waiting) || has(StepStatus::Review) {
        PipelineStatus::Waiting
    } else if has(StepStatus::Failed)
        || run
            .steps
            .iter()
            .any(|s| s.status == StepStatus::Failed && boxes.contains(&s.step_id.as_str()))
    {
        PipelineStatus::Failed
    } else {
        PipelineStatus::Finished
    };
    set_status(conn, id, status)?;
    Ok(status != PipelineStatus::Running)
}

/// A node that doesn't borrow the run, so the run can change as it goes.
#[derive(Debug, Clone)]
enum Node {
    Step(Box<Step>),
    Box(ForEach),
}

impl Node {
    fn id(&self) -> &str {
        match self {
            Node::Step(s) => &s.id,
            Node::Box(b) => &b.id,
        }
    }
}

fn owned(n: super::Node<'_>) -> Node {
    match n {
        super::Node::Step(s) => Node::Step(Box::new(s.clone())),
        super::Node::Box(b) => Node::Box(b.clone()),
    }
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
    fn projects(&mut self) -> &[crate::manifest::Project] {
        // A workspace list that can't be read now is read again next time.
        if self.projects.is_none()
            && let Ok(workspaces) = crate::workspaces::list(&self.conn)
        {
            self.projects = Some(crate::manifest::scan::scan_all(&workspaces));
        }
        self.projects.as_deref().unwrap_or_default()
    }

    fn project(&mut self, project_id: &str) -> Option<crate::manifest::Project> {
        self.projects().iter().find(|p| p.id == project_id).cloned()
    }
}

impl Ops for Live {
    fn add_folders(&mut self, fields: &mut BTreeMap<String, Fields>) {
        super::add_folders(fields, self.projects());
    }

    fn tool(&mut self, project_id: &str, tool_id: &str) -> Option<Tool> {
        let p = self.project(project_id)?;
        if !p.errors.is_empty() {
            return None;
        }
        p.manifest?.tools.into_iter().find(|t| t.id == tool_id)
    }

    fn client_of(&mut self, project_id: &str, repo: &str) -> Option<String> {
        self.project(project_id)?
            .client_options
            .into_iter()
            .find(|o| o.name.eq_ignore_ascii_case(repo))?
            .group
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
    }

    impl Ops for Fake {
        fn tool(&mut self, _: &str, tool_id: &str) -> Option<Tool> {
            self.tools.get(tool_id).cloned()
        }
        fn client_of(&mut self, _: &str, repo: &str) -> Option<String> {
            repo.starts_with("CHILL").then(|| "Chill".to_string())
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
        fn notify_review(&mut self, _: &PipelineRun, step: &Step) {
            self.reviews.push(step.id.clone());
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

    #[test]
    fn a_pipeline_for_a_client_runs_no_step_on_another_clients_repo() {
        let tmp = tempfile::tempdir().unwrap();
        let conn = crate::db::open(&tmp.path().join("db.sqlite")).unwrap();
        let mut fake = Fake::default();
        let mut client = param("client", true);
        client.kind = ParamType::Client;
        for t in ["a", "b"] {
            fake.tools.insert(t.into(), tool(t, vec![client.clone()]));
        }
        let mut d = def(vec![
            step("a", &[], &[("client", "CHILL_FE")]),
            step("b", &[], &[("client", "FP_BAU")]),
        ]);
        d.only = Some(crate::manifest::types::ClientScope {
            clients: vec!["chill".into()],
            repos: vec![],
        });
        let id = create_run(&conn, "pl", &d, &BTreeMap::new(), None).unwrap();
        tick(&conn, &id, &mut fake).unwrap();
        assert_eq!(status(&conn, &id, "a"), StepStatus::Running);
        assert_eq!(status(&conn, &id, "b"), StepStatus::Failed);
        let run = get_run(&conn, &id).unwrap().unwrap();
        let b = run.steps.iter().find(|s| s.step_id == "b").unwrap();
        assert_eq!(
            b.reason.as_deref(),
            Some("This pipeline is for chill: FP_BAU isn't one of its repos.")
        );
        assert_eq!(fake.started.len(), 1);
    }

    /// find → for each PR in {find.prs}: review → check → summary.
    fn box_def(one_at_a_time: bool, carry_on: bool) -> PipelineDef {
        let mut d = def(vec![
            step("find", &[], &[]),
            step("review", &[], &[("target", "{each.item}")]),
            step("check", &["review"], &[("target", "{review.verdict}")]),
            step(
                "summary",
                &["each"],
                &[("target", "{each.succeeded}/{each.count}")],
            ),
        ]);
        d.steps[1].in_box = Some("each".into());
        d.steps[2].in_box = Some("each".into());
        d.for_each = vec![ForEach {
            id: "each".into(),
            after: vec!["find".into()],
            items: "{find.prs}".into(),
            one_at_a_time,
            carry_on,
            max: 20,
        }];
        d
    }

    fn box_fake() -> Fake {
        let mut fake = Fake::default();
        for t in ["find", "review", "check", "summary"] {
            fake.tools
                .insert(t.into(), tool(t, vec![param("target", false)]));
        }
        fake
    }

    fn started(fake: &Fake) -> Vec<(String, String)> {
        use crate::manifest::command::InputValue;
        fake.started
            .iter()
            .map(|(id, i)| {
                let target = match i.params.get("target") {
                    Some(InputValue::Text(t)) => t.clone(),
                    _ => String::new(),
                };
                (id.clone(), target)
            })
            .collect()
    }

    #[test]
    fn a_box_runs_its_steps_for_each_item_then_what_comes_after() {
        let tmp = tempfile::tempdir().unwrap();
        let conn = crate::db::open(&tmp.path().join("db.sqlite")).unwrap();
        let mut fake = box_fake();
        let d = box_def(false, false);
        assert_eq!(
            validate(&d, &|_, t| fake.tools.get(t).cloned()),
            Vec::<String>::new()
        );
        let id = create_run(&conn, "pl", &d, &BTreeMap::new(), None).unwrap();

        // Only find has a row to start with; the box waits for it.
        assert!(!tick(&conn, &id, &mut fake).unwrap());
        assert_eq!(status(&conn, &id, "each"), StepStatus::Pending);
        finish(
            &mut fake,
            "find",
            RunStatus::Succeeded,
            Some((tmp.path(), "prs: 41, 44\n")),
        );

        // The box starts: a copy of each of its steps for each PR.
        assert!(!tick(&conn, &id, &mut fake).unwrap());
        assert_eq!(status(&conn, &id, "each"), StepStatus::Running);
        let run = get_run(&conn, &id).unwrap().unwrap();
        let copies: Vec<&str> = run
            .def
            .steps
            .iter()
            .filter(|s| s.copy.is_some())
            .map(|s| s.id.as_str())
            .collect();
        assert_eq!(copies, ["review#1", "check#1", "review#2", "check#2"]);
        assert!(!tick(&conn, &id, &mut fake).unwrap());
        assert_eq!(
            started(&fake)[1..],
            [
                ("review#1".to_string(), "41".to_string()),
                ("review#2".to_string(), "44".to_string())
            ]
        );

        // Each item's next step takes its own item's fields.
        finish(
            &mut fake,
            "review#1",
            RunStatus::Succeeded,
            Some((tmp.path(), "verdict: ok\n")),
        );
        finish(
            &mut fake,
            "review#2",
            RunStatus::Succeeded,
            Some((tmp.path(), "verdict: changes\n")),
        );
        assert!(!tick(&conn, &id, &mut fake).unwrap());
        assert_eq!(
            started(&fake)[3..],
            [
                ("check#1".to_string(), "ok".to_string()),
                ("check#2".to_string(), "changes".to_string())
            ]
        );
        assert_eq!(status(&conn, &id, "summary"), StepStatus::Pending);

        // Once every item is done, the box has succeeded and summary gets its count.
        finish(&mut fake, "check#1", RunStatus::Succeeded, None);
        finish(&mut fake, "check#2", RunStatus::Succeeded, None);
        assert!(!tick(&conn, &id, &mut fake).unwrap());
        assert_eq!(status(&conn, &id, "each"), StepStatus::Succeeded);
        assert_eq!(
            started(&fake).last().unwrap(),
            &("summary".to_string(), "2/2".to_string())
        );
        let run = get_run(&conn, &id).unwrap().unwrap();
        let f = box_fields(&run, "each");
        assert_eq!(f["items"], "41 44");
        assert_eq!(f["failed"], "0");
        finish(&mut fake, "summary", RunStatus::Succeeded, None);
        assert!(tick(&conn, &id, &mut fake).unwrap());
        assert_eq!(
            get_run(&conn, &id).unwrap().unwrap().status,
            PipelineStatus::Finished
        );
    }

    #[test]
    fn one_at_a_time_a_failure_stops_the_rest_until_it_is_retried() {
        let tmp = tempfile::tempdir().unwrap();
        let conn = crate::db::open(&tmp.path().join("db.sqlite")).unwrap();
        let mut fake = box_fake();
        let id = create_run(&conn, "pl", &box_def(true, false), &BTreeMap::new(), None).unwrap();
        tick(&conn, &id, &mut fake).unwrap();
        finish(
            &mut fake,
            "find",
            RunStatus::Succeeded,
            Some((tmp.path(), "prs: 41 44\n")),
        );
        tick(&conn, &id, &mut fake).unwrap();
        tick(&conn, &id, &mut fake).unwrap();
        // Only the first item starts.
        assert_eq!(status(&conn, &id, "review#1"), StepStatus::Running);
        assert_eq!(status(&conn, &id, "review#2"), StepStatus::Pending);

        finish(&mut fake, "review#1", RunStatus::Failed, None);
        assert!(tick(&conn, &id, &mut fake).unwrap());
        assert_eq!(status(&conn, &id, "review#2"), StepStatus::NotRun);
        assert_eq!(status(&conn, &id, "each"), StepStatus::Failed);
        assert_eq!(status(&conn, &id, "summary"), StepStatus::NotRun);
        let run = get_run(&conn, &id).unwrap().unwrap();
        assert_eq!(run.status, PipelineStatus::Failed);
        // The box itself can't be retried; its failed step can.
        assert!(!reopen_step(&conn, &run, "each", false).unwrap());
        assert!(reopen_step(&conn, &run, "review#1", false).unwrap());
        assert_eq!(status(&conn, &id, "review#2"), StepStatus::Pending);
        assert_eq!(status(&conn, &id, "summary"), StepStatus::Pending);
        assert!(!tick(&conn, &id, &mut fake).unwrap());
        assert_eq!(status(&conn, &id, "review#1"), StepStatus::Running);
        assert_eq!(status(&conn, &id, "each"), StepStatus::Running);
    }

    #[test]
    fn one_at_a_time_can_carry_on_after_a_failure() {
        let tmp = tempfile::tempdir().unwrap();
        let conn = crate::db::open(&tmp.path().join("db.sqlite")).unwrap();
        let mut fake = box_fake();
        let id = create_run(&conn, "pl", &box_def(true, true), &BTreeMap::new(), None).unwrap();
        tick(&conn, &id, &mut fake).unwrap();
        finish(
            &mut fake,
            "find",
            RunStatus::Succeeded,
            Some((tmp.path(), "prs: 41 44\n")),
        );
        tick(&conn, &id, &mut fake).unwrap();
        tick(&conn, &id, &mut fake).unwrap();
        assert_eq!(status(&conn, &id, "review#2"), StepStatus::Pending);
        finish(&mut fake, "review#1", RunStatus::Failed, None);
        assert!(!tick(&conn, &id, &mut fake).unwrap());
        assert_eq!(status(&conn, &id, "check#1"), StepStatus::NotRun);
        assert_eq!(status(&conn, &id, "review#2"), StepStatus::Running);
        finish(
            &mut fake,
            "review#2",
            RunStatus::Succeeded,
            Some((tmp.path(), "verdict: ok\n")),
        );
        tick(&conn, &id, &mut fake).unwrap();
        finish(&mut fake, "check#2", RunStatus::Succeeded, None);
        assert!(tick(&conn, &id, &mut fake).unwrap());
        let run = get_run(&conn, &id).unwrap().unwrap();
        assert_eq!(status(&conn, &id, "each"), StepStatus::Failed);
        assert_eq!(
            run.steps
                .iter()
                .find(|s| s.step_id == "each")
                .unwrap()
                .reason
                .as_deref(),
            Some("1 of 2 items failed.")
        );
        assert_eq!(status(&conn, &id, "summary"), StepStatus::NotRun);
    }

    #[test]
    fn a_box_with_no_items_succeeds_and_one_with_too_many_fails() {
        let tmp = tempfile::tempdir().unwrap();
        let conn = crate::db::open(&tmp.path().join("db.sqlite")).unwrap();
        for (prs, want, reason) in [
            ("prs: \n", StepStatus::Succeeded, "The list was empty."),
            (
                "prs: 1 2 3\n",
                StepStatus::Failed,
                "The list has 3 items, more than the box's most of 2.",
            ),
        ] {
            let mut fake = box_fake();
            let mut d = box_def(false, false);
            d.for_each[0].max = 2;
            let id = create_run(&conn, "pl", &d, &BTreeMap::new(), None).unwrap();
            tick(&conn, &id, &mut fake).unwrap();
            finish(
                &mut fake,
                "find",
                RunStatus::Succeeded,
                Some((tmp.path(), prs)),
            );
            tick(&conn, &id, &mut fake).unwrap();
            let run = get_run(&conn, &id).unwrap().unwrap();
            let each = run.steps.iter().find(|s| s.step_id == "each").unwrap();
            assert_eq!(each.status, want);
            assert_eq!(each.reason.as_deref(), Some(reason));
            assert!(run.def.steps.iter().all(|s| s.copy.is_none()));
        }
    }
}
