//! Notifications when a run ends. The runner sends them, so they arrive with
//! DevSpace closed (schedules overnight). Failed and lost runs notify unless
//! turned off; successful ones only for tools the user picked (the
//! `notifications` setting, tools as `project/tool`). Cancelled runs never do.
//!
//! From a bundled DevSpace.app they go through macOS's UserNotifications as
//! DevSpace, named by the run's id, so clicking one opens that run (`un.rs`).
//! The dev build isn't a bundle, which UserNotifications needs, so it falls
//! back to `osascript` (shown as Script Editor; clicking doesn't open the run).

pub mod un;

use std::path::Path;
use std::process::Command;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::runs::{self, Run, RunStatus, Trigger};
use crate::settings;

const SETTINGS_KEY: &str = "notifications";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct NotificationSettings {
    /// Notify when a run fails or is lost.
    pub failures: bool,
    /// Tools, as `project/tool`, that also notify when a run succeeds.
    pub success_tools: Vec<String>,
}

impl Default for NotificationSettings {
    fn default() -> Self {
        Self {
            failures: true,
            success_tools: Vec::new(),
        }
    }
}

pub fn load(conn: &Connection) -> rusqlite::Result<NotificationSettings> {
    Ok(settings::get(conn, SETTINGS_KEY)?.unwrap_or_default())
}

pub fn save(conn: &Connection, value: &NotificationSettings) -> rusqlite::Result<()> {
    settings::set(conn, SETTINGS_KEY, value)
}

pub fn tool_key(project_id: &str, tool_id: &str) -> String {
    format!("{project_id}/{tool_id}")
}

/// Whether a finished run should notify. Runs the user stopped never do.
pub fn should_notify(settings: &NotificationSettings, run: &Run) -> bool {
    match run.status {
        RunStatus::Failed | RunStatus::Lost => settings.failures,
        RunStatus::Succeeded => settings
            .success_tools
            .contains(&tool_key(&run.project_id, &run.tool_id)),
        _ => false,
    }
}

/// A notification about a pipeline run has this before its id, so a click
/// opens the pipeline run rather than a run.
pub const PIPELINE_PREFIX: &str = "pipeline:";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    /// The run's id, so a click can open it.
    pub run_id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub body: String,
    /// Groups a tool's notifications together.
    pub thread: String,
}

/// What a run's notification says. `schedule_name` is the schedule's name, if
/// a named schedule started it.
pub fn message(run: &Run, schedule_name: Option<&str>) -> Message {
    let failed = run.status != RunStatus::Succeeded;
    let title = format!(
        "{} {}",
        run.tool_name,
        if failed { "failed" } else { "succeeded" }
    );
    let how = match (run.trigger, schedule_name) {
        (Trigger::Schedule, Some(name)) => Some(format!("Schedule: {name}")),
        (Trigger::Schedule, None) => Some("On a schedule".to_string()),
        (Trigger::Tray, _) => Some("From the menu bar".to_string()),
        (Trigger::Manual, _) => None,
    };
    let subtitle = match (&run.client, how) {
        (Some(c), Some(h)) => Some(format!("{c} · {h}")),
        (Some(c), None) => Some(c.clone()),
        (None, h) => h,
    };
    let body = if failed {
        run.error.clone().unwrap_or_else(|| match run.exit_code {
            Some(code) => format!("It exited with code {code}. Click to see its log."),
            None => "Click to see its log.".to_string(),
        })
    } else if let Some(status) = run
        .report_status
        .as_deref()
        .filter(|s| crate::runs::is_incomplete(s))
    {
        format!("Its report says {status}. Click to see what it couldn't do.")
    } else {
        "Click to see its output.".to_string()
    };
    Message {
        run_id: run.id.clone(),
        title,
        subtitle,
        body,
        thread: tool_key(&run.project_id, &run.tool_id),
    }
}

/// Sends the run's notification if the settings ask for one. Called by the
/// runner once it has recorded how the run ended. Returns whether it sent one.
pub fn after_run(conn: &Connection, run_id: &str) -> Result<bool, String> {
    let Some(run) = runs::get(conn, run_id).map_err(|e| e.to_string())? else {
        return Ok(false);
    };
    let settings = load(conn).map_err(|e| e.to_string())?;
    if !should_notify(&settings, &run) {
        return Ok(false);
    }
    let schedule_name = run
        .schedule_id
        .as_deref()
        .and_then(|id| crate::schedule::get(conn, id).ok().flatten())
        .and_then(|s| s.name);
    send(&message(&run, schedule_name.as_deref()))?;
    Ok(true)
}

/// Shows a notification, as DevSpace from a bundle, else through `osascript`.
pub fn send(message: &Message) -> Result<(), String> {
    if un::is_bundled() {
        un::send(message)
    } else {
        send_with_osascript(message)
    }
}

