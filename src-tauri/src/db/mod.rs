//! SQLite storage. The schema lives in `migrations.rs`; `PRAGMA user_version`
//! records how many migrations have been applied. The database is
//! `devspace.db` in the data folder (`~/Library/Application Support/DevSpace`),
//! in WAL mode; run logs are files beside it, under `runs/<run-id>/`.

mod migrations;

use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use rusqlite::Connection;

use crate::error::AppError;

pub use migrations::MIGRATIONS;

pub struct Db(Mutex<Connection>);

impl Db {
    pub fn new(conn: Connection) -> Self {
        Self(Mutex::new(conn))
    }

    pub fn lock(&self) -> Result<MutexGuard<'_, Connection>, AppError> {
        self.0
            .lock()
            .map_err(|_| AppError::Database("database lock poisoned".into()))
    }
}

/// Opens (or creates) the database at `path`, switches it to WAL mode and
/// applies any pending migrations.
pub fn open(path: &Path) -> rusqlite::Result<Connection> {
    let mut conn = Connection::open(path)?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    migrate(&mut conn)?;
    Ok(conn)
}

pub fn schema_version(conn: &Connection) -> rusqlite::Result<u32> {
    conn.pragma_query_value(None, "user_version", |row| row.get(0))
}

fn migrate(conn: &mut Connection) -> rusqlite::Result<()> {
    let current = schema_version(conn)? as usize;
    if current >= MIGRATIONS.len() {
        return Ok(());
    }
    let tx = conn.transaction()?;
    for sql in &MIGRATIONS[current..] {
        tx.execute_batch(sql)?;
    }
    tx.pragma_update(None, "user_version", MIGRATIONS.len() as u32)?;
    tx.commit()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tables(conn: &Connection) -> Vec<String> {
        let mut stmt = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
            .unwrap();
        stmt.query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    #[test]
    fn creates_schema_on_a_new_database() {
        let dir = tempfile::tempdir().unwrap();
        let conn = open(&dir.path().join("devspace.db")).unwrap();

        assert_eq!(schema_version(&conn).unwrap() as usize, MIGRATIONS.len());
        assert_eq!(
            tables(&conn),
            [
                "evaluation_runs",
                "evaluations",
                "pipeline_decisions",
                "pipeline_runs",
                "pipeline_steps",
                "pipelines",
                "ratings",
                "runs",
                "schedules",
                "settings",
                "workspaces"
            ]
        );
    }

    #[test]
    fn uses_wal_mode() {
        let dir = tempfile::tempdir().unwrap();
        let conn = open(&dir.path().join("devspace.db")).unwrap();

        let mode: String = conn
            .pragma_query_value(None, "journal_mode", |row| row.get(0))
            .unwrap();
        assert_eq!(mode, "wal");
    }

    #[test]
    fn reopening_keeps_data_and_does_not_rerun_migrations() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("devspace.db");
        {
            let conn = open(&path).unwrap();
            conn.execute(
                "INSERT INTO settings (key, value_json) VALUES ('retention_days', '90')",
                [],
            )
            .unwrap();
        }

        let conn = open(&path).unwrap();
        let value: String = conn
            .query_row(
                "SELECT value_json FROM settings WHERE key = 'retention_days'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(value, "90");
    }

    #[test]
    fn rejects_unknown_run_status() {
        let dir = tempfile::tempdir().unwrap();
        let conn = open(&dir.path().join("devspace.db")).unwrap();

        let result = conn.execute(
            "INSERT INTO runs (id, tool_id, trigger, status, inputs_json, log_path)
             VALUES ('r1', 'fp-bau', 'manual', 'exploded', '{}', '/tmp/r1.log')",
            [],
        );
        assert!(result.is_err());
    }
}
