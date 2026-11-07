//! What a runner agent's connectors did in one run, kept in its run folder
//! as `reads.json` for the run page's Reads section: each read fetched
//! before the run (read, or failed and why), each service skipped because
//! the repo isn't set up for it, and how many calls the agent made to each
//! read during the run (counted from its session log). Names and counts only:
//! never what a read returned.

use std::path::Path;

use regex::Regex;
use serde::{Deserialize, Serialize};
use specta::Type;

use super::{Connector, Service};

/// The file in a run's folder.
pub const RUN_READS: &str = "reads.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum BeforeStatus {
    Read,
    Failed,
}

/// One read fetched before the run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BeforeRead {
    pub status: BeforeStatus,
    /// What it fetched, e.g. "Linked issue DE-2".
    pub what: String,
    /// The read, when known.
    pub read: Option<Connector>,
    /// Why it failed, masked.
    pub reason: Option<String>,
}

/// A service the agent uses that this repo isn't set up for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SkippedService {
    pub service: Service,
    pub reason: String,
}

/// Calls the agent made to one read during the run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DuringCalls {
    pub read: Connector,
    pub calls: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RunReads {
    #[serde(default)]
    pub before: Vec<BeforeRead>,
    #[serde(default)]
    pub skipped: Vec<SkippedService>,
    /// Every read offered during the run, with its calls (0 for one not used).
    #[serde(default)]
    pub during: Vec<DuringCalls>,
}

impl RunReads {
    pub fn is_empty(&self) -> bool {
        self.before.is_empty() && self.skipped.is_empty() && self.during.is_empty()
    }
}

/// The calls to each of `reads` in a session log (`stream-json`): every
/// tool use named `mcp__devspace__<tool>`, the sub-agents' too.
pub fn count_during(log: &str, reads: &[Connector]) -> Vec<DuringCalls> {
    static NAME: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let re = NAME.get_or_init(|| {
        Regex::new(r#""type"\s*:\s*"tool_use"[^{}]*?"name"\s*:\s*"mcp__devspace__([a-z_]+)""#)
            .expect("valid regex")
    });
    reads
        .iter()
        .map(|r| DuringCalls {
            read: *r,
            calls: re.captures_iter(log).filter(|c| &c[1] == r.tool()).count() as u32,
        })
        .collect()
}

/// Keeps the record in a run folder the runner made (it holds `output.log`).
pub fn keep(reads: &RunReads, run_dir: &Path) -> Result<(), String> {
    if !run_dir.join("output.log").is_file() {
        return Err("the run's folder wasn't found".into());
    }
    let text = serde_json::to_string(reads).map_err(|e| e.to_string())?;
    crate::envfile::write_atomic(&run_dir.join(RUN_READS), &text, 0o600).map_err(|e| e.to_string())
}

/// A run's record, if it kept one.
pub fn read(run_dir: &Path) -> Option<RunReads> {
    let text = std::fs::read_to_string(run_dir.join(RUN_READS)).ok()?;
    serde_json::from_str(&text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_each_reads_calls_in_the_log() {
        let log = [
            r#"{"type":"system","subtype":"init","tools":["mcp__devspace__jira_issue","Read"]}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t1","name":"mcp__devspace__jira_issue","input":{"key":"DE-1"}}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t2","name":"mcp__devspace__jira_issue","input":{"key":"DE-2"}},{"type":"tool_use","id":"t3","name":"mcp__devspace__sigrid_security","input":{}}]}}"#,
        ]
        .join("\n");
        let counts = count_during(
            &log,
            &[
                Connector::JiraIssue,
                Connector::SigridSecurity,
                Connector::FigmaFile,
            ],
        );
        let got: Vec<(Connector, u32)> = counts.iter().map(|c| (c.read, c.calls)).collect();
        assert_eq!(
            got,
            [
                (Connector::JiraIssue, 2),
                (Connector::SigridSecurity, 1),
                (Connector::FigmaFile, 0)
            ]
        );
    }

    #[test]
    fn keeps_and_reads_the_record_only_in_a_run_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let reads = RunReads {
            skipped: vec![SkippedService {
                service: Service::Sigrid,
                reason: "not set up".into(),
            }],
            ..Default::default()
        };
        assert!(keep(&reads, tmp.path()).is_err());
        std::fs::write(tmp.path().join("output.log"), "").unwrap();
        keep(&reads, tmp.path()).unwrap();
        assert_eq!(read(tmp.path()), Some(reads));
    }
}
