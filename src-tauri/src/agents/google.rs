//! Google: what the connector reads from Sheets and Docs for runner agents,
//! `GET` only, and only the files the ticket links or the client lists in
//! `GOOGLE_FILES`, never a search of the user's Drive.
//!
//! The login is the user's own OAuth client (`GOOGLE_CLIENT_ID`,
//! `GOOGLE_CLIENT_SECRET`) with a read-only refresh token
//! (`GOOGLE_REFRESH_TOKEN`, `spreadsheets.readonly` and
//! `documents.readonly`), kept in `logins.env`. Each connector process swaps
//! the refresh token for an access token once (the only `POST`, to
//! `oauth2.googleapis.com`, with the values in curl's config on stdin) and
//! keeps it in memory for its life, which is under an hour.
//!
//! Writing to a sheet is a script's job, never the connector's: the
//! Workflows' `sheet-status.js` has its own token with write access.

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use regex::Regex;
use serde_json::{Value, json};

use super::run::{Client, Setup, curl, curl_quote};

/// Where the refresh token is swapped for an access token.
pub const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
/// Sheets' API: `/<id>` for a spreadsheet, `/<id>/values/<range>` for cells.
pub const SHEETS_API: &str = "https://sheets.googleapis.com/v4/spreadsheets";
/// Docs' API: `/<id>` for a document.
pub const DOCS_API: &str = "https://docs.googleapis.com/v1/documents";

/// The scopes the connector's token should have: reading only.
pub const READ_SCOPES: &[&str] = &[
    "https://www.googleapis.com/auth/spreadsheets.readonly",
    "https://www.googleapis.com/auth/documents.readonly",
];

/// The login keys, in `logins.env`.
pub const LOGIN: &[&str] = &[
    "GOOGLE_CLIENT_ID",
    "GOOGLE_CLIENT_SECRET",
    "GOOGLE_REFRESH_TOKEN",
];

/// The client's own list of files its agents may read.
pub const FILES_KEY: &str = "GOOGLE_FILES";

/// Most rows one sheet read returns.
pub const MAX_ROWS: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Sheet,
    Doc,
}

/// A Google file named by a link or an id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRef {
    /// `None` for a bare id, which could be either.
    pub kind: Option<Kind>,
    pub id: String,
    /// The tab a sheet's link points at (`#gid=123`).
    pub gid: Option<String>,
}

fn id_ok(id: &str) -> bool {
    (20..=100).contains(&id.len())
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn link_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r#"https://docs\.google\.com/(spreadsheets|document)/(?:u/\d+/)?d/([A-Za-z0-9_-]{20,100})[^\s"'<>|\]\)]*"#,
        )
        .expect("valid regex")
    })
}

fn gid_of(link: &str) -> Option<String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[#?&]gid=(\d{1,12})").expect("valid regex"))
        .captures(link)
        .map(|c| c[1].to_string())
}

/// A file from a `docs.google.com` link or a bare id.
pub fn parse_file(given: &str) -> Result<FileRef, String> {
    let given = given.trim();
    if let Some(c) = link_re().captures(given) {
        let kind = if &c[1] == "spreadsheets" {
            Kind::Sheet
        } else {
            Kind::Doc
        };
        return Ok(FileRef {
            kind: Some(kind),
            id: c[2].to_string(),
            gid: (kind == Kind::Sheet).then(|| gid_of(given)).flatten(),
        });
    }
    if id_ok(given) {
        return Ok(FileRef {
            kind: None,
            id: given.to_string(),
            gid: None,
        });
    }
    Err("That isn't a Google Sheets or Docs link (docs.google.com/spreadsheets/d/… or /document/d/…) or a file id.".into())
}

/// The Sheets and Docs a text links, each once.
pub fn links_in(text: &str) -> Vec<FileRef> {
    let mut out: Vec<FileRef> = Vec::new();
    for m in link_re().find_iter(text) {
        if let Ok(f) = parse_file(m.as_str())
            && !out.iter().any(|o| o.id == f.id)
        {
            out.push(f);
        }
    }
    out
}

