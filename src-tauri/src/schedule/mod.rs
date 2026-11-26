//! Schedules: a tool run, or a pipeline, with fixed inputs on a timetable.
//! A pipeline's schedule has empty project and tool ids. Each enabled
//! schedule is a LaunchAgent (`launchd.rs`) that starts `DevSpace __schedule
//! <id>` (`fire.rs`), so schedules fire with DevSpace closed and their runs
//! show up in history like any other.
//!
//! Schedules are rows in SQLite (`schedules`), listed by `position`: the
//! order the user dragged them into, new ones last ([`move_to`]). A [`Shape`]
//! is only what launchd can say itself: every N minutes (`StartInterval`), or
//! hourly, daily, weekdays and given weekdays (`StartCalendarInterval`).
//! There is no cron parser, and a new shape must be one launchd can express.
//!
//! An interactive tool can't be scheduled, and a tool with `confirm` needs
//! its warning accepted in the editor (`confirmed`); `fire` checks both again
//! when it fires, as the tool may have changed. With `skip_if_running`, a
//! firing while the schedule's last run (or, for a pipeline, its last
//! pipeline run, still running or waiting for the user) hasn't ended is
//! skipped and `last_skipped_at` is set.
//!
//! A pipeline's schedule keeps its [`PipelineTarget`] in `pipeline_json`:
//! the pipeline's id, its inputs and the lanes input, or a Jira ticket query
//! (`pipelines::query`). Its pipeline runs carry the schedule
//! (`pipeline_runs.schedule_id`), and one that can't start is a failed
//! pipeline run with its `reason`.

pub mod fire;
pub mod launchd;

use std::collections::BTreeMap;

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::manifest::command::RunInputs;
use crate::runs::{self, Run};

/// When a schedule fires. Times are local, as launchd reads them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Shape {
    /// Every N minutes, counted from when the schedule was loaded.
    EveryMinutes {
        minutes: u32,
    },
    /// Every hour at :MM.
    Hourly {
        minute: u8,
    },
    Daily {
        hour: u8,
        minute: u8,
    },
    /// Monday to Friday.
    Weekdays {
        hour: u8,
        minute: u8,
    },
    /// On the given days, 0 for Sunday to 6 for Saturday.
    Days {
        days: Vec<u8>,
        hour: u8,
        minute: u8,
    },
}

impl Shape {
    pub fn validate(&self) -> Result<(), String> {
        let time = |hour: u8, minute: u8| {
            if hour > 23 || minute > 59 {
                Err("Pick a time between 00:00 and 23:59.".to_string())
            } else {
                Ok(())
            }
        };
        match self {
            Shape::EveryMinutes { minutes } if !(1..=1440).contains(minutes) => {
                Err("Run it every 1 to 1440 minutes.".into())
            }
            Shape::EveryMinutes { .. } => Ok(()),
            Shape::Hourly { minute } => time(0, *minute),
            Shape::Daily { hour, minute } | Shape::Weekdays { hour, minute } => {
                time(*hour, *minute)
            }
            Shape::Days { days, hour, minute } => {
                if days.is_empty() {
                    return Err("Pick at least one day.".into());
                }
                if days.iter().any(|d| *d > 6) {
                    return Err("Days go from 0 (Sunday) to 6 (Saturday).".into());
                }
                time(*hour, *minute)
            }
        }
    }
}

/// What a pipeline's schedule starts: the pipeline, its inputs, and the
/// input whose values each get a lane, if any.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PipelineTarget {
    pub id: String,
    #[serde(default)]
    pub inputs: BTreeMap<String, String>,
    #[serde(default)]
    pub lanes: Option<String>,
    /// Tickets from a Jira query, each in a lane of its own, in place of the
    /// lanes input's value.
    #[serde(default)]
    pub query: Option<crate::pipelines::query::TicketQuery>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Schedule {
    pub id: String,
    pub project_id: String,
    pub tool_id: String,
    pub name: Option<String>,
    pub shape: Shape,
    pub inputs: RunInputs,
    pub enabled: bool,
    /// Don't start a run while the last one from this schedule is still going.
    pub skip_if_running: bool,
    /// The tool's `confirm` warning was accepted for every run.
    pub confirmed: bool,
    pub created_at: String,
    pub updated_at: String,
    /// When it last didn't run because the previous run was still going.
    pub last_skipped_at: Option<String>,
    /// Set when it starts a pipeline rather than a tool.
    pub pipeline: Option<PipelineTarget>,
}

