//! Commands for Evaluate: an agent's test set, and comparisons of it and its
//! variants over that set, with their results and the user's blind ratings.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::Serialize;
use specta::Type;
use tauri::{AppHandle, Manager};

use crate::agentlogs::sessions::{self, AgentLogs};
use crate::agents::evaluate::{self, Estimate, Evaluation, FieldCheck, TestCase, TestSet};
use crate::agents::{self, Found};
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::manifest::Registry;
use crate::paths::AppPaths;
use crate::runs;
use crate::shell_env::ShellEnv;

/// The project's agents, and the one named with the original it shares a
/// test set and comparisons with.
fn group(app: &AppHandle, project_id: &str, agent_id: &str) -> AppResult<(Vec<Found>, Found)> {
    let (project, manifest) = app
        .state::<Registry>()
        .find_project(&app.state::<Db>(), project_id)?;
    let pattern = manifest
        .agents
        .as_deref()
        .ok_or_else(|| AppError::Invalid("Evaluate is for runner agents.".into()))?;
    let (found, _) = agents::find(&PathBuf::from(&project.dir), pattern);
    let agent = found
        .iter()
        .find(|a| a.id == agent_id)
        .ok_or_else(|| AppError::NotFound(format!("agent {agent_id}")))?;
    let original = evaluate::original(agent, &found).clone();
    Ok((found, original))
}

/// Costs of each agent's finished sessions so far, by agent id.
fn costs(app: &AppHandle, project_id: &str) -> AppResult<BTreeMap<String, Vec<f64>>> {
    let db = app.state::<Db>();
    let (project, manifest) = app.state::<Registry>().find_project(&db, project_id)?;
    let windows = runs::windows(&*db.lock()?, project_id)?;
    let mut out: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    for s in sessions::list(&app.state::<AgentLogs>(), &project, &manifest, &windows) {
        if let (Some(agent), Some(cost), true) = (s.id.split('/').next(), s.cost_usd, s.finished) {
            out.entry(agent.to_string()).or_default().push(cost);
        }
    }
    Ok(out)
}

#[tauri::command]
#[specta::specta]
pub fn agent_tests(app: AppHandle, project_id: String, agent_id: String) -> AppResult<TestSet> {
    let (_, original) = group(&app, &project_id, &agent_id)?;
    evaluate::read_tests(&original).map_err(AppError::Invalid)
}

#[tauri::command]
#[specta::specta]
pub fn save_agent_tests(
    app: AppHandle,
    project_id: String,
    agent_id: String,
    version: String,
    tests: Vec<TestCase>,
) -> AppResult<TestSet> {
    let (_, original) = group(&app, &project_id, &agent_id)?;
    evaluate::save_tests(&original, &version, &tests).map_err(AppError::Invalid)
}

/// The agent and its variants, which a comparison can include.
fn members(found: &[Found], original: &Found) -> Vec<String> {
    found
        .iter()
        .filter(|a| a.id == original.id || a.def.variant_of.as_deref() == Some(&original.id))
        .map(|a| a.id.clone())
        .collect()
}

fn chosen(
    app: &AppHandle,
    project_id: &str,
    agent_id: &str,
    agents: &[String],
    test_ids: &[String],
) -> AppResult<(Found, Vec<TestCase>)> {
    let (found, original) = group(app, project_id, agent_id)?;
    let allowed = members(&found, &original);
    if agents.is_empty() || agents.iter().any(|a| !allowed.contains(a)) {
        return Err(AppError::Invalid(
            "Pick the agent and its variants to compare.".into(),
        ));
    }
    let set = evaluate::read_tests(&original).map_err(AppError::Invalid)?;
    let tests: Vec<TestCase> = set
        .tests
        .into_iter()
        .filter(|t| test_ids.contains(&t.id))
        .collect();
    if tests.is_empty() {
        return Err(AppError::Invalid("Pick at least one test.".into()));
    }
    Ok((original, tests))
}

/// How many runs a comparison makes, and what it may cost from each agent's
/// past runs.
#[tauri::command]
#[specta::specta]
pub fn estimate_evaluation(
    app: AppHandle,
    project_id: String,
    agent_id: String,
    agents: Vec<String>,
    test_ids: Vec<String>,
) -> AppResult<Estimate> {
    let (_, tests) = chosen(&app, &project_id, &agent_id, &agents, &test_ids)?;
    Ok(evaluate::estimate(
        &agents,
        tests.len(),
        &costs(&app, &project_id)?,
    ))
}

