//! Concurrency keys: runs that share one never overlap. A tool's
//! `concurrency` names a key made from its inputs (`{client}/{tickets}`);
//! `launch` works out a run's keys when it starts and records them, and the
//! runner waits, queued, while an earlier run with any of the same keys is
//! still queued or running. Keys are global, so jira-pickup's
//! `{client}/{tickets}` and another tool's `{client}/{target}` on the same
//! ticket wait for each other.

use rusqlite::{Connection, params};

use crate::manifest::command::{InputValue, RunInputs};
use crate::manifest::types::{Concurrency, Tool};

/// The most keys one run may hold; more values than this hold none (a run
/// on 60 tickets is a batch, and the agent locks each ticket itself).
pub const MAX_KEYS: usize = 50;

/// The `{name}` placeholders in a key, in order.
pub fn placeholders(template: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('}') else { break };
        out.push(after[..end].to_string());
        rest = &after[end + 1..];
    }
    out
}

/// An input's values: each of a list, a text split at commas and spaces, a
/// number, or `1` for a ticked box. Empty when unset.
fn values(inputs: &RunInputs, name: &str) -> Vec<String> {
    let v = inputs.params.get(name).or_else(|| inputs.env.get(name));
    let mut out: Vec<String> = match v {
        Some(InputValue::Text(t)) => crate::pipelines::lane_values(t),
        Some(InputValue::List(l)) => l
            .iter()
            .flat_map(|v| crate::pipelines::lane_values(v))
            .collect(),
        Some(InputValue::Number(n)) => vec![n.to_string()],
        Some(InputValue::Bool(true)) => vec!["1".into()],
        Some(InputValue::Bool(false)) | None => vec![],
    };
    out.dedup();
    out
}

/// Every key a template gives: one per combination of its inputs' values.
/// `None` when an input in it is empty.
fn expand(template: &str, inputs: &RunInputs) -> Option<Vec<String>> {
    let mut keys = vec![String::new()];
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('}') else { break };
        let literal = &rest[..start];
        let vals = values(inputs, &after[..end]);
        if vals.is_empty() {
            return None;
        }
        let mut next = Vec::new();
        for k in &keys {
            for v in &vals {
                next.push(format!("{k}{literal}{v}"));
                if next.len() > MAX_KEYS {
                    return Some(vec![]);
                }
            }
        }
        keys = next;
        rest = &after[end + 1..];
    }
    Some(
        keys.into_iter()
            .map(|k| format!("{k}{rest}").trim().to_lowercase())
            .filter(|k| !k.is_empty())
            .collect(),
    )
}

/// A run's keys from its tool's `concurrency` and its inputs, sorted.
pub fn keys(c: &Concurrency, inputs: &RunInputs) -> Vec<String> {
    let mut keys = match expand(&c.key, inputs) {
        Some(keys) => keys,
        None => c
            .when_empty
            .as_deref()
            .and_then(|t| expand(t, inputs))
            .unwrap_or_default(),
    };
    keys.sort();
    keys.dedup();
    keys
}

/// A tool's keys for these inputs, none when it has no `concurrency`.
pub fn keys_for(tool: &Tool, inputs: &RunInputs) -> Vec<String> {
    tool.concurrency
        .as_ref()
        .map(|c| keys(c, inputs))
        .unwrap_or_default()
}

/// Problems with a tool's `concurrency`, as `<at>.concurrency…: message`.
pub fn validate(tool: &Tool, at: &str, issues: &mut Vec<String>) {
    let Some(c) = &tool.concurrency else { return };
    let names: Vec<&str> = tool
        .params
        .iter()
        .chain(&tool.env)
        .map(|p| p.name.as_str())
        .collect();
    for (field, template) in [("key", Some(&c.key)), ("whenEmpty", c.when_empty.as_ref())] {
        let Some(template) = template else { continue };
        if template.trim().is_empty() {
            issues.push(format!("{at}.concurrency.{field}: can't be empty"));
        }
        if template.matches('{').count() != template.matches('}').count() {
            issues.push(format!("{at}.concurrency.{field}: every `{{` needs a `}}`"));
        }
        for p in placeholders(template) {
            if !names.contains(&p.as_str()) {
                issues.push(format!(
                    "{at}.concurrency.{field}: `{{{p}}}` isn't one of the tool's params or env inputs"
                ));
            }
        }
    }
}

/// Records a run's keys, one per line.
pub fn set(conn: &Connection, run_id: &str, keys: &[String]) -> rusqlite::Result<()> {
    let value = (!keys.is_empty()).then(|| keys.join("\n"));
    conn.execute(
        "UPDATE runs SET concurrency_keys = ?2 WHERE id = ?1",
        params![run_id, value],
    )?;
    Ok(())
}

