//! Tickets from a Jira query, for a pipeline's schedule: the replacement for
//! jira-pickup's weekday cron. When the schedule fires, the query is run with
//! the repo's Jira login (read only, like the connectors), and each ticket
//! that this pipeline hasn't been run on before (its earlier pipeline runs are
//! the record, replacing the script's `state/`) and that has no open pull
//! request gets a lane of its own, up to `max`.

use rusqlite::Connection;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;

/// Where a schedule's tickets come from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TicketQuery {
    /// The pipeline input the tickets go in, one lane each, e.g. `ticket`.
    pub input: String,
    /// JQL; empty for the repo's To Do tickets assigned to you in its Jira
    /// project, highest priority first.
    #[serde(default)]
    pub jql: Option<String>,
    /// The most tickets one firing starts.
    #[serde(default = "default_max")]
    pub max: u32,
}

fn default_max() -> u32 {
    2
}

/// The most a query may ask for at once.
pub const MAX_TICKETS: u32 = 10;

/// What a query reads; tests swap in a fake.
pub trait TicketSource {
    /// Keys matching the JQL, in its order.
    fn search(&self, jql: &str, limit: u32) -> Result<Vec<String>, String>;
    /// The open pull requests' titles and branches, to spot tickets that
    /// already have one.
    fn open_prs(&self) -> Result<Vec<String>, String>;
}

/// The JQL to run: the query's own, else the repo's To Do tickets assigned
/// to the user.
pub fn jql_for(q: &TicketQuery, jira_project: Option<&str>) -> Result<String, String> {
    if let Some(j) = q.jql.as_deref().map(str::trim).filter(|j| !j.is_empty()) {
        return Ok(j.to_string());
    }
    let project = jira_project
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .ok_or("Set JIRA_PROJECT on the repo, or give the schedule a JQL query.")?;
    if !project
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return Err(format!("JIRA_PROJECT `{project}` isn't a project key."));
    }
    Ok(format!(
        "project = \"{project}\" AND assignee = currentUser() AND statusCategory = \"To Do\" ORDER BY priority DESC, created ASC"
    ))
}

