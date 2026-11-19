//! Runs: one execution of a tool. The app creates the row and starts a detached
//! runner (`DevSpace __run <id>`, see `runner.rs`), which owns the process,
//! writes `output.log` and records how it ended. Both sides share the SQLite row.
//!
//! Every run goes this way, whether started from the UI, the menu bar or a
//! schedule. There is no separate sidecar binary, so launchd plists can name
//! the app's own executable. A command is always an argv array, never run
//! through `sh -c` with the user's input in it.
//!
//! A run the user stopped is `cancelled` whatever its exit code ([`mark_ended`]);
//! one whose runner disappeared is marked `lost` by [`reconcile`], which runs at
//! start-up and whenever runs are listed. History pages newest first with a
//! `(created_at, id)` cursor ([`list`]).

pub mod concurrency;
pub mod history;
pub mod launch;
pub mod pipe;
pub mod redact;
pub mod runner;
pub mod slots;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::manifest::command::RunInputs;

/// The report a runner agent's run wrote, kept in the run's folder.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RunReport {
    pub text: String,
    /// Only the first 2 MB is sent.
    pub truncated: bool,
}

const MAX_REPORT: u64 = 2 * 1024 * 1024;

/// Reads `report.md` from a run's folder, if the run kept one. A symlink is
/// never followed.
pub fn report(run_dir: &Path) -> std::io::Result<Option<RunReport>> {
    use std::io::Read;
    let path = run_dir.join(crate::agents::run::RUN_REPORT);
    match std::fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_file() => {
            let mut bytes = Vec::new();
            std::fs::File::open(&path)?
                .take(MAX_REPORT)
                .read_to_end(&mut bytes)?;
            Ok(Some(RunReport {
                text: String::from_utf8_lossy(&bytes).into_owned(),
                truncated: meta.len() > MAX_REPORT,
            }))
        }
        Ok(_) => Ok(None),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum RunStatus {
    Queued,
    Running,
    Succeeded,
    Failed,
    Cancelled,
    /// The runner disappeared without recording an end (machine restarted, killed).
    Lost,
}

impl RunStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            RunStatus::Queued => "queued",
            RunStatus::Running => "running",
            RunStatus::Succeeded => "succeeded",
            RunStatus::Failed => "failed",
            RunStatus::Cancelled => "cancelled",
            RunStatus::Lost => "lost",
        }
    }

    fn parse(s: &str) -> RunStatus {
        match s {
            "queued" => RunStatus::Queued,
            "running" => RunStatus::Running,
            "succeeded" => RunStatus::Succeeded,
            "failed" => RunStatus::Failed,
            "cancelled" => RunStatus::Cancelled,
            _ => RunStatus::Lost,
        }
    }

    pub fn is_finished(self) -> bool {
        !matches!(self, RunStatus::Queued | RunStatus::Running)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Trigger {
    Manual,
    Schedule,
    Tray,
}

impl Trigger {
    pub fn as_str(self) -> &'static str {
        match self {
            Trigger::Manual => "manual",
            Trigger::Schedule => "schedule",
            Trigger::Tray => "tray",
        }
    }

    fn parse(s: &str) -> Trigger {
        match s {
            "schedule" => Trigger::Schedule,
            "tray" => Trigger::Tray,
            _ => Trigger::Manual,
        }
    }
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub id: String,
    pub project_id: String,
    pub tool_id: String,
    /// The tool's name when it ran, so history reads well after a rename.
    pub tool_name: String,
    pub trigger: Trigger,
    pub status: RunStatus,
    pub inputs: RunInputs,
    pub client: Option<String>,
    pub argv: Vec<String>,
    pub cwd: String,
    pub exit_code: Option<i32>,
    /// Why the run failed to start or was stopped by a signal.
    pub error: Option<String>,
    pub interactive: bool,
    pub log_path: String,
    pub created_at: String,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
    /// The schedule that started it, for runs with the `schedule` trigger.
    pub schedule_id: Option<String>,
    /// The `status` field at the top of the report a runner agent's run
    /// kept, e.g. `complete`, or `incomplete: validators_refused`: a run can
    /// succeed with a report that says it couldn't finish its work.
    pub report_status: Option<String>,
    /// The Claude account an agent run used (its slot): the one it was
    /// started on, or the one fail-over moved it to. `None` for scripts and
    /// for runs on Claude Code's own login.
    pub account: Option<String>,
}