/// The first key this run shares with a run that's going, or with an
/// earlier one that's still queued, and that run's tool: why it waits.
pub fn held(conn: &Connection, run_id: &str) -> rusqlite::Result<Option<(String, String)>> {
    let mine: Option<(String, String)> = conn
        .query_row(
            "SELECT concurrency_keys, created_at FROM runs WHERE id = ?1 AND concurrency_keys IS NOT NULL",
            [run_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map(Some)
        .or_else(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => Ok(None),
            e => Err(e),
        })?;
    let Some((mine, created_at)) = mine else {
        return Ok(None);
    };
    let mine: Vec<&str> = mine.lines().collect();
    let mut stmt = conn.prepare(
        "SELECT concurrency_keys, tool_name FROM runs
         WHERE id != ?1 AND concurrency_keys IS NOT NULL
           AND (status = 'running'
                OR (status = 'queued' AND (created_at < ?2 OR (created_at = ?2 AND id < ?1))))
         ORDER BY created_at, id",
    )?;
    let others = stmt.query_map(params![run_id, created_at], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })?;
    for other in others {
        let (keys, tool) = other?;
        if let Some(k) = keys.lines().find(|k| mine.contains(k)) {
            return Ok(Some((k.to_string(), tool)));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn inputs(params: &[(&str, InputValue)]) -> RunInputs {
        RunInputs {
            params: params
                .iter()
                .map(|(k, v)| (k.to_string(), v.clone()))
                .collect::<BTreeMap<_, _>>(),
            env: BTreeMap::new(),
        }
    }

    fn pickup() -> Concurrency {
        Concurrency {
            key: "{client}/{tickets}".into(),
            when_empty: Some("{client}@pickup".into()),
        }
    }

    #[test]
    fn makes_one_key_per_ticket_ignoring_case() {
        let i = inputs(&[
            ("client", InputValue::Text("FP_BAU".into())),
            (
                "tickets",
                InputValue::List(vec!["DE-1".into(), "de-2, DE-1".into()]),
            ),
        ]);
        assert_eq!(keys(&pickup(), &i), vec!["fp_bau/de-1", "fp_bau/de-2"]);

        let i = inputs(&[
            ("client", InputValue::Text("FP_BAU".into())),
            ("tickets", InputValue::Text("DE-1 DE-3".into())),
        ]);
        assert_eq!(keys(&pickup(), &i), vec!["fp_bau/de-1", "fp_bau/de-3"]);
    }

    #[test]
    fn falls_back_when_an_input_is_empty() {
        let i = inputs(&[("client", InputValue::Text("FP_BAU".into()))]);
        assert_eq!(keys(&pickup(), &i), vec!["fp_bau@pickup"]);
        let without = Concurrency {
            key: "{client}/{tickets}".into(),
            when_empty: None,
        };
        assert!(keys(&without, &i).is_empty());
        // No client either: no key at all.
        assert!(keys(&pickup(), &RunInputs::default()).is_empty());
    }

    #[test]
    fn too_many_values_hold_no_key() {
        let many: Vec<String> = (0..60).map(|n| format!("DE-{n}")).collect();
        let i = inputs(&[
            ("client", InputValue::Text("FP".into())),
            ("tickets", InputValue::List(many)),
        ]);
        assert!(keys(&pickup(), &i).is_empty());
    }

    #[test]
    fn validates_placeholders() {
        let mut tool: Tool = serde_json::from_value(serde_json::json!({
            "id": "pickup", "name": "Pickup", "kind": "agent", "command": ["x", "{client}"],
            "params": [{"name": "client", "type": "client"}],
            "concurrency": {"key": "{client}/{ticket", "whenEmpty": "{nope}"}
        }))
        .unwrap();
        let mut issues = Vec::new();
        validate(&tool, "tools[0]", &mut issues);
        assert_eq!(
            issues,
            vec![
                "tools[0].concurrency.key: every `{` needs a `}`",
                "tools[0].concurrency.whenEmpty: `{nope}` isn't one of the tool's params or env inputs",
            ]
        );
        tool.concurrency = Some(Concurrency {
            key: "{client}".into(),
            when_empty: None,
        });
        issues.clear();
        validate(&tool, "tools[0]", &mut issues);
        assert!(issues.is_empty());
    }

    #[test]
    fn a_run_waits_for_one_sharing_a_key() {
        let dir = tempfile::tempdir().unwrap();
        let conn = crate::db::open(&dir.path().join("t.db")).unwrap();
        let add = |id: &str, at: &str, status: &str, keys: &[&str]| {
            conn.execute(
                "INSERT INTO runs (id, tool_id, tool_name, trigger, status, created_at, log_path, inputs_json)
                 VALUES (?1, 't', ?1, 'manual', ?2, ?3, '/dev/null', '{}')",
                params![id, status, at],
            )
            .unwrap();
            let keys: Vec<String> = keys.iter().map(|k| k.to_string()).collect();
            set(&conn, id, &keys).unwrap();
        };
        add("a", "2026-11-07T01:00:00Z", "running", &["fp/de-1"]);
        add(
            "b",
            "2026-11-07T02:00:00Z",
            "queued",
            &["fp/de-1", "fp/de-2"],
        );
        add("c", "2026-11-07T03:00:00Z", "queued", &["fp/de-2"]);
        add("d", "2026-11-07T04:00:00Z", "queued", &["fp/de-9"]);
        add("e", "2026-11-07T05:00:00Z", "queued", &[]);

        assert_eq!(held(&conn, "a").unwrap(), None);
        assert_eq!(
            held(&conn, "b").unwrap(),
            Some(("fp/de-1".into(), "a".into()))
        );
        // c waits behind b, which is queued earlier on de-2.
        assert_eq!(
            held(&conn, "c").unwrap(),
            Some(("fp/de-2".into(), "b".into()))
        );
        assert_eq!(held(&conn, "d").unwrap(), None);
        assert_eq!(held(&conn, "e").unwrap(), None);

        conn.execute("UPDATE runs SET status = 'succeeded' WHERE id = 'a'", [])
            .unwrap();
        assert_eq!(held(&conn, "b").unwrap(), None);
    }
}
