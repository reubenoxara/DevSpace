//! Keeping run history in check: deleting a run with its log folder, and the
//! retention cleanup DevSpace runs at start-up and when the setting changes.
//! Runs that haven't finished are never deleted. By default runs are kept 90
//! days, and at most 500 per tool; only folders named like run ids are removed.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use specta::Type;

use super::RunStatus;
use crate::settings;

const RETENTION_KEY: &str = "history.retention";

/// A run folder with no row is left alone this long: `start_run` creates the
/// folder just before the row.
pub const ORPHAN_AGE: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Retention {
    /// Finished runs older than this many days are deleted.
    pub keep_days: u32,
    /// Only this many of each tool's newest runs are kept.
    pub keep_per_tool: u32,
}

impl Default for Retention {
    fn default() -> Self {
        Self {
            keep_days: 90,
            keep_per_tool: 500,
        }
    }
}

impl Retention {
    pub fn validate(&self) -> Result<(), String> {
        if !(1..=3650).contains(&self.keep_days) {
            return Err("Keep runs for between 1 and 3650 days.".into());
        }
        if !(10..=10_000).contains(&self.keep_per_tool) {
            return Err("Keep between 10 and 10,000 runs per tool.".into());
        }
        Ok(())
    }
}

pub fn retention(conn: &Connection) -> rusqlite::Result<Retention> {
    Ok(settings::get(conn, RETENTION_KEY)?.unwrap_or_default())
}

pub fn set_retention(conn: &Connection, retention: &Retention) -> rusqlite::Result<()> {
    settings::set(conn, RETENTION_KEY, retention)
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CleanupReport {
    pub runs_deleted: u32,
    /// Log folders removed, including ones left without a run.
    pub folders_deleted: u32,
}

/// Deletes finished runs older than `keep_days` or beyond each tool's newest
/// `keep_per_tool`, with their log folders, then removes run folders older than
/// `orphan_age` that have no run.
pub fn cleanup(
    conn: &Connection,
    runs_dir: &Path,
    retention: &Retention,
    orphan_age: Duration,
) -> rusqlite::Result<CleanupReport> {
    let mut stmt = conn.prepare(
        "SELECT id FROM (
            SELECT id, status, created_at,
                   ROW_NUMBER() OVER (PARTITION BY project_id, tool_id
                                      ORDER BY created_at DESC, id DESC) AS n
            FROM runs)
         WHERE status NOT IN ('queued', 'running')
           AND (created_at < strftime('%Y-%m-%dT%H:%M:%fZ', 'now', ?1) OR n > ?2)",
    )?;
    let ids: Vec<String> = stmt
        .query_map(
            rusqlite::params![
                format!("-{} days", retention.keep_days),
                retention.keep_per_tool
            ],
            |r| r.get(0),
        )?
        .collect::<Result<_, _>>()?;

    let mut report = CleanupReport::default();
    for id in &ids {
        report.runs_deleted += conn.execute("DELETE FROM runs WHERE id = ?1", [id])? as u32;
        if remove_run_dir(runs_dir, id) {
            report.folders_deleted += 1;
        }
    }
    report.folders_deleted += remove_orphans(conn, runs_dir, orphan_age)?;
    Ok(report)
}

#[derive(Debug, PartialEq, Eq)]
pub enum Deleted {
    Yes,
    NotFound,
    /// The run is still going; stop it first.
    StillRunning,
}