/// Whether this pipeline has run on `key` before, in `input` (any outcome).
pub fn attempted(
    conn: &Connection,
    pipeline_id: &str,
    input: &str,
    key: &str,
) -> rusqlite::Result<bool> {
    let mut stmt = conn.prepare("SELECT inputs FROM pipeline_runs WHERE pipeline_id = ?1")?;
    let rows = stmt.query_map([pipeline_id], |r| r.get::<_, String>(0))?;
    for row in rows {
        let v: Value = serde_json::from_str(&row?).unwrap_or_default();
        if let Some(value) = v[input].as_str()
            && super::lane_values(value)
                .iter()
                .any(|k| k.eq_ignore_ascii_case(key))
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// What a firing picks: the tickets, and a line on each one left out.
#[derive(Debug, Default, PartialEq)]
pub struct Picked {
    pub keys: Vec<String>,
    pub skipped: Vec<String>,
}

/// Runs the query and picks up to `max` tickets this pipeline hasn't been
/// run on and that have no open PR.
pub fn pick(
    conn: &Connection,
    pipeline_id: &str,
    q: &TicketQuery,
    jql: &str,
    source: &dyn TicketSource,
) -> Result<Picked, String> {
    let max = q.max.clamp(1, MAX_TICKETS);
    // Ask for more than `max`, as some will be passed over.
    let found = source.search(jql, (max * 5).min(50))?;
    let prs = source.open_prs()?;
    let mut out = Picked::default();
    for key in found {
        if out.keys.len() as u32 >= max {
            break;
        }
        let k = key.to_ascii_uppercase();
        if attempted(conn, pipeline_id, &q.input, &k).map_err(|e| e.to_string())? {
            out.skipped.push(format!("{k}: already picked up"));
            continue;
        }
        if prs.iter().any(|p| mentions(p, &k)) {
            out.skipped.push(format!("{k}: has an open PR"));
            continue;
        }
        out.keys.push(k);
    }
    Ok(out)
}

/// Whether a PR's title or branch names the key (not `DE-12` in `DE-123`).
fn mentions(text: &str, key: &str) -> bool {
    let upper = text.to_ascii_uppercase();
    upper.match_indices(key).any(|(i, _)| {
        let after = upper[i + key.len()..].chars().next();
        let before = upper[..i].chars().next_back();
        !after.is_some_and(|c| c.is_ascii_digit())
            && !before.is_some_and(|c| c.is_ascii_alphanumeric())
    })
}

/// The real reads: the repo's Jira login through the connectors' fetch, and
/// the user's `gh` for the open PRs.
pub struct Live<'a> {
    pub fetch: &'a crate::agents::connect::Live<'a>,
    pub repo: Option<String>,
}

impl TicketSource for Live<'_> {
    fn search(&self, jql: &str, limit: u32) -> Result<Vec<String>, String> {
        use crate::agents::connect::Fetch;
        let query = [
            ("jql", jql.to_string()),
            ("maxResults", limit.to_string()),
            ("fields", "summary".to_string()),
        ];
        let body = self
            .fetch
            .jira("/rest/api/2/search/jql", &query)
            .or_else(|e| {
                if e.contains("404") || e.contains("410") {
                    self.fetch.jira("/rest/api/2/search", &query)
                } else {
                    Err(e)
                }
            })?;
        let v: Value = serde_json::from_slice(&body).map_err(|_| "Jira's answer wasn't JSON.")?;
        Ok(v["issues"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|i| i["key"].as_str().map(str::to_string))
            .collect())
    }

    fn open_prs(&self) -> Result<Vec<String>, String> {
        use crate::agents::connect::Fetch;
        let Some(repo) = &self.repo else {
            return Ok(Vec::new());
        };
        let body = self.fetch.github(
            &format!("repos/{repo}/pulls"),
            &[("state", "open".into()), ("per_page", "100".into())],
            None,
        )?;
        let v: Value = serde_json::from_slice(&body).map_err(|_| "GitHub's answer wasn't JSON.")?;
        Ok(v.as_array()
            .into_iter()
            .flatten()
            .map(|p| {
                format!(
                    "{} {}",
                    p["title"].as_str().unwrap_or_default(),
                    p["head"]["ref"].as_str().unwrap_or_default()
                )
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    struct Fake {
        keys: Vec<&'static str>,
        prs: Vec<&'static str>,
    }

    impl TicketSource for Fake {
        fn search(&self, _: &str, limit: u32) -> Result<Vec<String>, String> {
            Ok(self
                .keys
                .iter()
                .take(limit as usize)
                .map(|k| k.to_string())
                .collect())
        }
        fn open_prs(&self) -> Result<Vec<String>, String> {
            Ok(self.prs.iter().map(|p| p.to_string()).collect())
        }
    }

    fn q(max: u32) -> TicketQuery {
        TicketQuery {
            input: "ticket".into(),
            jql: None,
            max,
        }
    }

    #[test]
    fn builds_the_default_query_from_the_project() {
        assert!(
            jql_for(&q(2), Some("CDC"))
                .unwrap()
                .starts_with("project = \"CDC\"")
        );
        assert!(jql_for(&q(2), None).is_err());
        assert!(jql_for(&q(2), Some("CDC\" OR 1=1")).is_err());
        let mut own = q(2);
        own.jql = Some(" key = DE-1 ".into());
        assert_eq!(jql_for(&own, None).unwrap(), "key = DE-1");
    }

    #[test]
    fn picks_tickets_not_attempted_and_without_an_open_pr() {
        let dir = tempfile::tempdir().unwrap();
        let conn = crate::db::open(&dir.path().join("t.db")).unwrap();
        let def = super::super::PipelineDef {
            name: "P".into(),
            description: None,
            inputs: vec![],
            for_each: vec![],
            only: None,
            steps: vec![],
        };
        super::super::create_run(
            &conn,
            "pick",
            &def,
            &BTreeMap::from([("ticket".to_string(), "de-1".to_string())]),
            None,
        )
        .unwrap();
        let fake = Fake {
            keys: vec!["DE-1", "DE-2", "DE-12", "DE-3", "DE-4"],
            prs: vec!["feature/DE-2 - Basket total", "DE-123: other"],
        };
        let picked = pick(&conn, "pick", &q(2), "jql", &fake).unwrap();
        assert_eq!(picked.keys, ["DE-12", "DE-3"]);
        assert_eq!(
            picked.skipped,
            ["DE-1: already picked up", "DE-2: has an open PR"]
        );
        // Another pipeline hasn't run on DE-1.
        let picked = pick(&conn, "other", &q(1), "jql", &fake).unwrap();
        assert_eq!(picked.keys, ["DE-1"]);
    }
}
