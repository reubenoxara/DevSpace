//! Commands for Home: everything it shows in one call, and the seen marks
//! that take a failed run or its refused calls off it.

use tauri::{AppHandle, Manager};

use crate::agentlogs::sessions::{self, AgentLogs};
use crate::db::Db;
use crate::error::AppResult;
use crate::home::{self, HomeSummary};
use crate::manifest::Registry;
use crate::paths::AppPaths;

/// What needs the user, what's running and queued, the Claude accounts,
/// what's scheduled for later today and this week's numbers.
#[tauri::command]
#[specta::specta]
pub async fn home_summary(app: AppHandle) -> AppResult<HomeSummary> {
    let db = app.state::<Db>();
    let projects = app.state::<Registry>().get_or_scan(&db)?;
    let runs_dir = app.state::<AppPaths>().runs_dir();
    let now = home::now_secs();
    let mut summary = {
        let conn = db.lock()?;
        crate::runs::reconcile(&conn)?;
        home::summary(
            &conn,
            &home::Context {
                now,
                runs_dir: &runs_dir,
                projects: &projects,
            },
        )?
    };
    // This week's agent spend, from the same session logs Spend reads. The
    // sessions aren't matched to runs here, so no run windows are needed.
    let logs = app.state::<AgentLogs>();
    let listed: Vec<_> = projects
        .iter()
        .filter(|p| p.errors.is_empty())
        .filter_map(|p| Some((p, p.manifest.as_ref()?)))
        .flat_map(|(p, m)| sessions::list(&logs, p, m, &[]))
        .collect();
    let (spend, count) = home::spend_since(&listed, home::week_start(now));
    summary.week.spend_usd = spend;
    summary.week.sessions = count;
    Ok(summary)
}

/// The run's page showed it finished: it leaves Home's failed runs and
/// incomplete reports.
#[tauri::command]
#[specta::specta]
pub fn mark_run_seen(app: AppHandle, id: String) -> AppResult<bool> {
    Ok(home::mark_seen(&*app.state::<Db>().lock()?, &id)?)
}

/// The run's Refused tab was opened: its refused calls leave Home.
#[tauri::command]
#[specta::specta]
pub fn mark_refusals_seen(app: AppHandle, id: String) -> AppResult<bool> {
    Ok(home::mark_refusals_seen(&*app.state::<Db>().lock()?, &id)?)
}