/// The ids in the client's `GOOGLE_FILES` (links or ids, separated by
/// commas, spaces or new lines); what isn't one is left out.
pub fn listed_files(client: &Client) -> Vec<String> {
    client
        .var(FILES_KEY)
        .map(|v| {
            v.split(|c: char| c == ',' || c.is_whitespace())
                .filter(|s| !s.is_empty())
                .filter_map(|s| parse_file(s).ok())
                .map(|f| f.id)
                .collect()
        })
        .unwrap_or_default()
}

/// curl's config for the token exchange: the values as form fields, so
/// nothing secret is ever in argv.
pub fn token_config(client_id: &str, secret: &str, refresh: &str) -> String {
    [
        ("client_id", client_id),
        ("client_secret", secret),
        ("refresh_token", refresh),
        ("grant_type", "refresh_token"),
    ]
    .iter()
    .map(|(k, v)| format!("data-urlencode = {}\n", curl_quote(&format!("{k}={v}"))))
    .collect()
}

/// The scopes in a token answer that do more than read.
pub fn write_scopes(scope: &str) -> Vec<String> {
    scope
        .split_whitespace()
        .filter(|s| !s.ends_with(".readonly") && *s != "openid" && !s.contains("userinfo"))
        .map(String::from)
        .collect()
}

/// The access token for this login, kept for the process's life (an access
/// token lasts an hour; one is swapped again a minute before it ends).
pub fn access_token(setup: &Setup, client: &Client) -> Result<String, String> {
    let (id, secret, refresh) = (
        client.var("GOOGLE_CLIENT_ID")?,
        client.var("GOOGLE_CLIENT_SECRET")?,
        client.var("GOOGLE_REFRESH_TOKEN")?,
    );
    static CACHE: Mutex<Option<(String, String, Instant)>> = Mutex::new(None);
    if let Ok(cache) = CACHE.lock()
        && let Some((r, token, until)) = cache.as_ref()
        && r == refresh
        && Instant::now() < *until
    {
        return Ok(token.clone());
    }
    let answer = exchange(setup, id, secret, refresh)?;
    let token = answer["access_token"]
        .as_str()
        .ok_or("Google didn't give an access token.")?
        .to_string();
    let secs = answer["expires_in"].as_u64().unwrap_or(3600).max(120) - 60;
    if let Ok(mut cache) = CACHE.lock() {
        *cache = Some((
            refresh.to_string(),
            token.clone(),
            Instant::now() + Duration::from_secs(secs),
        ));
    }
    Ok(token)
}

/// The token exchange's answer: `access_token`, `expires_in` and `scope`.
pub fn exchange(setup: &Setup, id: &str, secret: &str, refresh: &str) -> Result<Value, String> {
    let body = curl(setup, &token_config(id, secret, refresh), &[TOKEN_URL]).map_err(|e| {
        if e.contains("400") || e.contains("401") {
            format!("Google: {e} (is GOOGLE_REFRESH_TOKEN right, and made with this GOOGLE_CLIENT_ID? Run scripts/google-login.js again in ../Workflows to make a new one.)")
        } else {
            format!("Google: {e}")
        }
    })?;
    serde_json::from_slice(&body).map_err(|_| "Google's token answer wasn't JSON.".to_string())
}

/// A `GET` on Sheets' or Docs' API with the access token in a header on
/// stdin; any other host is refused.
pub fn get(
    setup: &Setup,
    client: &Client,
    url: &str,
    query: &[(&str, String)],
) -> Result<Vec<u8>, String> {
    if !(url.starts_with(&format!("{SHEETS_API}/")) || url.starts_with(&format!("{DOCS_API}/"))) {
        return Err("DevSpace only reads Google Sheets and Docs.".into());
    }
    let token = access_token(setup, client)?;
    let config = format!(
        "header = {}\n",
        curl_quote(&format!("Authorization: Bearer {token}"))
    );
    // -G: the query goes in the URL; nothing is ever sent as a body.
    let mut args = vec!["-G".to_string()];
    for (k, v) in query {
        args.push("--data-urlencode".into());
        args.push(format!("{k}={v}"));
    }
    args.extend(["-H".into(), "Accept: application/json".into(), url.into()]);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    curl(setup, &config, &refs).map_err(|e| {
        if e.contains("403") || e.contains("404") {
            format!("Google: {e} (can your Google account open this file?)")
        } else {
            format!("Google: {e}")
        }
    })
}

