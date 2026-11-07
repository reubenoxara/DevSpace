//! Sigrid (Software Improvement Group): what the connector reads from its
//! REST API, `GET` only, for the repo's own customer and system and never
//! another's, and how the answers are cut down for an agent.
//!
//! A repo names its system with `SIGRID_SYSTEM` (and `SIGRID_SUBSYSTEM` when
//! it's one part of a system, as Chill's CMS is `cms` / `backend` and
//! `frontend`); its client names `SIGRID_CUSTOMER`. The user's own token,
//! `SIGRID_TOKEN`, is read for the request alone. Sigrid's answer shapes
//! aren't all documented, so the cutting down is lenient: what it doesn't
//! recognise it passes through.

use serde_json::{Map, Value, json};

use super::run::Client;

/// Sigrid's REST API, under which every read is
/// `/<kind>/<customer>/<system>[/<more>]`.
pub const API: &str = "https://sigrid-says.com/rest/analysis-results/api/v1";

/// Most findings one read returns.
pub const MAX_FINDINGS: usize = 200;

/// The statuses of findings that are dealt with, left out of every read.
const CLOSED: &[&str] = &["FIXED", "ACCEPTED", "FALSE_POSITIVE", "RISK_ACCEPTED"];

/// Whether a repo has Sigrid set up: a system named.
pub fn set_up(client: &Client) -> bool {
    client.var("SIGRID_SYSTEM").is_ok()
}

fn name_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 100
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
        && !s.starts_with('.')
}

/// The client's customer, the repo's system and subsystem, lowercase.
pub fn scope(client: &Client) -> Result<(String, String, Option<String>), String> {
    let customer = client.var("SIGRID_CUSTOMER")?.trim().to_lowercase();
    let system = client.var("SIGRID_SYSTEM")?.trim().to_lowercase();
    let subsystem = client
        .var("SIGRID_SUBSYSTEM")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    for (key, v) in [("SIGRID_CUSTOMER", &customer), ("SIGRID_SYSTEM", &system)] {
        if !name_ok(v) {
            return Err(format!(
                "{key} should be Sigrid's name for it, like `chillinsurance` or `cms`."
            ));
        }
    }
    if let Some(s) = &subsystem
        && !name_ok(s)
    {
        return Err("SIGRID_SUBSYSTEM should be Sigrid's name for it, like `backend`.".into());
    }
    Ok((customer, system, subsystem))
}

/// The URL of one read: `<API>/<kind>/<customer>/<system>[/<more>]`, every
/// part checked so nothing can step outside the repo's own system.
pub fn url(kind: &str, customer: &str, system: &str, more: &[&str]) -> Result<String, String> {
    const KINDS: &[&str] = &[
        "maintainability",
        "architecture-quality",
        "delta-quality",
        "security-findings",
        "reliability-findings",
        "osh-findings",
        "refactoring-candidates",
    ];
    if !KINDS.contains(&kind) {
        return Err(format!("Sigrid: `{kind}` isn't a read DevSpace makes."));
    }
    let mut url = format!("{API}/{kind}/{customer}/{system}");
    for m in more {
        if !name_ok(m) {
            return Err(format!("Sigrid: `{m}` isn't a name it reads."));
        }
        url.push('/');
        url.push_str(m);
    }
    Ok(url)
}

/// The properties refactoring candidates are listed for.
pub const PROPERTIES: &[&str] = &[
    "duplication",
    "unitSize",
    "unitComplexity",
    "unitInterfacing",
    "moduleCoupling",
    "componentIndependence",
    "componentEntanglement",
];

/// A finding's file, from whichever field Sigrid uses.
fn path_of(f: &Value) -> Option<&str> {
    ["filePath", "file", "path", "location", "component"]
        .iter()
        .find_map(|k| f[*k].as_str())
}

fn status_of(f: &Value) -> Option<String> {
    f["status"].as_str().map(|s| s.to_ascii_uppercase())
}

/// The findings in an answer: a list, or a list under `findings`/`results`.
fn findings_of(v: &Value) -> Vec<Value> {
    if let Some(a) = v.as_array() {
        return a.clone();
    }
    for k in ["findings", "results", "data"] {
        if let Some(a) = v[k].as_array() {
            return a.clone();
        }
    }
    Vec::new()
}