/// Starts a comparison: its coordinator runs the pairs a few at a time.
#[tauri::command]
#[specta::specta]
pub fn start_evaluation(
    app: AppHandle,
    project_id: String,
    agent_id: String,
    agents: Vec<String>,
    test_ids: Vec<String>,
    concurrency: u32,
) -> AppResult<Evaluation> {
    let (original, tests) = chosen(&app, &project_id, &agent_id, &agents, &test_ids)?;
    let estimate = evaluate::estimate(&agents, tests.len(), &costs(&app, &project_id)?);
    let paths = app.state::<AppPaths>();
    let db_path = paths.db_path();
    let id = {
        let conn = app.state::<Db>();
        let conn = conn.lock()?;
        evaluate::create(
            &conn,
            &project_id,
            &original.id,
            &agents,
            &tests,
            concurrency,
            estimate.cost,
        )?
    };
    let exe = std::env::current_exe().map_err(|e| AppError::Io(e.to_string()))?;
    let env = app.state::<ShellEnv>().get();
    evaluate::spawn(&exe, &db_path, &id, &env)?;
    let conn = app.state::<Db>();
    let conn = conn.lock()?;
    evaluate::get(&conn, &id)?.ok_or_else(|| AppError::NotFound(format!("evaluation {id}")))
}

#[tauri::command]
#[specta::specta]
pub fn list_evaluations(
    app: AppHandle,
    project_id: String,
    agent_id: String,
) -> AppResult<Vec<Evaluation>> {
    let (_, original) = group(&app, &project_id, &agent_id)?;
    Ok(evaluate::list(
        &*app.state::<Db>().lock()?,
        &project_id,
        &original.id,
    )?)
}

