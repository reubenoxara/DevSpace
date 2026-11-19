//! Workspace folders: the folders the user added for DevSpace to scan, kept in
//! SQLite's `workspaces` table. Adding or removing one rescans and restarts the
//! file watcher (`commands::watch_workspaces`).

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use specta::Type;

use crate::error::{AppError, AppResult};
use crate::paths::tilde;

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    pub id: u32,
    pub path: String,
    /// `path` with the home folder shown as `~`.
    pub display_path: String,
    pub added_at: String,
}

pub fn list(conn: &Connection) -> rusqlite::Result<Vec<Workspace>> {
    let mut stmt = conn.prepare("SELECT id, path, added_at FROM workspaces ORDER BY path")?;
    stmt.query_map([], row_to_workspace)?.collect()
}

fn row_to_workspace(row: &rusqlite::Row) -> rusqlite::Result<Workspace> {
    let path: String = row.get(1)?;
    Ok(Workspace {
        id: row.get(0)?,
        display_path: tilde(Path::new(&path)),
        path,
        added_at: row.get(2)?,
    })
}

/// Adds a folder. It must exist, and be narrower than the whole disk or the
/// whole home folder, which would take too long to scan and watch.
pub fn add(conn: &Connection, path: &Path, home: &Path) -> AppResult<Workspace> {
    let canonical = path
        .canonicalize()
        .map_err(|_| AppError::Invalid(format!("Folder not found: {}", path.display())))?;
    if !canonical.is_dir() {
        return Err(AppError::Invalid(format!(
            "Not a folder: {}",
            tilde(&canonical)
        )));
    }
    if canonical == Path::new("/") || home.canonicalize().is_ok_and(|h| h == canonical) {
        return Err(AppError::Invalid(
            "Pick a narrower folder, such as ~/Workspace. Scanning the whole disk or home folder is too slow.".into(),
        ));
    }

    let path_str = canonical.display().to_string();
    let exists: Option<u32> = conn
        .query_row(
            "SELECT id FROM workspaces WHERE path = ?1",
            [&path_str],
            |r| r.get(0),
        )
        .optional()?;
    if exists.is_some() {
        return Err(AppError::Invalid(format!(
            "{} is already added",
            tilde(&canonical)
        )));
    }

    conn.execute("INSERT INTO workspaces (path) VALUES (?1)", [&path_str])?;
    let id = conn.last_insert_rowid();
    Ok(conn.query_row(
        "SELECT id, path, added_at FROM workspaces WHERE id = ?1",
        params![id],
        row_to_workspace,
    )?)
}

pub fn remove(conn: &Connection, id: u32) -> AppResult<()> {
    match conn.execute("DELETE FROM workspaces WHERE id = ?1", [id])? {
        0 => Err(AppError::NotFound(format!("workspace {id}"))),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    fn setup() -> (tempfile::TempDir, Connection) {
        let dir = tempfile::tempdir().unwrap();
        let conn = db::open(&dir.path().join("test.db")).unwrap();
        (dir, conn)
    }

    #[test]
    fn adds_lists_and_removes() {
        let (dir, conn) = setup();
        let folder = dir.path().join("Workspace");
        std::fs::create_dir(&folder).unwrap();

        let ws = add(&conn, &folder, Path::new("/nonexistent-home")).unwrap();
        assert_eq!(
            ws.path,
            folder.canonicalize().unwrap().display().to_string()
        );

        let all = list(&conn).unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].id, ws.id);

        remove(&conn, ws.id).unwrap();
        assert!(list(&conn).unwrap().is_empty());
        assert!(matches!(remove(&conn, ws.id), Err(AppError::NotFound(_))));
    }

    #[test]
    fn rejects_missing_files_root_home_and_duplicates() {
        let (dir, conn) = setup();
        let home = Path::new("/nonexistent-home");
        let file = dir.path().join("file.txt");
        std::fs::write(&file, "").unwrap();

        let message = |r: AppResult<Workspace>| match r {
            Err(AppError::Invalid(m)) => m,
            other => panic!("expected Invalid, got {other:?}"),
        };

        assert!(
            message(add(&conn, &dir.path().join("nope"), home)).starts_with("Folder not found")
        );
        assert!(message(add(&conn, &file, home)).starts_with("Not a folder"));
        assert!(message(add(&conn, Path::new("/"), home)).starts_with("Pick a narrower folder"));
        assert!(message(add(&conn, dir.path(), dir.path())).starts_with("Pick a narrower folder"));

        add(&conn, dir.path(), home).unwrap();
        assert!(message(add(&conn, dir.path(), home)).ends_with("is already added"));
    }
}