/// A new schedule (no `id`) or changes to one.
#[derive(Debug, Clone, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleInput {
    pub id: Option<String>,
    pub project_id: String,
    pub tool_id: String,
    pub name: Option<String>,
    pub shape: Shape,
    pub inputs: RunInputs,
    pub enabled: bool,
    pub skip_if_running: bool,
    pub confirmed: bool,
    /// Starts this pipeline instead of a tool; `project_id` and `tool_id`
    /// are then empty.
    #[serde(default)]
    pub pipeline: Option<PipelineTarget>,
}

const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%fZ', 'now')";
const COLUMNS: &str = "id, project_id, tool_id, name, shape_json, inputs_json, enabled, \
    skip_if_running, confirmed, created_at, updated_at, last_skipped_at, pipeline_json";
/// The order schedules are listed in.
const ORDER: &str = "ORDER BY position, created_at, id";

fn row_to_schedule(row: &Row) -> rusqlite::Result<Schedule> {
    let shape: String = row.get(4)?;
    let inputs: String = row.get(5)?;
    Ok(Schedule {
        id: row.get(0)?,
        project_id: row.get(1)?,
        tool_id: row.get(2)?,
        name: row.get(3)?,
        // A shape that no longer parses can't fire; daily at midnight is shown
        // so the schedule can still be opened and fixed.
        shape: serde_json::from_str(&shape).unwrap_or(Shape::Daily { hour: 0, minute: 0 }),
        inputs: serde_json::from_str(&inputs).unwrap_or_default(),
        enabled: row.get(6)?,
        skip_if_running: row.get(7)?,
        confirmed: row.get(8)?,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
        last_skipped_at: row.get(11)?,
        pipeline: row
            .get::<_, Option<String>>(12)?
            .and_then(|j| serde_json::from_str(&j).ok()),
    })
}

fn json<T: Serialize>(value: &T) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "null".into())
}

pub fn get(conn: &Connection, id: &str) -> rusqlite::Result<Option<Schedule>> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM schedules WHERE id = ?1"),
        [id],
        row_to_schedule,
    )
    .optional()
}

/// A pipeline's schedules, in order.
pub fn list_for_pipeline(conn: &Connection, pipeline_id: &str) -> rusqlite::Result<Vec<Schedule>> {
    Ok(list(conn, None)?
        .into_iter()
        .filter(|s| s.pipeline.as_ref().is_some_and(|p| p.id == pipeline_id))
        .collect())
}

/// In order. `tool` narrows to one tool as `(project_id, tool_id)`.
pub fn list(conn: &Connection, tool: Option<(&str, &str)>) -> rusqlite::Result<Vec<Schedule>> {
    let (filter, args): (&str, Vec<&str>) = match tool {
        Some((p, t)) => ("WHERE project_id = ?1 AND tool_id = ?2", vec![p, t]),
        None => ("", vec![]),
    };
    let mut stmt = conn.prepare(&format!("SELECT {COLUMNS} FROM schedules {filter} {ORDER}"))?;
    stmt.query_map(rusqlite::params_from_iter(args), row_to_schedule)?
        .collect()
}

/// Moves a schedule to just before or after `target` in the order every
/// schedule is listed in. False when either is gone.
pub fn move_to(conn: &Connection, id: &str, target: &str, after: bool) -> rusqlite::Result<bool> {
    let mut ids: Vec<String> = conn
        .prepare(&format!("SELECT id FROM schedules {ORDER}"))?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let Some(from) = ids.iter().position(|x| x == id) else {
        return Ok(false);
    };
    if id == target {
        return Ok(true);
    }
    let moved = ids.remove(from);
    let Some(to) = ids.iter().position(|x| x == target) else {
        return Ok(false);
    };
    ids.insert(to + usize::from(after), moved);
    let tx = conn.unchecked_transaction()?;
    {
        let mut stmt = tx.prepare("UPDATE schedules SET position = ?2 WHERE id = ?1")?;
        for (position, id) in ids.iter().enumerate() {
            stmt.execute(params![id, position as i64])?;
        }
    }
    tx.commit()?;
    Ok(true)
}