/// Most of a kept report read for its `status` field.
const REPORT_HEAD: u64 = 8 * 1024;

/// The `status` field of the report kept beside a run's log
/// (`runs/<id>/report.md`), never read through a symbolic link.
pub fn report_status(log_path: &str) -> Option<String> {
    use std::io::Read;
    let path = Path::new(log_path)
        .parent()?
        .join(crate::agents::run::RUN_REPORT);
    if !std::fs::symlink_metadata(&path).ok()?.is_file() {
        return None;
    }
    let mut head = Vec::new();
    std::fs::File::open(&path)
        .ok()?
        .take(REPORT_HEAD)
        .read_to_end(&mut head)
        .ok()?;
    crate::agents::run::report_fields(&String::from_utf8_lossy(&head))
        .remove("status")
        .filter(|s| !s.is_empty())
}

/// Whether a report's `status` says it couldn't finish its work.
pub fn is_incomplete(status: &str) -> bool {
    status.trim().to_lowercase().starts_with("incomplete")
}

/// What the app records before starting the runner.
pub struct NewRun<'a> {
    pub project_id: &'a str,
    pub tool_id: &'a str,
    pub tool_name: &'a str,
    pub trigger: Trigger,
    pub inputs: &'a RunInputs,
    pub client: Option<&'a str>,
    pub argv: &'a [String],
    pub env: &'a BTreeMap<String, String>,
    pub cwd: &'a Path,
    /// Dotenv files whose secret values the runner hides from the output.
    pub redact_files: &'a [PathBuf],
    pub interactive: bool,
    pub schedule_id: Option<&'a str>,
}

/// What the runner needs that the UI doesn't.
pub struct RunSpec {
    pub argv: Vec<String>,
    pub env: BTreeMap<String, String>,
    /// The run's client, from its `client` param.
    pub client: Option<String>,
    pub cwd: PathBuf,
    pub redact_files: Vec<PathBuf>,
    pub log_path: PathBuf,
}

const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%fZ', 'now')";

const COLUMNS: &str = "id, project_id, tool_id, tool_name, trigger, status, inputs_json, client, \
    argv_json, cwd, exit_code, error, interactive, log_path, created_at, started_at, ended_at, \
    schedule_id, slot";

/// A short id that sorts by creation time, e.g. `19a4b2c3d4e-7f3a`.
pub fn new_id() -> String {
    use std::hash::{BuildHasher, Hasher};
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or_default();
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u128(millis);
    hasher.write_u32(std::process::id());
    format!("{millis:x}-{:04x}", hasher.finish() & 0xffff)
}

fn json<T: Serialize + ?Sized>(value: &T) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "null".into())
}

pub fn insert(conn: &Connection, id: &str, log_path: &Path, new: &NewRun) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO runs (id, project_id, tool_id, tool_name, trigger, status, inputs_json, client,
                           argv_json, env_json, cwd, redact_files_json, interactive, log_path,
                           schedule_id)
         VALUES (?1, ?2, ?3, ?4, ?5, 'queued', ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
        params![
            id,
            new.project_id,
            new.tool_id,
            new.tool_name,
            new.trigger.as_str(),
            json(new.inputs),
            new.client,
            json(&new.argv),
            json(new.env),
            new.cwd.display().to_string(),
            json(&new.redact_files),
            new.interactive,
            log_path.display().to_string(),
            new.schedule_id,
        ],
    )?;
    Ok(())
}