pub fn delete(conn: &Connection, runs_dir: &Path, id: &str) -> rusqlite::Result<Deleted> {
    let status: Option<String> = conn
        .query_row("SELECT status FROM runs WHERE id = ?1", [id], |r| r.get(0))
        .optional()?;
    let Some(status) = status else {
        return Ok(Deleted::NotFound);
    };
    if !RunStatus::parse(&status).is_finished() {
        return Ok(Deleted::StillRunning);
    }
    conn.execute(
        "DELETE FROM runs WHERE id = ?1 AND status NOT IN ('queued', 'running')",
        [id],
    )?;
    remove_run_dir(runs_dir, id);
    Ok(Deleted::Yes)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct HistoryStats {
    pub runs: u32,
    /// Size of every run folder, in bytes. A number in JSON; fine below 2^53.
    #[specta(type = f64)]
    pub log_bytes: u64,
}

pub fn stats(conn: &Connection, runs_dir: &Path) -> rusqlite::Result<HistoryStats> {
    let runs = conn.query_row("SELECT COUNT(*) FROM runs", [], |r| r.get(0))?;
    let log_bytes = run_dirs(runs_dir)
        .flat_map(|(_, dir)| std::fs::read_dir(dir).into_iter().flatten().flatten())
        .filter_map(|entry| entry.metadata().ok())
        .filter(|meta| meta.is_file())
        .map(|meta| meta.len())
        .sum();
    Ok(HistoryStats { runs, log_bytes })
}

/// Run ids are made by `new_id` (hex and a dash). Anything else in the runs
/// folder isn't DevSpace's, so it's never removed.
fn is_run_id(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// The run folders in `runs_dir`, as `(run id, path)`.
fn run_dirs(runs_dir: &Path) -> impl Iterator<Item = (String, PathBuf)> {
    std::fs::read_dir(runs_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            is_run_id(&name).then(|| (name, entry.path()))
        })
}

/// Removes a run's folder. Returns whether there was one to remove; a folder
/// that can't be removed now is picked up by the next cleanup.
fn remove_run_dir(runs_dir: &Path, id: &str) -> bool {
    if !is_run_id(id) {
        return false;
    }
    match std::fs::remove_dir_all(runs_dir.join(id)) {
        Ok(()) => true,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => {
            eprintln!("DevSpace: couldn't remove the log folder of run {id}: {e}");
            false
        }
    }
}

fn remove_orphans(conn: &Connection, runs_dir: &Path, min_age: Duration) -> rusqlite::Result<u32> {
    let mut exists = conn.prepare("SELECT 1 FROM runs WHERE id = ?1")?;
    let mut removed = 0;
    for (id, dir) in run_dirs(runs_dir) {
        let old_enough = std::fs::metadata(&dir)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| SystemTime::now().duration_since(t).ok())
            .is_some_and(|age| age >= min_age);
        if old_enough && !exists.exists([&id])? && remove_run_dir(runs_dir, &id) {
            removed += 1;
        }
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::db;
    use crate::manifest::command::RunInputs;
    use crate::runs::{self, NewRun, Trigger};

    struct Fixture {
        _dir: tempfile::TempDir,
        conn: Connection,
        runs_dir: PathBuf,
    }

    fn setup() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let conn = db::open(&dir.path().join("t.db")).unwrap();
        let runs_dir = dir.path().join("runs");
        std::fs::create_dir(&runs_dir).unwrap();
        Fixture {
            _dir: dir,
            conn,
            runs_dir,
        }
    }

    /// A run of `tool` with a log folder, `days_ago` old, ended unless `status` says otherwise.
    fn add(f: &Fixture, id: &str, tool: &str, days_ago: u32, status: &str) {
        let (inputs, env) = (RunInputs::default(), BTreeMap::new());
        let folder = f.runs_dir.join(id);
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("output.log"), "hello\n").unwrap();
        runs::insert(
            &f.conn,
            id,
            &folder.join("output.log"),
            &NewRun {
                project_id: "p",
                tool_id: tool,
                tool_name: tool,
                trigger: Trigger::Manual,
                inputs: &inputs,
                client: None,
                argv: &[],
                env: &env,
                cwd: &f.runs_dir,
                redact_files: &[],
                interactive: false,
                schedule_id: None,
            },
        )
        .unwrap();
        f.conn
            .execute(
                "UPDATE runs SET status = ?2,
                 created_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', ?3) WHERE id = ?1",
                rusqlite::params![id, status, format!("-{days_ago} days")],
            )
            .unwrap();
    }

    fn ids(f: &Fixture) -> Vec<String> {
        let mut stmt = f.conn.prepare("SELECT id FROM runs ORDER BY id").unwrap();
        stmt.query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    #[test]
    fn deletes_old_finished_runs_and_their_folders() {
        let f = setup();
        add(&f, "old", "a", 100, "failed");
        add(&f, "old-running", "a", 100, "running");
        add(&f, "new", "a", 1, "succeeded");

        let retention = Retention::default();
        let report = cleanup(&f.conn, &f.runs_dir, &retention, ORPHAN_AGE).unwrap();
        assert_eq!(
            report,
            CleanupReport {
                runs_deleted: 1,
                folders_deleted: 1
            }
        );
        assert_eq!(ids(&f), ["new", "old-running"]);
        assert!(!f.runs_dir.join("old").exists());
        assert!(f.runs_dir.join("old-running").exists());
    }

    #[test]
    fn keeps_each_tools_newest_runs() {
        let f = setup();
        for i in 0..12 {
            add(&f, &format!("a{i:02}"), "a", i, "succeeded");
        }
        add(&f, "b-old", "b", 30, "succeeded");

        let retention = Retention {
            keep_days: 90,
            keep_per_tool: 10,
        };
        let report = cleanup(&f.conn, &f.runs_dir, &retention, ORPHAN_AGE).unwrap();
        assert_eq!(report.runs_deleted, 2);
        // The two oldest of tool a go; tool b's only run stays.
        let kept = ids(&f);
        assert!(!kept.contains(&"a10".to_string()) && !kept.contains(&"a11".to_string()));
        assert!(kept.contains(&"a09".to_string()) && kept.contains(&"b-old".to_string()));
    }

    #[test]
    fn removes_folders_without_a_run_but_nothing_else() {
        let f = setup();
        add(&f, "kept", "a", 0, "succeeded");
        std::fs::create_dir(f.runs_dir.join("19a0000000-dead")).unwrap();
        std::fs::create_dir(f.runs_dir.join("not.a.run")).unwrap();
        std::fs::write(f.runs_dir.join("notes"), "x").unwrap();

        // Too new to count as left behind.
        let report = cleanup(&f.conn, &f.runs_dir, &Retention::default(), ORPHAN_AGE).unwrap();
        assert_eq!(report.folders_deleted, 0);

        let report = cleanup(&f.conn, &f.runs_dir, &Retention::default(), Duration::ZERO).unwrap();
        assert_eq!(report.folders_deleted, 1);
        assert!(!f.runs_dir.join("19a0000000-dead").exists());
        assert!(f.runs_dir.join("kept").exists());
        assert!(f.runs_dir.join("not.a.run").exists());
        assert!(f.runs_dir.join("notes").exists());
    }

    #[test]
    fn deletes_one_finished_run() {
        let f = setup();
        add(&f, "done", "a", 0, "failed");
        add(&f, "going", "a", 0, "running");

        assert_eq!(
            delete(&f.conn, &f.runs_dir, "going").unwrap(),
            Deleted::StillRunning
        );
        assert_eq!(
            delete(&f.conn, &f.runs_dir, "nope").unwrap(),
            Deleted::NotFound
        );
        assert_eq!(
            stats(&f.conn, &f.runs_dir).unwrap(),
            HistoryStats {
                runs: 2,
                log_bytes: 12
            }
        );

        assert_eq!(delete(&f.conn, &f.runs_dir, "done").unwrap(), Deleted::Yes);
        assert_eq!(ids(&f), ["going"]);
        assert!(!f.runs_dir.join("done").exists());
    }

    #[test]
    fn retention_defaults_and_validates() {
        let f = setup();
        assert_eq!(retention(&f.conn).unwrap(), Retention::default());
        let custom = Retention {
            keep_days: 30,
            keep_per_tool: 100,
        };
        set_retention(&f.conn, &custom).unwrap();
        assert_eq!(retention(&f.conn).unwrap(), custom);

        assert!(custom.validate().is_ok());
        for bad in [(0, 100), (4000, 100), (30, 5)] {
            let r = Retention {
                keep_days: bad.0,
                keep_per_tool: bad.1,
            };
            assert!(r.validate().is_err(), "{bad:?}");
        }
    }
}