/// Inserts or updates; returns the schedule's id.
pub fn save(conn: &Connection, input: &ScheduleInput) -> rusqlite::Result<String> {
    let name = input
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty());
    let pipeline_json = input.pipeline.as_ref().map(json);
    let (project_id, tool_id) = match &input.pipeline {
        Some(_) => ("", ""),
        None => (input.project_id.as_str(), input.tool_id.as_str()),
    };
    match &input.id {
        Some(id) => {
            conn.execute(
                &format!(
                    "UPDATE schedules SET name = ?2, shape_json = ?3, inputs_json = ?4, enabled = ?5,
                     skip_if_running = ?6, confirmed = ?7, pipeline_json = ?8, updated_at = {NOW}
                     WHERE id = ?1"
                ),
                params![
                    id,
                    name,
                    json(&input.shape),
                    json(&input.inputs),
                    input.enabled,
                    input.skip_if_running,
                    input.confirmed,
                    pipeline_json
                ],
            )?;
            Ok(id.clone())
        }
        None => {
            let id = runs::new_id();
            conn.execute(
                "INSERT INTO schedules (id, project_id, tool_id, name, shape_json, inputs_json,
                                        enabled, skip_if_running, confirmed, pipeline_json,
                                        position)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10,
                         (SELECT COALESCE(MAX(position) + 1, 0) FROM schedules))",
                params![
                    id,
                    project_id,
                    tool_id,
                    name,
                    json(&input.shape),
                    json(&input.inputs),
                    input.enabled,
                    input.skip_if_running,
                    input.confirmed,
                    pipeline_json
                ],
            )?;
            Ok(id)
        }
    }
}

pub fn set_enabled(conn: &Connection, id: &str, enabled: bool) -> rusqlite::Result<bool> {
    Ok(conn.execute(
        &format!("UPDATE schedules SET enabled = ?2, updated_at = {NOW} WHERE id = ?1"),
        params![id, enabled],
    )? > 0)
}

/// Deletes the schedule. Its runs stay in history.
pub fn delete(conn: &Connection, id: &str) -> rusqlite::Result<bool> {
    Ok(conn.execute("DELETE FROM schedules WHERE id = ?1", [id])? > 0)
}

pub fn mark_skipped(conn: &Connection, id: &str) -> rusqlite::Result<()> {
    conn.execute(
        &format!("UPDATE schedules SET last_skipped_at = {NOW} WHERE id = ?1"),
        [id],
    )?;
    Ok(())
}

/// The newest run this schedule started.
pub fn last_run(conn: &Connection, id: &str) -> rusqlite::Result<Option<Run>> {
    let run_id: Option<String> = conn
        .query_row(
            "SELECT id FROM runs WHERE schedule_id = ?1 ORDER BY created_at DESC, id DESC LIMIT 1",
            [id],
            |r| r.get(0),
        )
        .optional()?;
    match run_id {
        Some(run_id) => runs::get(conn, &run_id),
        None => Ok(None),
    }
}