fn row_to_run(row: &Row) -> rusqlite::Result<Run> {
    let inputs: String = row.get(6)?;
    let argv: String = row.get(8)?;
    Ok(Run {
        id: row.get(0)?,
        project_id: row.get(1)?,
        tool_id: row.get(2)?,
        tool_name: row.get(3)?,
        trigger: Trigger::parse(&row.get::<_, String>(4)?),
        status: RunStatus::parse(&row.get::<_, String>(5)?),
        inputs: serde_json::from_str(&inputs).unwrap_or_default(),
        client: row.get(7)?,
        argv: serde_json::from_str(&argv).unwrap_or_default(),
        cwd: row.get(9)?,
        exit_code: row.get(10)?,
        error: row.get(11)?,
        interactive: row.get(12)?,
        log_path: row.get(13)?,
        created_at: row.get(14)?,
        started_at: row.get(15)?,
        ended_at: row.get(16)?,
        schedule_id: row.get(17)?,
        report_status: None,
        // `default` is the queue's name for no account: none to show.
        account: row
            .get::<_, Option<String>>(18)?
            .filter(|a| a != crate::runs::slots::DEFAULT_ACCOUNT),
    })
    .map(|mut run| {
        run.report_status = report_status(&run.log_path);
        run
    })
}

pub fn get(conn: &Connection, id: &str) -> rusqlite::Result<Option<Run>> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM runs WHERE id = ?1"),
        [id],
        row_to_run,
    )
    .optional()
}

/// When a run was going, for matching the agent logs it wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunWindow {
    pub id: String,
    pub started_at: String,
    /// `None` while it's still going.
    pub ended_at: Option<String>,
    /// Its inputs and command, to tell apart runs going at the same time.
    pub text: String,
}

/// Every started run of a project, newest first.
pub fn windows(conn: &Connection, project_id: &str) -> rusqlite::Result<Vec<RunWindow>> {
    let mut stmt = conn.prepare(
        "SELECT id, started_at, ended_at, inputs_json || ' ' || argv_json FROM runs
         WHERE project_id = ?1 AND started_at IS NOT NULL
         ORDER BY started_at DESC",
    )?;
    stmt.query_map([project_id], |row| {
        Ok(RunWindow {
            id: row.get(0)?,
            started_at: row.get(1)?,
            ended_at: row.get(2)?,
            text: row.get(3)?,
        })
    })?
    .collect()
}

/// Which runs to list. Empty fields don't filter.
#[derive(Debug, Default, Clone, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RunFilter {
    pub project_id: Option<String>,
    /// Only used together with `project_id`.
    pub tool_id: Option<String>,
    #[serde(default)]
    pub statuses: Vec<RunStatus>,
    pub trigger: Option<Trigger>,
    pub client: Option<String>,
    /// Text such as a ticket key, matched case-insensitively against the
    /// inputs, the command, the client and the tool's name.
    pub search: Option<String>,
    /// Only runs older than this one, for the next page.
    pub before: Option<RunCursor>,
}

/// A position in the newest-first list: the last run of the previous page.
#[derive(Debug, Clone, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RunCursor {
    pub created_at: String,
    pub id: String,
}