/// A sheet's tabs from its metadata: `{title, rows, columns}` each, with the
/// tab's id, in order.
pub fn tabs(meta: &Value) -> Vec<(String, String, u64, u64)> {
    meta["sheets"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| {
            let p = &s["properties"];
            (
                p["sheetId"]
                    .as_i64()
                    .map(|n| n.to_string())
                    .unwrap_or_default(),
                p["title"].as_str().unwrap_or_default().to_string(),
                p["gridProperties"]["rowCount"].as_u64().unwrap_or(0),
                p["gridProperties"]["columnCount"].as_u64().unwrap_or(0),
            )
        })
        .collect()
}

/// A tab's name quoted for A1 notation: `'Design list'`.
pub fn quote_tab(title: &str) -> String {
    format!("'{}'", title.replace('\'', "''"))
}

/// A sheet read cut down: its title, its tabs and up to [`MAX_ROWS`] rows
/// of the range read, with trailing empty rows dropped.
pub fn sheet_summary(meta: &Value, values: &Value) -> Value {
    let mut rows: Vec<Value> = values["values"].as_array().cloned().unwrap_or_default();
    while rows.last().is_some_and(|r| {
        r.as_array()
            .is_none_or(|c| c.iter().all(|v| v.as_str() == Some("")))
    }) {
        rows.pop();
    }
    let total = rows.len();
    rows.truncate(MAX_ROWS);
    let mut out = json!({
        "title": meta["properties"]["title"],
        "tabs": tabs(meta).into_iter().map(|(_, title, rows, columns)| json!({
            "title": title, "rows": rows, "columns": columns,
        })).collect::<Vec<_>>(),
        "range": values["range"],
        "values": rows,
    });
    if total > MAX_ROWS {
        out["note"] = json!(format!(
            "{total} rows; the first {MAX_ROWS} are shown. Read a narrower range for the rest."
        ));
    }
    out
}

/// A document's text: headings as `#`, list items as `-`, tables as rows
/// of `|`.
pub fn doc_text(doc: &Value) -> String {
    let mut out = String::new();
    if let Some(t) = doc["title"].as_str() {
        out.push_str(&format!("# {t}\n\n"));
    }
    content_text(&doc["body"]["content"], &mut out);
    out.trim_end().to_string() + "\n"
}

fn paragraph_text(p: &Value) -> String {
    p["elements"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| {
            e["textRun"]["content"]
                .as_str()
                .map(String::from)
                .or_else(|| {
                    e["richLink"]["richLinkProperties"]["title"]
                        .as_str()
                        .map(String::from)
                })
        })
        .collect::<String>()
        .trim_end_matches('\n')
        .to_string()
}