/// The dev build's fallback. The text goes in as arguments, never as script.
fn send_with_osascript(message: &Message) -> Result<(), String> {
    let out = Command::new("/usr/bin/osascript")
        .args([
            "-e",
            "on run argv",
            "-e",
            "display notification (item 3 of argv) with title (item 1 of argv) subtitle (item 2 of argv)",
            "-e",
            "end run",
            &message.title,
            message.subtitle.as_deref().unwrap_or(""),
            &message.body,
        ])
        .output()
        .map_err(|e| format!("couldn't run osascript: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// `DevSpace __notify <run id> --db <path>`: sends a run's notification
/// whatever the settings, to try notifications out.
pub fn main(args: &[String]) -> i32 {
    let (id, db_path) = match args {
        [id, flag, db] if flag == "--db" => (id, db),
        _ => {
            eprintln!("usage: DevSpace {NOTIFY_ARG} <run id> --db <path>");
            return 2;
        }
    };
    let result = crate::db::open(Path::new(db_path))
        .map_err(|e| e.to_string())
        .and_then(|conn| {
            runs::get(&conn, id)
                .map_err(|e| e.to_string())
                .map(|r| (conn, r))
        })
        .and_then(|(conn, run)| {
            let run = run.ok_or_else(|| format!("no run {id}"))?;
            let name = run
                .schedule_id
                .as_deref()
                .and_then(|s| crate::schedule::get(&conn, s).ok().flatten())
                .and_then(|s| s.name);
            send(&message(&run, name.as_deref()))
        });
    match result {
        Ok(()) => {
            println!(
                "sent ({})",
                if un::is_bundled() {
                    "as DevSpace"
                } else {
                    "through osascript"
                }
            );
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

pub const NOTIFY_ARG: &str = "__notify";

#[cfg(test)]
mod tests {
    use super::*;

    fn run(status: RunStatus, trigger: Trigger) -> Run {
        Run {
            id: "r1".into(),
            project_id: "jira-pickup".into(),
            tool_id: "pickup".into(),
            tool_name: "Pick up tickets".into(),
            trigger,
            status,
            inputs: Default::default(),
            client: Some("FP_BAU".into()),
            argv: vec![],
            cwd: String::new(),
            exit_code: Some(1),
            error: None,
            interactive: false,
            log_path: String::new(),
            created_at: String::new(),
            started_at: None,
            ended_at: None,
            schedule_id: Some("s1".into()),
            report_status: None,
            account: None,
        }
    }

    #[test]
    fn notifies_failures_and_chosen_successes_only() {
        let mut s = NotificationSettings::default();
        assert!(should_notify(&s, &run(RunStatus::Failed, Trigger::Manual)));
        assert!(should_notify(&s, &run(RunStatus::Lost, Trigger::Schedule)));
        assert!(!should_notify(
            &s,
            &run(RunStatus::Cancelled, Trigger::Schedule)
        ));
        assert!(!should_notify(
            &s,
            &run(RunStatus::Succeeded, Trigger::Schedule)
        ));

        s.success_tools.push("jira-pickup/pickup".into());
        assert!(should_notify(
            &s,
            &run(RunStatus::Succeeded, Trigger::Schedule)
        ));
        s.failures = false;
        assert!(!should_notify(
            &s,
            &run(RunStatus::Failed, Trigger::Schedule)
        ));
    }

    #[test]
    fn says_what_ran_and_why_it_failed() {
        let m = message(
            &run(RunStatus::Failed, Trigger::Schedule),
            Some("Morning pickup"),
        );
        assert_eq!(m.title, "Pick up tickets failed");
        assert_eq!(
            m.subtitle.as_deref(),
            Some("FP_BAU · Schedule: Morning pickup")
        );
        assert_eq!(m.body, "It exited with code 1. Click to see its log.");
        assert_eq!(m.run_id, "r1");

        let mut r = run(RunStatus::Failed, Trigger::Manual);
        r.error = Some("DevSpace couldn't start `./agent-pickup.sh`".into());
        r.client = None;
        let m = message(&r, None);
        assert_eq!(
            (m.subtitle, m.body.as_str()),
            (None, "DevSpace couldn't start `./agent-pickup.sh`")
        );

        let m = message(&run(RunStatus::Succeeded, Trigger::Tray), None);
        assert_eq!(m.title, "Pick up tickets succeeded");
        assert_eq!(m.subtitle.as_deref(), Some("FP_BAU · From the menu bar"));
        assert_eq!(m.body, "Click to see its output.");

        let mut r = run(RunStatus::Succeeded, Trigger::Manual);
        r.report_status = Some("incomplete: validators_refused".into());
        let m = message(&r, None);
        assert_eq!(
            m.body,
            "Its report says incomplete: validators_refused. Click to see what it couldn't do."
        );
    }

    #[test]
    fn settings_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let conn = crate::db::open(&dir.path().join("t.db")).unwrap();
        assert_eq!(load(&conn).unwrap(), NotificationSettings::default());
        let s = NotificationSettings {
            failures: false,
            success_tools: vec!["a/b".into()],
        };
        save(&conn, &s).unwrap();
        assert_eq!(load(&conn).unwrap(), s);
    }
}