/// Stops starting new runs; the ones already going finish.
#[tauri::command]
#[specta::specta]
pub fn stop_evaluation(app: AppHandle, id: String) -> AppResult<()> {
    let conn = app.state::<Db>();
    let conn = conn.lock()?;
    if evaluate::get(&conn, &id)?.is_some_and(|e| e.status == "running") {
        evaluate::set_status(&conn, &id, "stopped")?;
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn rate_run(
    app: AppHandle,
    evaluation_id: String,
    run_id: String,
    score: u8,
    note: Option<String>,
) -> AppResult<()> {
    let conn = app.state::<Db>();
    let conn = conn.lock()?;
    let belongs = evaluate::pairs(&conn, &evaluation_id)?
        .iter()
        .any(|p| p.run_id.as_deref() == Some(run_id.as_str()));
    if !belongs {
        return Err(AppError::Invalid(
            "That run isn't part of this comparison.".into(),
        ));
    }
    evaluate::rate(&conn, &evaluation_id, &run_id, score, note.as_deref())?;
    Ok(())
}

/// One pair of a comparison, scored.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PairView {
    pub position: u32,
    pub agent_id: String,
    pub test: TestCase,
    pub run_id: Option<String>,
    /// Why it couldn't start.
    pub error: Option<String>,
    /// `waiting`, or the run's status.
    pub status: String,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
    pub cost_usd: Option<f64>,
    pub turns: Option<u32>,
    pub refusals: u32,
    pub fields: Vec<FieldCheck>,
    pub has_report: bool,
    pub rating: Option<u8>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EvaluationView {
    #[serde(flatten)]
    pub evaluation: Evaluation,
    pub pairs: Vec<PairView>,
}

#[tauri::command]
#[specta::specta]
pub async fn evaluation_view(app: AppHandle, id: String) -> AppResult<EvaluationView> {
    let db = app.state::<Db>();
    let (evaluation, pairs, ratings) = {
        let conn = db.lock()?;
        let _ = runs::reconcile(&conn);
        let e = evaluate::get(&conn, &id)?
            .ok_or_else(|| AppError::NotFound(format!("evaluation {id}")))?;
        let p = evaluate::pairs(&conn, &id)?;
        let r = evaluate::ratings(&conn, &id)?;
        (e, p, r)
    };
    let (project, manifest) = app
        .state::<Registry>()
        .find_project(&db, &evaluation.project_id)?;
    let windows = runs::windows(&*db.lock()?, &evaluation.project_id)?;
    let by_run: BTreeMap<String, (Option<f64>, Option<u32>)> =
        sessions::list(&app.state::<AgentLogs>(), &project, &manifest, &windows)
            .into_iter()
            .filter_map(|s| s.run_id.clone().map(|r| (r, (s.cost_usd, s.turns))))
            .collect();
    let runs_dir = app.state::<AppPaths>().runs_dir();
    let mut views = Vec::new();
    for p in pairs {
        let run = match &p.run_id {
            Some(r) => runs::get(&*db.lock()?, r)?,
            None => None,
        };
        let dir = run
            .as_ref()
            .map(|r| PathBuf::from(&r.log_path))
            .and_then(|l| l.parent().map(PathBuf::from))
            .filter(|d| d.starts_with(&runs_dir));
        let report = dir.as_deref().and_then(|d| runs::report(d).ok().flatten());
        let refusals = dir
            .as_deref()
            .map(|d| agents::allow::read_kept(d).map(|k| k.len()).unwrap_or(0))
            .unwrap_or(0);
        let (cost, turns) = p
            .run_id
            .as_ref()
            .and_then(|r| by_run.get(r).copied())
            .unwrap_or((None, None));
        let rating = p.run_id.as_ref().and_then(|r| ratings.get(r));
        views.push(PairView {
            position: p.position as u32,
            status: match (&run, &p.error) {
                (Some(r), _) => serde_json::to_value(r.status)
                    .ok()
                    .and_then(|v| v.as_str().map(String::from))
                    .unwrap_or_default(),
                (None, Some(_)) => "failed".into(),
                (None, None) => "waiting".into(),
            },
            started_at: run.as_ref().and_then(|r| r.started_at.clone()),
            ended_at: run.as_ref().and_then(|r| r.ended_at.clone()),
            fields: report
                .as_ref()
                .map(|r| evaluate::check_fields(&p.test.expected, &r.text))
                .unwrap_or_default(),
            has_report: report.is_some(),
            cost_usd: cost,
            turns,
            refusals: refusals as u32,
            rating: rating.map(|r| r.0),
            note: rating.and_then(|r| r.1.clone()),
            agent_id: p.agent_id,
            test: p.test,
            run_id: p.run_id,
            error: p.error,
        });
    }
    Ok(EvaluationView {
        evaluation,
        pairs: views,
    })
}

/// One attempt of an agent on a ticket, for Compare with last attempt.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Attempt {
    pub run_id: String,
    pub created_at: String,
    pub version: Option<String>,
    pub report: Option<String>,
    pub cost_usd: Option<f64>,
    pub turns: Option<u32>,
    pub refusals: u32,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AttemptComparison {
    pub previous: Attempt,
    pub this: Attempt,
}

/// The `--target` an agent run named, if any.
fn target_of(argv: &[String]) -> Option<&str> {
    argv.windows(2)
        .find(|w| w[0] == "--target")
        .map(|w| w[1].as_str())
}

/// This agent run and the one before it on the same ticket (or, for agents
/// without one, the same client).
#[tauri::command]
#[specta::specta]
pub async fn compare_with_last_attempt(
    app: AppHandle,
    run_id: String,
) -> AppResult<Option<AttemptComparison>> {
    let db = app.state::<Db>();
    let runs_dir = app.state::<AppPaths>().runs_dir();
    let (this_run, candidates) = {
        let conn = db.lock()?;
        let Some(run) = runs::get(&conn, &run_id)? else {
            return Ok(None);
        };
        if run.argv.get(1).map(String::as_str) != Some(agents::AGENT_ARG) {
            return Ok(None);
        }
        let ids = runs::log_paths_for_tool(&conn, &run.project_id, &run.tool_id)?;
        let mut others = Vec::new();
        for (id, _) in ids {
            if id != run.id
                && let Some(r) = runs::get(&conn, &id)?
            {
                others.push(r);
            }
        }
        (run, others)
    };
    let same = |r: &runs::Run| {
        r.created_at < this_run.created_at
            && target_of(&r.argv) == target_of(&this_run.argv)
            && r.client == this_run.client
            && !matches!(r.status, runs::RunStatus::Queued | runs::RunStatus::Running)
    };
    let Some(previous) = candidates
        .into_iter()
        .filter(same)
        .max_by(|a, b| a.created_at.cmp(&b.created_at))
    else {
        return Ok(None);
    };
    let (project, manifest) = app
        .state::<Registry>()
        .find_project(&db, &this_run.project_id)?;
    let windows = runs::windows(&*db.lock()?, &this_run.project_id)?;
    let by_run: BTreeMap<String, (Option<f64>, Option<u32>)> =
        sessions::list(&app.state::<AgentLogs>(), &project, &manifest, &windows)
            .into_iter()
            .filter_map(|s| s.run_id.clone().map(|r| (r, (s.cost_usd, s.turns))))
            .collect();
    let attempt = |r: &runs::Run| {
        let dir = PathBuf::from(&r.log_path)
            .parent()
            .map(PathBuf::from)
            .filter(|d| d.starts_with(&runs_dir));
        let (cost, turns) = by_run.get(&r.id).copied().unwrap_or((None, None));
        Attempt {
            run_id: r.id.clone(),
            created_at: r.created_at.clone(),
            version: dir.as_deref().and_then(agents::versions::of_run),
            report: dir
                .as_deref()
                .and_then(|d| runs::report(d).ok().flatten())
                .map(|r| r.text),
            cost_usd: cost,
            turns,
            refusals: dir
                .as_deref()
                .map(|d| {
                    agents::allow::read_kept(d)
                        .map(|k| k.len() as u32)
                        .unwrap_or(0)
                })
                .unwrap_or(0),
        }
    };
    Ok(Some(AttemptComparison {
        previous: attempt(&previous),
        this: attempt(&this_run),
    }))
}