fn content_text(content: &Value, out: &mut String) {
    for el in content.as_array().into_iter().flatten() {
        if let Some(p) = el.get("paragraph") {
            let text = paragraph_text(p);
            if text.trim().is_empty() {
                continue;
            }
            let style = p["paragraphStyle"]["namedStyleType"]
                .as_str()
                .unwrap_or_default();
            let prefix = match style {
                "TITLE" | "HEADING_1" => "# ",
                "HEADING_2" | "SUBTITLE" => "## ",
                "HEADING_3" => "### ",
                "HEADING_4" | "HEADING_5" | "HEADING_6" => "#### ",
                _ if p.get("bullet").is_some() => "- ",
                _ => "",
            };
            out.push_str(prefix);
            out.push_str(&text);
            out.push_str(if prefix.starts_with('#') {
                "\n\n"
            } else {
                "\n"
            });
        } else if let Some(t) = el.get("table") {
            out.push('\n');
            for row in t["tableRows"].as_array().into_iter().flatten() {
                let cells: Vec<String> = row["tableCells"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|c| {
                        let mut s = String::new();
                        content_text(&c["content"], &mut s);
                        s.trim().replace('\n', " ").replace('|', "\\|")
                    })
                    .collect();
                out.push_str(&format!("| {} |\n", cells.join(" | ")));
            }
            out.push('\n');
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHEET: &str = "1oGj31KQfUDWmwVzOzCvrwylui2rEq-OmVamCFUDS6GM";

    #[test]
    fn finds_sheets_and_docs_in_links_and_ids() {
        let f = parse_file(&format!(
            "https://docs.google.com/spreadsheets/d/{SHEET}/edit?gid=0#gid=42"
        ))
        .unwrap();
        assert_eq!(f.kind, Some(Kind::Sheet));
        assert_eq!(f.id, SHEET);
        assert_eq!(f.gid.as_deref(), Some("0"));
        let d =
            parse_file("https://docs.google.com/document/u/1/d/1AbCdEfGhIjKlMnOpQrStUvWxYz/edit")
                .unwrap();
        assert_eq!(
            (d.kind, d.id.as_str()),
            (Some(Kind::Doc), "1AbCdEfGhIjKlMnOpQrStUvWxYz")
        );
        assert_eq!(parse_file(SHEET).unwrap().kind, None);
        assert!(parse_file("https://drive.google.com/file/d/abc/view").is_err());
        assert!(parse_file("../../etc/passwd").is_err());
    }

    #[test]
    fn lists_each_linked_file_once() {
        let text = format!(
            "See https://docs.google.com/spreadsheets/d/{SHEET}/edit#gid=0 and (https://docs.google.com/spreadsheets/d/{SHEET}/edit) and https://docs.google.com/document/d/1AbCdEfGhIjKlMnOpQrStUvWxYz/edit."
        );
        let found = links_in(&text);
        assert_eq!(found.len(), 2);
        assert_eq!(found[1].kind, Some(Kind::Doc));
    }

    #[test]
    fn keeps_the_login_out_of_argv_in_the_token_config() {
        let c = token_config("id.apps", "GOCSPX-secret\"x", "1//refresh");
        assert!(c.contains("data-urlencode = \"client_secret=GOCSPX-secret\\\"x\"\n"));
        assert!(c.contains("grant_type=refresh_token"));
    }

    #[test]
    fn spots_scopes_that_write() {
        assert!(write_scopes(&READ_SCOPES.join(" ")).is_empty());
        assert_eq!(
            write_scopes("https://www.googleapis.com/auth/spreadsheets openid"),
            vec!["https://www.googleapis.com/auth/spreadsheets"]
        );
    }

    #[test]
    fn cuts_a_sheet_down() {
        let meta = json!({
            "properties": { "title": "Design List" },
            "sheets": [
                { "properties": { "sheetId": 0, "title": "Chill", "gridProperties": { "rowCount": 182, "columnCount": 8 } } },
                { "properties": { "sheetId": 7, "title": "Status map", "gridProperties": { "rowCount": 20, "columnCount": 2 } } },
            ],
        });
        let values = json!({
            "range": "Chill!A1:H182",
            "values": [["Page Template", "Dev Status"], ["Homepage", "QA"], [""], []],
        });
        let s = sheet_summary(&meta, &values);
        assert_eq!(s["title"], "Design List");
        assert_eq!(s["tabs"][1]["title"], "Status map");
        assert_eq!(s["values"].as_array().unwrap().len(), 2);
        assert!(s.get("note").is_none());
        assert_eq!(tabs(&meta)[1].0, "7");
        assert_eq!(quote_tab("Bob's list"), "'Bob''s list'");
    }

    #[test]
    fn reads_a_docs_text_with_headings_lists_and_tables() {
        let doc = json!({
            "title": "Brief",
            "body": { "content": [
                { "sectionBreak": {} },
                { "paragraph": { "paragraphStyle": { "namedStyleType": "HEADING_1" },
                  "elements": [{ "textRun": { "content": "Goals\n" } }] } },
                { "paragraph": { "paragraphStyle": { "namedStyleType": "NORMAL_TEXT" }, "bullet": {},
                  "elements": [{ "textRun": { "content": "Faster " } }, { "textRun": { "content": "quotes\n" } }] } },
                { "table": { "tableRows": [
                    { "tableCells": [
                        { "content": [{ "paragraph": { "elements": [{ "textRun": { "content": "Page\n" } }] } }] },
                        { "content": [{ "paragraph": { "elements": [{ "textRun": { "content": "a|b\n" } }] } }] },
                    ] },
                ] } },
            ] },
        });
        assert_eq!(
            doc_text(&doc),
            "# Brief\n\n# Goals\n\n- Faster quotes\n\n| Page | a\\|b |\n"
        );
    }
}