/// Open findings, kept to the subsystem's files (with the subsystem's
/// folder taken off their paths, so they match the repo) and to `paths`
/// (file paths or folder prefixes) when given. Returns the findings and a
/// note on what was left out.
pub fn open_findings(
    answer: &Value,
    subsystem: Option<&str>,
    paths: &[String],
) -> (Vec<Value>, String) {
    let all = findings_of(answer);
    let total = all.len();
    let mut open: Vec<Value> = all
        .into_iter()
        .filter(|f| status_of(f).is_none_or(|s| !CLOSED.contains(&s.as_str())))
        .collect();
    let closed = total - open.len();
    let mut notes = Vec::new();
    if closed > 0 {
        notes.push(format!(
            "{closed} fixed, accepted or false positive left out"
        ));
    }

    // A subsystem's findings may carry its folder first; when any do, keep
    // only those and take the folder off.
    if let Some(sub) = subsystem {
        let prefix = format!("{sub}/");
        let has = open
            .iter()
            .any(|f| path_of(f).is_some_and(|p| p.starts_with(&prefix)));
        if has {
            let before = open.len();
            open.retain(|f| path_of(f).is_some_and(|p| p.starts_with(&prefix)));
            for f in &mut open {
                for k in ["filePath", "file", "path", "location", "component"] {
                    if let Some(p) = f[k].as_str().and_then(|p| p.strip_prefix(&prefix)) {
                        f[k] = Value::String(p.to_string());
                    }
                }
            }
            if before > open.len() {
                notes.push(format!(
                    "{} in other subsystems left out",
                    before - open.len()
                ));
            }
        }
    }

    if !paths.is_empty() {
        let before = open.len();
        open.retain(|f| {
            path_of(f).is_some_and(|p| {
                paths.iter().any(|want| {
                    let want = want.trim_start_matches("./");
                    p == want || p.starts_with(&format!("{}/", want.trim_end_matches('/')))
                })
            })
        });
        if before > open.len() {
            notes.push(format!("{} in other files left out", before - open.len()));
        }
    }
    if open.len() > MAX_FINDINGS {
        notes.push(format!("{} more not shown", open.len() - MAX_FINDINGS));
        open.truncate(MAX_FINDINGS);
    }
    (open, notes.join("; "))
}

/// Findings as the agent reads them: the note, then the list.
pub fn findings_text(kind: &str, findings: &[Value], note: &str) -> String {
    let head = format!(
        "{} open {kind} finding{}{}",
        findings.len(),
        if findings.len() == 1 { "" } else { "s" },
        if note.is_empty() {
            String::new()
        } else {
            format!(" ({note})")
        }
    );
    serde_json::to_string_pretty(&json!({ "summary": head, "findings": findings })).unwrap_or(head)
}

/// Vulnerable dependencies from a CycloneDX SBOM: each component with its
/// vulnerabilities (id, severity, what it says and recommends).
pub fn vulnerable_dependencies(sbom: &Value) -> Value {
    let components: Vec<&Value> = sbom["components"]
        .as_array()
        .map(|a| a.iter().collect())
        .unwrap_or_default();
    let name_of = |r: &str| -> String {
        components
            .iter()
            .find(|c| c["bom-ref"].as_str() == Some(r) || c["purl"].as_str() == Some(r))
            .map(|c| {
                format!(
                    "{}{}",
                    c["name"].as_str().unwrap_or(r),
                    c["version"]
                        .as_str()
                        .map(|v| format!("@{v}"))
                        .unwrap_or_default()
                )
            })
            .unwrap_or_else(|| r.to_string())
    };
    let mut by: Map<String, Value> = Map::new();
    for v in sbom["vulnerabilities"].as_array().into_iter().flatten() {
        let severity = v["ratings"]
            .as_array()
            .and_then(|r| r.iter().find_map(|r| r["severity"].as_str()))
            .unwrap_or("unknown");
        let description: String = v["description"]
            .as_str()
            .unwrap_or_default()
            .chars()
            .take(400)
            .collect();
        let item = json!({
            "id": v["id"],
            "severity": severity,
            "description": description,
            "recommendation": v["recommendation"],
        });
        for a in v["affects"].as_array().into_iter().flatten() {
            if let Some(r) = a["ref"].as_str()
                && let Some(l) = by
                    .entry(name_of(r))
                    .or_insert_with(|| json!([]))
                    .as_array_mut()
            {
                l.push(item.clone());
            }
        }
    }
    // Components marked vulnerable with no vulnerability listed still show.
    for c in &components {
        let risky = c["properties"].as_array().is_some_and(|ps| {
            ps.iter().any(|p| {
                p["name"].as_str() == Some("sigrid:risk:vulnerability")
                    && !matches!(
                        p["value"].as_str().map(str::to_ascii_uppercase).as_deref(),
                        Some("NONE" | "LOW" | "UNKNOWN") | None
                    )
            })
        });
        let name = name_of(c["bom-ref"].as_str().or(c["purl"].as_str()).unwrap_or(""));
        if risky && !by.contains_key(&name) {
            by.insert(name, json!([]));
        }
    }
    json!({
        "summary": format!("{} dependenc{} with known vulnerabilities", by.len(), if by.len() == 1 { "y" } else { "ies" }),
        "dependencies": by,
    })
}