/// Newest first.
pub fn list(conn: &Connection, filter: &RunFilter, limit: u32) -> rusqlite::Result<Vec<Run>> {
    use rusqlite::types::Value;

    let mut clauses: Vec<String> = Vec::new();
    let mut args: Vec<Value> = Vec::new();
    let mut arg = |clauses: &mut Vec<String>, sql: &str, value: Value| {
        args.push(value);
        clauses.push(sql.replace('?', &format!("?{}", args.len())));
    };

    if let Some(project) = non_empty(&filter.project_id) {
        arg(&mut clauses, "project_id = ?", Value::Text(project.into()));
        if let Some(tool) = non_empty(&filter.tool_id) {
            arg(&mut clauses, "tool_id = ?", Value::Text(tool.into()));
        }
    }
    if !filter.statuses.is_empty() {
        let list = filter
            .statuses
            .iter()
            .map(|s| format!("'{}'", s.as_str()))
            .collect::<Vec<_>>()
            .join(", ");
        clauses.push(format!("status IN ({list})"));
    }
    if let Some(trigger) = filter.trigger {
        arg(
            &mut clauses,
            "trigger = ?",
            Value::Text(trigger.as_str().into()),
        );
    }
    if let Some(client) = non_empty(&filter.client) {
        arg(
            &mut clauses,
            "client = ? COLLATE NOCASE",
            Value::Text(client.into()),
        );
    }
    if let Some(search) = non_empty(&filter.search) {
        arg(
            &mut clauses,
            "(inputs_json || ' ' || argv_json || ' ' || COALESCE(client, '') || ' ' || tool_name) \
             LIKE ? ESCAPE '\\'",
            Value::Text(format!("%{}%", escape_like(search.trim()))),
        );
    }
    if let Some(before) = &filter.before {
        args.push(Value::Text(before.created_at.clone()));
        args.push(Value::Text(before.id.clone()));
        let n = args.len();
        clauses.push(format!("(created_at, id) < (?{}, ?{n})", n - 1));
    }

    let filter_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM runs {filter_sql} ORDER BY created_at DESC, id DESC LIMIT {limit}"
    ))?;
    stmt.query_map(rusqlite::params_from_iter(args), row_to_run)?
        .collect()
}

fn non_empty(value: &Option<String>) -> Option<&str> {
    value.as_deref().filter(|v| !v.trim().is_empty())
}

