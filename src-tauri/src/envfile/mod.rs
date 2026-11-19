//! Reading and writing dotenv files without losing anything. The tools source
//! these files from shell scripts (`. "$AGENT_HOME/env"`) or read them with
//! dotenv, so values are written single-quoted, which both read literally.
//!
//! Unchanged lines (comments, blank lines, odd lines, entries) are written back
//! byte for byte; only entries that were set are rewritten.
//!
//! Values with a single quote or a line break are refused, since neither reader
//! could take them back. Files are written through a temporary file and a
//! rename, with the mode the caller gives (`600` for every secret file), and a
//! symbolic link is never replaced.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum EnvFileError {
    #[error(
        "`{0}` isn't a valid variable name: use letters, digits and _, not starting with a digit."
    )]
    InvalidKey(String),
    /// Never includes the value, which may be a secret.
    #[error("The value of {0} can't contain a single quote or a line break.")]
    InvalidValue(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvFile {
    lines: Vec<Line>,
    /// Whether the text ended with a newline, so it's written back the same way.
    trailing_newline: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Line {
    Entry(Entry),
    /// Blank lines, comments and anything that isn't `KEY=value`, kept as is.
    Other(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    raw: String,
    export: bool,
    key: String,
    value: String,
}

/// One variable as the editor shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Var<'a> {
    pub key: &'a str,
    pub value: &'a str,
    /// The comment lines straight above it, without `#`.
    pub comment: Option<String>,
}

pub fn parse(text: &str) -> EnvFile {
    let lines = text
        .lines()
        .map(|line| match parse_entry(line) {
            Some(entry) => Line::Entry(entry),
            None => Line::Other(line.to_string()),
        })
        .collect();
    EnvFile {
        lines,
        trailing_newline: text.is_empty() || text.ends_with('\n'),
    }
}

fn parse_entry(line: &str) -> Option<Entry> {
    let trimmed = line.trim_start();
    if trimmed.starts_with('#') {
        return None;
    }
    let (export, rest) = match trimmed.strip_prefix("export") {
        Some(r) if r.starts_with([' ', '\t']) => (true, r.trim_start()),
        _ => (false, trimmed),
    };
    let (key, value) = rest.split_once('=')?;
    let key = key.trim_end();
    if !valid_key(key) {
        return None;
    }
    Some(Entry {
        raw: line.to_string(),
        export,
        key: key.to_string(),
        value: parse_value(value.trim_start()),
    })
}

/// The value as the shell would see it, for the common forms: `'single'`,
/// `"double"` (with `\"`, `\\`, `\$` and `` \` `` escapes) or bare up to a
/// ` #` comment.
fn parse_value(raw: &str) -> String {
    if let Some(rest) = raw.strip_prefix('\'') {
        return rest.split('\'').next().unwrap_or_default().to_string();
    }
    if let Some(rest) = raw.strip_prefix('"') {
        let mut out = String::new();
        let mut chars = rest.chars();
        while let Some(c) = chars.next() {
            match c {
                '"' => break,
                '\\' => match chars.next() {
                    Some(n @ ('"' | '\\' | '$' | '`')) => out.push(n),
                    Some(n) => {
                        out.push('\\');
                        out.push(n);
                    }
                    None => out.push('\\'),
                },
                c => out.push(c),
            }
        }
        return out;
    }
    let end = raw
        .char_indices()
        .find(|&(i, c)| c == '#' && raw[..i].ends_with([' ', '\t']))
        .map_or(raw.len(), |(i, _)| i);
    raw[..end].trim_end().to_string()
}

pub fn valid_key(key: &str) -> bool {
    let mut chars = key.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// `'value'`. Single quotes can't be escaped inside single quotes in a way
/// both the shell and dotenv understand, so they're refused, as are line breaks.
fn quote(key: &str, value: &str) -> Result<String, EnvFileError> {
    if value.contains(['\'', '\n', '\r', '\0']) {
        return Err(EnvFileError::InvalidValue(key.to_string()));
    }
    Ok(format!("'{value}'"))
}

impl EnvFile {
    /// Every variable in file order. A key set twice appears twice; the shell
    /// uses the last, as `get` does.
    pub fn vars(&self) -> Vec<Var<'_>> {
        let mut out = Vec::new();
        let mut comment: Vec<&str> = Vec::new();
        for line in &self.lines {
            match line {
                Line::Entry(e) => {
                    out.push(Var {
                        key: &e.key,
                        value: &e.value,
                        comment: (!comment.is_empty()).then(|| comment.join(" ")),
                    });
                    comment.clear();
                }
                Line::Other(text) => match text.trim().strip_prefix('#') {
                    Some(c) if !c.trim().is_empty() => comment.push(c.trim()),
                    _ => comment.clear(),
                },
            }
        }
        out
    }

    #[cfg(test)]
    pub fn get(&self, key: &str) -> Option<&str> {
        self.lines.iter().rev().find_map(|line| match line {
            Line::Entry(e) if e.key == key => Some(e.value.as_str()),
            _ => None,
        })
    }

    /// Sets every occurrence of `key`, keeping `export`, or adds it at the end.
    pub fn set(&mut self, key: &str, value: &str) -> Result<(), EnvFileError> {
        if !valid_key(key) {
            return Err(EnvFileError::InvalidKey(key.to_string()));
        }
        let quoted = quote(key, value)?;
        let mut found = false;
        for line in &mut self.lines {
            if let Line::Entry(e) = line
                && e.key == key
            {
                found = true;
                let export = if e.export { "export " } else { "" };
                e.raw = format!("{export}{key}={quoted}");
                e.value = value.to_string();
            }
        }
        if !found {
            self.lines.push(Line::Entry(Entry {
                raw: format!("{key}={quoted}"),
                export: false,
                key: key.to_string(),
                value: value.to_string(),
            }));
        }
        Ok(())
    }

    /// Removes every occurrence of `key`. Comments above it stay.
    pub fn remove(&mut self, key: &str) {
        self.lines
            .retain(|line| !matches!(line, Line::Entry(e) if e.key == key));
    }

    /// The same file with every value emptied, for a new client from an existing one.
    pub fn blanked(&self) -> EnvFile {
        let mut out = self.clone();
        for line in &mut out.lines {
            if let Line::Entry(e) = line {
                let export = if e.export { "export " } else { "" };
                e.raw = format!("{export}{}=", e.key);
                e.value.clear();
            }
        }
        out
    }

    pub fn render(&self) -> String {
        let mut out = self
            .lines
            .iter()
            .map(|line| match line {
                Line::Entry(e) => e.raw.as_str(),
                Line::Other(text) => text.as_str(),
            })
            .collect::<Vec<_>>()
            .join("\n");
        if self.trailing_newline && !out.is_empty() {
            out.push('\n');
        }
        out
    }
}

/// Writes `text` to `path` through a temporary file in the same folder and a
/// rename, so a crash never leaves half a file. The result has `mode`. A
/// symlink is refused: the rename would replace the link, not the file it
/// points to.
pub fn write_atomic(path: &Path, text: &str, mode: u32) -> io::Result<()> {
    write_bytes_atomic(path, text.as_bytes(), mode)
}

/// [`write_atomic`] for bytes (an image, say).
pub fn write_bytes_atomic(path: &Path, bytes: &[u8], mode: u32) -> io::Result<()> {
    if fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "{} is a symbolic link; edit the file it points to.",
                path.display()
            ),
        ));
    }
    let dir = path.parent().unwrap_or(Path::new("."));
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let tmp = dir.join(format!(".{name}.devspace-{}.tmp", std::process::id()));
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(mode)
            .open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        // `mode` above is masked by the umask; set it exactly.
        fs::set_permissions(&tmp, fs::Permissions::from_mode(mode))?;
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "# Jira for this client\n\
        JIRA_URL=https://fp.atlassian.net\n\
        \n\
        # Personal token\n\
        # from id.atlassian.com\n\
        export JIRA_API_TOKEN='abc def'\n\
        REPO_DIR=\"$HOME/repos/fp\" # where the code lives\n\
        not a variable\n\
        PLAIN=value # comment\n";

    #[test]
    fn round_trips_unchanged() {
        assert_eq!(parse(SAMPLE).render(), SAMPLE);
        assert_eq!(parse("A=1").render(), "A=1");
        assert_eq!(parse("").render(), "");
    }

    #[test]
    fn reads_values_and_comments() {
        let file = parse(SAMPLE);
        assert_eq!(file.get("JIRA_URL"), Some("https://fp.atlassian.net"));
        assert_eq!(file.get("JIRA_API_TOKEN"), Some("abc def"));
        assert_eq!(file.get("REPO_DIR"), Some("$HOME/repos/fp"));
        assert_eq!(file.get("PLAIN"), Some("value"));
        assert_eq!(parse("A=\"say \\\"hi\\\"\"").get("A"), Some("say \"hi\""));
        assert_eq!(parse("A=x#y").get("A"), Some("x#y"));

        let vars = file.vars();
        let keys: Vec<_> = vars.iter().map(|v| v.key).collect();
        assert_eq!(keys, ["JIRA_URL", "JIRA_API_TOKEN", "REPO_DIR", "PLAIN"]);
        assert_eq!(vars[0].comment.as_deref(), Some("Jira for this client"));
        assert_eq!(
            vars[1].comment.as_deref(),
            Some("Personal token from id.atlassian.com")
        );
        assert_eq!(vars[2].comment, None);
    }

    #[test]
    fn sets_in_place_keeping_everything_else() {
        let mut file = parse(SAMPLE);
        file.set("JIRA_API_TOKEN", "new-token").unwrap();
        file.set("NEW_KEY", "x y").unwrap();
        let expected = SAMPLE.replace(
            "export JIRA_API_TOKEN='abc def'",
            "export JIRA_API_TOKEN='new-token'",
        ) + "NEW_KEY='x y'\n";
        assert_eq!(file.render(), expected);
        assert_eq!(
            parse(&file.render()).get("JIRA_API_TOKEN"),
            Some("new-token")
        );
    }

    #[test]
    fn sets_every_occurrence_and_removes() {
        let mut file = parse("A=1\nB=2\nA=3\n");
        assert_eq!(file.get("A"), Some("3"));
        file.set("A", "9").unwrap();
        assert_eq!(file.render(), "A='9'\nB=2\nA='9'\n");
        file.remove("A");
        assert_eq!(file.render(), "B=2\n");
    }

    #[test]
    fn refuses_bad_keys_and_values_without_echoing_them() {
        let mut file = parse("");
        assert_eq!(
            file.set("1BAD", "x"),
            Err(EnvFileError::InvalidKey("1BAD".into()))
        );
        let err = file.set("TOKEN", "sec'ret").unwrap_err();
        assert!(!err.to_string().contains("sec'ret"));
        assert!(file.set("TOKEN", "a\nb").is_err());
        assert_eq!(file.render(), "");
    }

    #[test]
    fn blanks_values_keeping_comments() {
        let file = parse("# url\nexport JIRA_URL=https://x\nTOKEN='s'\n");
        assert_eq!(file.blanked().render(), "# url\nexport JIRA_URL=\nTOKEN=\n");
    }

    #[test]
    fn writes_atomically_with_the_mode() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fp.env");
        fs::write(&path, "OLD=1\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();

        write_atomic(&path, "NEW='2'\n", 0o600).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "NEW='2'\n");
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        // No temporary file left behind.
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn refuses_to_replace_a_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("real.env");
        fs::write(&target, "A=1\n").unwrap();
        let link = dir.path().join("link.env");
        std::os::unix::fs::symlink(&target, &link).unwrap();

        assert!(write_atomic(&link, "A=2\n", 0o600).is_err());
        assert_eq!(fs::read_to_string(&target).unwrap(), "A=1\n");
        assert!(
            fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
    }
}
