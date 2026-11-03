//! Hiding secret values in run output before it is written to the log.

use std::path::Path;

pub const MASK: &[u8] = "••••".as_bytes();

/// Values shorter than this aren't treated as secrets (`1`, `true`, `yes`).
const MIN_SECRET_LEN: usize = 6;

/// Whether a variable name looks like it holds a secret.
pub fn is_secret_key(key: &str) -> bool {
    let key = key.to_ascii_uppercase();
    ["TOKEN", "SECRET", "PASSWORD", "PASSWD", "KEY"]
        .iter()
        .any(|word| key.contains(word))
}

/// Secret values from environment variables.
pub fn secrets_from_env<I: IntoIterator<Item = (String, String)>>(vars: I) -> Vec<String> {
    vars.into_iter()
        .filter(|(k, v)| is_secret_key(k) && v.len() >= MIN_SECRET_LEN)
        .map(|(_, v)| v)
        .collect()
}

/// Secret values from dotenv files (`KEY=value`, `export KEY='value'`).
/// Files that can't be read are skipped.
pub fn secrets_from_files(paths: &[impl AsRef<Path>]) -> Vec<String> {
    paths
        .iter()
        .filter_map(|p| std::fs::read_to_string(p).ok())
        .flat_map(|text| secrets_from_dotenv(&text))
        .collect()
}

fn secrets_from_dotenv(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            let line = line.strip_prefix("export ").unwrap_or(line);
            if line.starts_with('#') {
                return None;
            }
            let (key, value) = line.split_once('=')?;
            let value = value.trim();
            let value = value
                .strip_prefix('\'')
                .and_then(|v| v.strip_suffix('\''))
                .or_else(|| value.strip_prefix('"').and_then(|v| v.strip_suffix('"')))
                .unwrap_or(value);
            (is_secret_key(key.trim()) && value.len() >= MIN_SECRET_LEN).then(|| value.to_string())
        })
        .collect()
}

/// Replaces secrets in a byte stream. A secret split across two chunks is still
/// caught: the end of a chunk that could be the start of a secret is held back
/// until the next chunk (or `finish`). Anything else is passed through at once,
/// so prompts show up immediately.
pub struct Redactor {
    secrets: Vec<Vec<u8>>,
    pending: Vec<u8>,
}

impl Redactor {
    pub fn new(secrets: impl IntoIterator<Item = String>) -> Self {
        let mut secrets: Vec<Vec<u8>> = secrets
            .into_iter()
            .map(String::into_bytes)
            .filter(|s| s.len() >= MIN_SECRET_LEN)
            .collect();
        // Longest first, so a secret containing another is masked whole.
        secrets.sort_by_key(|s| std::cmp::Reverse(s.len()));
        secrets.dedup();
        Self {
            secrets,
            pending: Vec::new(),
        }
    }

    pub fn feed(&mut self, chunk: &[u8]) -> Vec<u8> {
        self.pending.extend_from_slice(chunk);
        let masked = self.mask(&self.pending);
        let hold = self.partial_secret_suffix(&masked);
        let out = masked[..masked.len() - hold].to_vec();
        self.pending = masked[masked.len() - hold..].to_vec();
        out
    }

    pub fn finish(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.pending)
    }

    fn mask(&self, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(data.len());
        let mut i = 0;
        'outer: while i < data.len() {
            for secret in &self.secrets {
                if data[i..].starts_with(secret) {
                    out.extend_from_slice(MASK);
                    i += secret.len();
                    continue 'outer;
                }
            }
            out.push(data[i]);
            i += 1;
        }
        out
    }

    /// Length of the longest suffix of `data` that is a proper prefix of a secret.
    fn partial_secret_suffix(&self, data: &[u8]) -> usize {
        let mut longest = 0;
        for secret in &self.secrets {
            let max = (secret.len() - 1).min(data.len());
            for len in (longest + 1..=max).rev() {
                if secret.starts_with(&data[data.len() - len..]) {
                    longest = len;
                    break;
                }
            }
        }
        longest
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(redactor: &mut Redactor, chunks: &[&str]) -> String {
        let mut out = Vec::new();
        for c in chunks {
            out.extend(redactor.feed(c.as_bytes()));
        }
        out.extend(redactor.finish());
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn masks_secrets_in_one_chunk() {
        let mut r = Redactor::new(["abc123token".to_string()]);
        assert_eq!(run(&mut r, &["token=abc123token done"]), "token=•••• done");
    }

    #[test]
    fn masks_secrets_split_across_chunks() {
        let mut r = Redactor::new(["abc123token".to_string()]);
        assert_eq!(run(&mut r, &["auth: abc1", "23to", "ken!"]), "auth: ••••!");
    }

    #[test]
    fn passes_unrelated_output_straight_through() {
        let mut r = Redactor::new(["abc123token".to_string()]);
        assert_eq!(
            r.feed(b"Create the ticket? [c/e/q] "),
            b"Create the ticket? [c/e/q] "
        );
        // Only the possible start of the secret is held back.
        assert_eq!(r.feed(b"ab"), b"");
        assert_eq!(r.feed(b"x"), b"abx");
    }

    #[test]
    fn ignores_short_values() {
        let mut r = Redactor::new(["1".to_string(), "yes".to_string()]);
        assert_eq!(run(&mut r, &["DRY_RUN=1 yes"]), "DRY_RUN=1 yes");
    }

    #[test]
    fn finds_secret_keys() {
        for key in [
            "JIRA_API_TOKEN",
            "FIGMA_TOKEN",
            "AWS_SECRET_ACCESS_KEY",
            "db_password",
            "API_KEY",
        ] {
            assert!(is_secret_key(key), "{key}");
        }
        for key in ["JIRA_EMAIL", "PATH", "HOME", "MAX"] {
            assert!(!is_secret_key(key), "{key}");
        }
    }

    #[test]
    fn reads_secrets_from_env_and_dotenv() {
        let env = secrets_from_env([
            ("JIRA_API_TOKEN".to_string(), "tok-123456".to_string()),
            ("JIRA_EMAIL".to_string(), "me@example.com".to_string()),
            ("GH_TOKEN".to_string(), "x".to_string()),
        ]);
        assert_eq!(env, ["tok-123456"]);

        let dotenv = secrets_from_dotenv(
            "# comment\nJIRA_URL=https://x.atlassian.net\nJIRA_API_TOKEN='quoted-secret'\nexport FIGMA_TOKEN=\"figd_abcdef\"\nMAX=2\n",
        );
        assert_eq!(dotenv, ["quoted-secret", "figd_abcdef"]);
    }
}