/// Makes `%`, `_` and `\` match themselves in a `LIKE … ESCAPE '\'` pattern.
fn escape_like(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// What the run filters can offer: every tool and client that has runs,
/// including tools no manifest lists any more.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RunFacets {
    pub tools: Vec<ToolFacet>,
    pub clients: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ToolFacet {
    pub project_id: String,
    pub tool_id: String,
    /// The name it had on its latest run.
    pub tool_name: String,
    pub runs: u32,
}

/// `project_id` narrows the clients to one project's runs.
pub fn facets(conn: &Connection, project_id: Option<&str>) -> rusqlite::Result<RunFacets> {
    // SQLite takes bare columns from the row holding MAX(), so `tool_name` is the latest.
    let mut stmt = conn.prepare(
        "SELECT project_id, tool_id, tool_name, MAX(created_at), COUNT(*) FROM runs
         GROUP BY project_id, tool_id ORDER BY project_id, tool_name COLLATE NOCASE",
    )?;
    let tools = stmt
        .query_map([], |r| {
            Ok(ToolFacet {
                project_id: r.get(0)?,
                tool_id: r.get(1)?,
                tool_name: r.get(2)?,
                runs: r.get(4)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    let mut stmt = conn.prepare(
        "SELECT DISTINCT client FROM runs
         WHERE client IS NOT NULL AND client != '' AND (?1 IS NULL OR project_id = ?1)
         ORDER BY client COLLATE NOCASE",
    )?;
    let clients = stmt
        .query_map([project_id], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    Ok(RunFacets { tools, clients })
}

pub fn spec(conn: &Connection, id: &str) -> rusqlite::Result<Option<RunSpec>> {
    conn.query_row(
        "SELECT argv_json, env_json, cwd, redact_files_json, log_path, client FROM runs WHERE id = ?1",
        [id],
        |row| {
            let argv: String = row.get(0)?;
            let env: String = row.get(1)?;
            let redact: String = row.get(3)?;
            Ok(RunSpec {
                argv: serde_json::from_str(&argv).unwrap_or_default(),
                env: serde_json::from_str(&env).unwrap_or_default(),
                cwd: PathBuf::from(row.get::<_, String>(2)?),
                redact_files: serde_json::from_str(&redact).unwrap_or_default(),
                log_path: PathBuf::from(row.get::<_, String>(4)?),
                client: row.get(5)?,
            })
        },
    )
    .optional()
}

pub fn set_runner_pid(conn: &Connection, id: &str, pid: u32) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE runs SET runner_pid = ?2 WHERE id = ?1",
        params![id, pid],
    )?;
    Ok(())
}

pub fn mark_running(conn: &Connection, id: &str, pid: u32) -> rusqlite::Result<()> {
    conn.execute(
        &format!(
            "UPDATE runs SET status = 'running', pid = ?2, pgid = ?2, started_at = {NOW}
             WHERE id = ?1 AND status = 'queued'"
        ),
        params![id, pid],
    )?;
    Ok(())
}

/// Records how a run ended. A run the user asked to stop counts as cancelled
/// whatever its exit code.
pub fn mark_ended(
    conn: &Connection,
    id: &str,
    exit_code: Option<i32>,
    error: Option<&str>,
) -> rusqlite::Result<RunStatus> {
    let stop_requested: bool = conn
        .query_row(
            "SELECT stop_requested_at IS NOT NULL FROM runs WHERE id = ?1",
            [id],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(false);
    let status = if stop_requested {
        RunStatus::Cancelled
    } else if exit_code == Some(0) && error.is_none() {
        RunStatus::Succeeded
    } else {
        RunStatus::Failed
    };
    conn.execute(
        &format!(
            "UPDATE runs SET status = ?2, exit_code = ?3, error = ?4, ended_at = {NOW}
             WHERE id = ?1 AND status IN ('queued', 'running')"
        ),
        params![id, status.as_str(), exit_code, error],
    )?;
    Ok(status)
}

pub fn request_stop(conn: &Connection, id: &str) -> rusqlite::Result<()> {
    conn.execute(
        &format!(
            "UPDATE runs SET stop_requested_at = {NOW} WHERE id = ?1 AND stop_requested_at IS NULL"
        ),
        [id],
    )?;
    Ok(())
}

/// The process group to signal and the runner's pid, for a run that hasn't ended.
pub fn process_ids(
    conn: &Connection,
    id: &str,
) -> rusqlite::Result<Option<(Option<i32>, Option<i32>)>> {
    conn.query_row(
        "SELECT pgid, runner_pid FROM runs WHERE id = ?1 AND status IN ('queued', 'running')",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
}

/// Marks unfinished runs whose runner is gone as lost. Runs created in the last
/// 30 seconds without a runner pid are left alone: their runner is starting.
pub fn reconcile(conn: &Connection) -> rusqlite::Result<usize> {
    let mut stmt = conn.prepare(
        "SELECT id, runner_pid, (julianday('now') - julianday(created_at)) * 86400
         FROM runs WHERE status IN ('queued', 'running')",
    )?;
    let candidates: Vec<(String, Option<i32>, f64)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;

    let mut lost = 0;
    for (id, runner_pid, age_secs) in candidates {
        let gone = match runner_pid {
            Some(pid) => !process_alive(pid),
            None => age_secs > 30.0,
        };
        if gone {
            lost += conn.execute(
                &format!(
                    "UPDATE runs SET status = 'lost', ended_at = {NOW},
                     error = COALESCE(error, 'DevSpace lost track of this run: its runner stopped without recording how it ended.')
                     WHERE id = ?1 AND status IN ('queued', 'running')"
                ),
                [&id],
            )?;
        }
    }
    Ok(lost)
}

/// Seconds since 1970 for the UTC times SQLite writes (`2026-11-03T15:59:36.182Z`).
pub fn iso_seconds(iso: &str) -> Option<i64> {
    let num = |range: std::ops::Range<usize>| iso.get(range)?.parse::<i64>().ok();
    let (y, m, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (hh, mm, ss) = (num(11..13)?, num(14..16)?, num(17..19)?);
    // Days from the civil date (Howard Hinnant's algorithm).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + hh * 3600 + mm * 60 + ss)
}

pub fn process_alive(pid: i32) -> bool {
    // SAFETY: signal 0 only checks the process exists and can be signalled.
    let r = unsafe { libc::kill(pid, 0) };
    r == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// The inputs a tool was last run with, to prefill its form.
pub fn last_inputs(
    conn: &Connection,
    project_id: &str,
    tool_id: &str,
) -> rusqlite::Result<Option<RunInputs>> {
    let json: Option<String> = conn
        .query_row(
            "SELECT inputs_json FROM runs WHERE project_id = ?1 AND tool_id = ?2 AND trigger = 'manual'
             ORDER BY created_at DESC, id DESC LIMIT 1",
            [project_id, tool_id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(json.and_then(|j| serde_json::from_str(&j).ok()))
}

/// Every run of a tool with its log's path, newest first, for matching runs
/// to what they kept in their folders.
pub fn log_paths_for_tool(
    conn: &rusqlite::Connection,
    project_id: &str,
    tool_id: &str,
) -> rusqlite::Result<Vec<(String, String)>> {
    let mut stmt = conn.prepare(
        "SELECT id, log_path FROM runs WHERE project_id = ?1 AND tool_id = ?2 ORDER BY created_at DESC LIMIT 2000",
    )?;
    let rows = stmt.query_map([project_id, tool_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    rows.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    #[test]
    fn reads_the_status_of_the_report_a_run_kept() {
        let tmp = tempfile::tempdir().unwrap();
        let log = tmp.path().join("output.log");
        let log = log.to_string_lossy();
        assert_eq!(report_status(&log), None);
        std::fs::write(
            tmp.path().join(crate::agents::run::RUN_REPORT),
            "status: incomplete: validators_refused\nconfirmed: 2\n\n# Audit\n",
        )
        .unwrap();
        let status = report_status(&log).unwrap();
        assert_eq!(status, "incomplete: validators_refused");
        assert!(is_incomplete(&status));
        assert!(!is_incomplete("complete"));

        // Never through a symbolic link.
        let other = tmp.path().join("other");
        std::fs::create_dir(&other).unwrap();
        std::os::unix::fs::symlink(
            tmp.path().join(crate::agents::run::RUN_REPORT),
            other.join(crate::agents::run::RUN_REPORT),
        )
        .unwrap();
        assert_eq!(
            report_status(&other.join("output.log").to_string_lossy()),
            None
        );
    }

    pub(crate) fn new_run<'a>(
        inputs: &'a RunInputs,
        argv: &'a [String],
        env: &'a BTreeMap<String, String>,
        cwd: &'a Path,
    ) -> NewRun<'a> {
        NewRun {
            project_id: "jira-pickup",
            tool_id: "pickup",
            tool_name: "Pick up tickets",
            trigger: Trigger::Manual,
            inputs,
            client: Some("FP_BAU"),
            argv,
            env,
            cwd,
            redact_files: &[],
            interactive: false,
            schedule_id: None,
        }
    }

    fn setup() -> (tempfile::TempDir, Connection) {
        let dir = tempfile::tempdir().unwrap();
        let conn = db::open(&dir.path().join("t.db")).unwrap();
        (dir, conn)
    }

    #[test]
    fn reads_the_report_a_run_kept() {
        let dir = tempfile::tempdir().unwrap();
        let run = dir.path();
        assert!(report(run).unwrap().is_none());
        std::fs::write(run.join("report.md"), "size: S\n").unwrap();
        let r = report(run).unwrap().unwrap();
        assert_eq!(r.text, "size: S\n");
        assert!(!r.truncated);

        // Never through a symlink.
        let other = tempfile::tempdir().unwrap();
        std::fs::write(other.path().join("secret.md"), "no").unwrap();
        std::fs::remove_file(run.join("report.md")).unwrap();
        std::os::unix::fs::symlink(other.path().join("secret.md"), run.join("report.md")).unwrap();
        assert!(report(run).unwrap().is_none());
    }

    #[test]
    fn records_a_run_from_start_to_end() {
        let (dir, conn) = setup();
        let inputs = RunInputs::default();
        let argv = vec!["./agent-pickup.sh".to_string(), "FP_BAU".to_string()];
        let env = BTreeMap::from([("DRY_RUN".to_string(), "1".to_string())]);
        insert(
            &conn,
            "r1",
            &dir.path().join("r1.log"),
            &new_run(&inputs, &argv, &env, dir.path()),
        )
        .unwrap();

        let run = get(&conn, "r1").unwrap().unwrap();
        assert_eq!(run.status, RunStatus::Queued);
        assert_eq!(run.argv, argv);
        assert_eq!(run.client.as_deref(), Some("FP_BAU"));
        assert_eq!(spec(&conn, "r1").unwrap().unwrap().env, env);

        mark_running(&conn, "r1", 4242).unwrap();
        assert_eq!(process_ids(&conn, "r1").unwrap(), Some((Some(4242), None)));
        assert_eq!(
            mark_ended(&conn, "r1", Some(1), None).unwrap(),
            RunStatus::Failed
        );

        let run = get(&conn, "r1").unwrap().unwrap();
        assert_eq!(run.status, RunStatus::Failed);
        assert_eq!(run.exit_code, Some(1));
        assert!(run.ended_at.is_some());
        assert_eq!(process_ids(&conn, "r1").unwrap(), None);
    }

    #[test]
    fn a_stopped_run_is_cancelled_whatever_its_exit_code() {
        let (dir, conn) = setup();
        let (inputs, env) = (RunInputs::default(), BTreeMap::new());
        insert(
            &conn,
            "r1",
            &dir.path().join("r1.log"),
            &new_run(&inputs, &[], &env, dir.path()),
        )
        .unwrap();
        mark_running(&conn, "r1", 1).unwrap();
        request_stop(&conn, "r1").unwrap();
        assert_eq!(
            mark_ended(&conn, "r1", Some(0), None).unwrap(),
            RunStatus::Cancelled
        );
    }

    #[test]
    fn reconcile_marks_runs_with_a_dead_runner_as_lost() {
        let (dir, conn) = setup();
        let (inputs, env) = (RunInputs::default(), BTreeMap::new());
        for id in ["dead", "alive", "starting"] {
            insert(
                &conn,
                id,
                &dir.path().join("x.log"),
                &new_run(&inputs, &[], &env, dir.path()),
            )
            .unwrap();
        }
        // A pid that can't exist, and this test process.
        set_runner_pid(&conn, "dead", 999_999).unwrap();
        set_runner_pid(&conn, "alive", std::process::id()).unwrap();

        assert_eq!(reconcile(&conn).unwrap(), 1);
        assert_eq!(get(&conn, "dead").unwrap().unwrap().status, RunStatus::Lost);
        assert_eq!(
            get(&conn, "alive").unwrap().unwrap().status,
            RunStatus::Queued
        );
        assert_eq!(
            get(&conn, "starting").unwrap().unwrap().status,
            RunStatus::Queued
        );
    }

    #[test]
    fn lists_newest_first_and_remembers_last_inputs() {
        let (dir, conn) = setup();
        let env = BTreeMap::new();
        let first: RunInputs =
            serde_json::from_value(serde_json::json!({ "params": { "client": "FP_BAU" } }))
                .unwrap();
        let second: RunInputs =
            serde_json::from_value(serde_json::json!({ "params": { "client": "FP_1P" } })).unwrap();
        insert(
            &conn,
            "a",
            &dir.path().join("a.log"),
            &new_run(&first, &[], &env, dir.path()),
        )
        .unwrap();
        insert(
            &conn,
            "b",
            &dir.path().join("b.log"),
            &new_run(&second, &[], &env, dir.path()),
        )
        .unwrap();

        let ids: Vec<String> = list(&conn, &RunFilter::default(), 10)
            .unwrap()
            .into_iter()
            .map(|r| r.id)
            .collect();
        assert_eq!(ids, ["b", "a"]);
        let other = RunFilter {
            project_id: Some("other".into()),
            ..Default::default()
        };
        assert!(list(&conn, &other, 10).unwrap().is_empty());
        assert_eq!(
            last_inputs(&conn, "jira-pickup", "pickup").unwrap(),
            Some(second)
        );
    }

    #[test]
    fn filters_runs_and_pages_through_them() {
        let (dir, conn) = setup();
        let env = BTreeMap::new();
        let add = |id: &str, project: &str, client: Option<&str>, keys: &[&str], status: &str| {
            let inputs: RunInputs = serde_json::from_value(serde_json::json!({
                "params": { "keys": keys }
            }))
            .unwrap();
            insert(
                &conn,
                id,
                &dir.path().join("x.log"),
                &NewRun {
                    project_id: project,
                    client,
                    ..new_run(&inputs, &[], &env, dir.path())
                },
            )
            .unwrap();
            conn.execute(
                "UPDATE runs SET status = ?2, created_at = ?3 WHERE id = ?1",
                params![id, status, format!("2026-11-0{}T10:00:00.000Z", &id[1..])],
            )
            .unwrap();
        };
        add("r1", "fp-bau", Some("FP_BAU"), &["PXM-1817"], "failed");
        add("r2", "fp-bau", Some("FP_BAU"), &["PXM-2000"], "succeeded");
        add("r3", "jira-pickup", Some("FP_1P"), &["PXM-1817"], "failed");
        add("r4", "fp-bau", None, &[], "lost");

        let ids = |filter: RunFilter, limit| -> Vec<String> {
            list(&conn, &filter, limit)
                .unwrap()
                .into_iter()
                .map(|r| r.id)
                .collect()
        };
        assert_eq!(ids(RunFilter::default(), 10), ["r4", "r3", "r2", "r1"]);

        // "Failed fp-bau runs", counting lost ones as failed.
        let failed_fp_bau = RunFilter {
            project_id: Some("fp-bau".into()),
            statuses: vec![RunStatus::Failed, RunStatus::Lost],
            ..Default::default()
        };
        assert_eq!(ids(failed_fp_bau, 10), ["r4", "r1"]);

        let by_key = RunFilter {
            search: Some("pxm-1817".into()),
            ..Default::default()
        };
        assert_eq!(ids(by_key, 10), ["r3", "r1"]);

        let by_client = RunFilter {
            client: Some("fp_bau".into()),
            trigger: Some(Trigger::Manual),
            ..Default::default()
        };
        assert_eq!(ids(by_client, 10), ["r2", "r1"]);

        // LIKE wildcards in the search are plain text.
        let wildcard = RunFilter {
            search: Some("%".into()),
            ..Default::default()
        };
        assert!(ids(wildcard, 10).is_empty());

        // The next page starts after the last run of the previous one.
        let first = list(&conn, &RunFilter::default(), 2).unwrap();
        let last = first.last().unwrap();
        let next = RunFilter {
            before: Some(RunCursor {
                created_at: last.created_at.clone(),
                id: last.id.clone(),
            }),
            ..Default::default()
        };
        assert_eq!(ids(next, 2), ["r2", "r1"]);

        let facets = facets(&conn, None).unwrap();
        assert_eq!(facets.clients, ["FP_1P", "FP_BAU"]);
        assert_eq!(
            facets
                .tools
                .iter()
                .map(|t| (t.project_id.as_str(), t.runs))
                .collect::<Vec<_>>(),
            [("fp-bau", 3), ("jira-pickup", 1)]
        );
        assert_eq!(
            super::facets(&conn, Some("jira-pickup")).unwrap().clients,
            ["FP_1P"]
        );
    }

    #[test]
    fn reads_sqlite_times() {
        assert_eq!(iso_seconds("1970-01-01T00:00:00.000Z"), Some(0));
        assert_eq!(iso_seconds("2026-11-03T15:59:36.182Z"), Some(1_793_721_576));
        assert_eq!(iso_seconds("2024-02-29T12:00:00Z"), Some(1_709_208_000));
        assert_eq!(iso_seconds("nope"), None);
    }

    #[test]
    fn ids_are_unique_and_sortable() {
        let a = new_id();
        std::thread::sleep(std::time::Duration::from_millis(2));
        let b = new_id();
        assert_ne!(a, b);
        assert!(a < b, "{a} < {b}");
    }
}