/// A short line for a test read: the maintainability rating, if it says.
pub fn rating_line(v: &Value) -> String {
    let rating = ["maintainability", "maintainabilityRating", "rating"]
        .iter()
        .find_map(|k| v[*k].as_f64().or_else(|| v[*k]["rating"].as_f64()));
    match rating {
        Some(r) => format!("maintainability {r:.1} stars"),
        None => "its ratings answered".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_urls_only_for_its_reads_and_names() {
        assert_eq!(
            url("security-findings", "chillinsurance", "cms", &[]).unwrap(),
            "https://sigrid-says.com/rest/analysis-results/api/v1/security-findings/chillinsurance/cms"
        );
        assert_eq!(
            url("refactoring-candidates", "c", "s", &["unitSize"]).unwrap(),
            format!("{API}/refactoring-candidates/c/s/unitSize")
        );
        assert!(url("user-management", "c", "s", &[]).is_err());
        assert!(url("maintainability", "c", "s", &["../x"]).is_err());
        assert!(url("maintainability", "c", "s", &["a/b"]).is_err());
    }

    #[test]
    fn keeps_open_findings_in_the_subsystem_and_files_asked_for() {
        let answer = json!([
            { "id": "1", "filePath": "backend/src/a.php", "status": "RAW", "severity": "HIGH" },
            { "id": "2", "filePath": "backend/src/b.php", "status": "FIXED" },
            { "id": "3", "filePath": "frontend/src/c.ts", "status": "RAW" },
            { "id": "4", "filePath": "backend/lib/d.php", "status": "WILL_FIX" },
        ]);
        let (open, note) = open_findings(&answer, Some("backend"), &[]);
        let ids: Vec<&str> = open.iter().map(|f| f["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["1", "4"]);
        assert_eq!(
            open[0]["filePath"], "src/a.php",
            "the subsystem's folder is taken off"
        );
        assert!(note.contains("1 fixed"), "{note}");
        assert!(note.contains("1 in other subsystems"), "{note}");

        let (open, _) = open_findings(&answer, Some("backend"), &["src".into()]);
        assert_eq!(open.len(), 1);
        let (open, _) = open_findings(&answer, Some("backend"), &["lib/d.php".into()]);
        assert_eq!(open[0]["id"], "4");

        // Paths without the subsystem's folder: nothing is taken off.
        let plain = json!({ "findings": [{ "id": "9", "file": "src/x.php" }] });
        let (open, _) = open_findings(&plain, Some("backend"), &[]);
        assert_eq!(open.len(), 1);
    }

    #[test]
    fn cuts_an_sbom_down_to_vulnerable_dependencies() {
        let sbom = json!({
            "components": [
                { "bom-ref": "pkg:npm/lodash@4.17.20", "name": "lodash", "version": "4.17.20" },
                { "bom-ref": "pkg:npm/vite@5.0.0", "name": "vite", "version": "5.0.0",
                  "properties": [{ "name": "sigrid:risk:vulnerability", "value": "HIGH" }] },
                { "bom-ref": "pkg:npm/zod@3.0.0", "name": "zod", "version": "3.0.0",
                  "properties": [{ "name": "sigrid:risk:vulnerability", "value": "NONE" }] }
            ],
            "vulnerabilities": [{
                "id": "CVE-2021-23337",
                "ratings": [{ "severity": "high" }],
                "description": "Command injection.",
                "recommendation": "Upgrade to 4.17.21",
                "affects": [{ "ref": "pkg:npm/lodash@4.17.20" }]
            }]
        });
        let v = vulnerable_dependencies(&sbom);
        assert_eq!(
            v["dependencies"]["lodash@4.17.20"][0]["id"],
            "CVE-2021-23337"
        );
        assert_eq!(v["dependencies"]["lodash@4.17.20"][0]["severity"], "high");
        assert!(v["dependencies"]["vite@5.0.0"].is_array());
        assert!(v["dependencies"].get("zod@3.0.0").is_none());
        assert_eq!(v["summary"], "2 dependencies with known vulnerabilities");
    }

    #[test]
    fn says_the_rating() {
        assert_eq!(
            rating_line(&json!({ "maintainability": 3.24 })),
            "maintainability 3.2 stars"
        );
        assert_eq!(rating_line(&json!({})), "its ratings answered");
    }
}