/// Whether a run from this schedule hasn't finished. Call `runs::reconcile` first.
pub fn has_unfinished_run(conn: &Connection, id: &str) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM runs WHERE schedule_id = ?1 AND status IN ('queued', 'running'))",
        [id],
        |r| r.get(0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    pub(crate) fn input(shape: Shape) -> ScheduleInput {
        ScheduleInput {
            id: None,
            project_id: "jira-pickup".into(),
            tool_id: "pickup".into(),
            name: Some("  Morning pickup ".into()),
            shape,
            inputs: serde_json::from_value(serde_json::json!({
                "params": { "client": "FP_BAU" }, "env": { "DRY_RUN": true }
            }))
            .unwrap(),
            enabled: true,
            skip_if_running: true,
            confirmed: false,
            pipeline: None,
        }
    }

    #[test]
    fn validates_shapes() {
        assert!(
            Shape::Weekdays {
                hour: 8,
                minute: 30
            }
            .validate()
            .is_ok()
        );
        assert!(Shape::EveryMinutes { minutes: 15 }.validate().is_ok());
        assert!(Shape::EveryMinutes { minutes: 0 }.validate().is_err());
        assert!(Shape::Hourly { minute: 60 }.validate().is_err());
        assert!(
            Shape::Daily {
                hour: 24,
                minute: 0
            }
            .validate()
            .is_err()
        );
        assert!(
            Shape::Days {
                days: vec![],
                hour: 9,
                minute: 0
            }
            .validate()
            .is_err()
        );
        assert!(
            Shape::Days {
                days: vec![7],
                hour: 9,
                minute: 0
            }
            .validate()
            .is_err()
        );
        assert!(
            Shape::Days {
                days: vec![1, 3, 5],
                hour: 9,
                minute: 0
            }
            .validate()
            .is_ok()
        );
    }

    #[test]
    fn saves_updates_and_deletes() {
        let dir = tempfile::tempdir().unwrap();
        let conn = db::open(&dir.path().join("t.db")).unwrap();
        let id = save(
            &conn,
            &input(Shape::Weekdays {
                hour: 8,
                minute: 30,
            }),
        )
        .unwrap();
        let s = get(&conn, &id).unwrap().unwrap();
        assert_eq!(s.name.as_deref(), Some("Morning pickup"));
        assert_eq!(
            s.shape,
            Shape::Weekdays {
                hour: 8,
                minute: 30
            }
        );
        assert!(s.enabled && s.skip_if_running);

        let mut changed = input(Shape::Daily { hour: 9, minute: 5 });
        changed.id = Some(id.clone());
        changed.name = Some(" ".into());
        save(&conn, &changed).unwrap();
        let s = get(&conn, &id).unwrap().unwrap();
        assert_eq!(
            (s.name, s.shape),
            (None, Shape::Daily { hour: 9, minute: 5 })
        );

        assert!(set_enabled(&conn, &id, false).unwrap());
        assert!(!get(&conn, &id).unwrap().unwrap().enabled);
        assert_eq!(
            list(&conn, Some(("jira-pickup", "pickup"))).unwrap().len(),
            1
        );
        assert!(list(&conn, Some(("x", "pickup"))).unwrap().is_empty());
        assert!(delete(&conn, &id).unwrap());
        assert!(get(&conn, &id).unwrap().is_none());
    }

    #[test]
    fn lists_in_the_order_schedules_were_moved_into() {
        let dir = tempfile::tempdir().unwrap();
        let conn = db::open(&dir.path().join("t.db")).unwrap();
        let [a, b, c] = ["a", "b", "c"].map(|name| {
            let mut i = input(Shape::Daily { hour: 7, minute: 0 });
            i.name = Some(name.into());
            save(&conn, &i).unwrap()
        });
        let names = |conn: &Connection| -> Vec<String> {
            list(conn, None)
                .unwrap()
                .into_iter()
                .filter_map(|s| s.name)
                .collect()
        };
        assert_eq!(names(&conn), ["a", "b", "c"]);
        assert!(move_to(&conn, &c, &a, false).unwrap());
        assert_eq!(names(&conn), ["c", "a", "b"]);
        assert!(move_to(&conn, &c, &b, true).unwrap());
        assert_eq!(names(&conn), ["a", "b", "c"]);
        assert!(move_to(&conn, &a, &b, true).unwrap());
        assert_eq!(names(&conn), ["b", "a", "c"]);
        // A new one goes last; a gone one can't move or be moved next to.
        let mut d = input(Shape::Daily { hour: 7, minute: 0 });
        d.name = Some("d".into());
        save(&conn, &d).unwrap();
        assert_eq!(names(&conn), ["b", "a", "c", "d"]);
        assert!(!move_to(&conn, "gone", &a, false).unwrap());
        assert!(!move_to(&conn, &a, "gone", false).unwrap());
        assert_eq!(names(&conn), ["b", "a", "c", "d"]);
    }

    #[test]
    fn a_pipeline_schedule_keeps_its_target_and_no_tool() {
        let dir = tempfile::tempdir().unwrap();
        let conn = db::open(&dir.path().join("t.db")).unwrap();
        let mut i = input(Shape::Daily { hour: 7, minute: 0 });
        i.pipeline = Some(PipelineTarget {
            id: "bug-to-draft-pr".into(),
            inputs: BTreeMap::from([("ticket".into(), "CDC-1, CDC-2".into())]),
            lanes: Some("ticket".into()),
            query: None,
        });
        let id = save(&conn, &i).unwrap();
        let s = get(&conn, &id).unwrap().unwrap();
        assert_eq!((s.project_id.as_str(), s.tool_id.as_str()), ("", ""));
        assert_eq!(s.pipeline, i.pipeline);
        assert_eq!(
            list_for_pipeline(&conn, "bug-to-draft-pr").unwrap().len(),
            1
        );
        assert!(list_for_pipeline(&conn, "other").unwrap().is_empty());
        assert!(
            list(&conn, Some(("jira-pickup", "pickup")))
                .unwrap()
                .is_empty()
        );
    }
}
