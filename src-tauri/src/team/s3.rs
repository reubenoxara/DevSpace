//! The team lock store on S3, or anything S3-compatible by endpoint, through
//! curl's `--aws-sigv4` as the connectors call curl: the access key and
//! secret go in curl's config on stdin, never in argv, and no AWS SDK.
//!
//! Every answer's `Date` is the time `TeamLocks` works from. A conditional
//! write that loses is `412 Precondition Failed`, or `409` when S3 sees two
//! conditional writes at once; both are `Put::Conflict`.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use super::{Bucket, Condition, Got, LockError, Put, sha256};

/// Where the bucket is and the teammate's key for it (Settings › Team).
pub struct S3Settings {
    pub bucket: String,
    pub region: String,
    /// An S3-compatible endpoint (`https://…`), path-style; empty for AWS.
    pub endpoint: String,
    pub access_key: String,
    pub secret: String,
}

// Never print the secret.
impl std::fmt::Debug for S3Settings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("S3Settings")
            .field("bucket", &self.bucket)
            .field("region", &self.region)
            .field("endpoint", &self.endpoint)
            .finish_non_exhaustive()
    }
}

pub struct S3Bucket {
    settings: S3Settings,
    curl: PathBuf,
}

/// How long one call may take before the store counts as unreachable.
const TIMEOUT_SECS: &str = "20";

impl S3Bucket {
    pub fn new(settings: S3Settings, curl: PathBuf) -> Result<Self, LockError> {
        let bad = |what: &str| Err(LockError::Settings(what.to_string()));
        let name_ok = |s: &str, extra: &[char]| {
            !s.is_empty()
                && s.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || extra.contains(&c))
        };
        if !name_ok(&settings.bucket, &['-', '.']) {
            return bad("The bucket name is lower-case letters, digits, '-' and '.'.");
        }
        if !name_ok(&settings.region, &['-']) {
            return bad("The region is lower-case letters, digits and '-', like eu-west-2.");
        }
        if !settings.endpoint.is_empty() && !settings.endpoint.starts_with("https://") {
            return bad("The endpoint must start with https://.");
        }
        if settings.access_key.is_empty() || settings.secret.is_empty() {
            return bad("The access key and secret are both needed.");
        }
        // Both go on one `user = "key:secret"` line of curl's config.
        if settings.access_key.contains([':', '\n', '\r']) || settings.secret.contains(['\n', '\r'])
        {
            return bad("The access key or secret has a character keys never have.");
        }
        Ok(S3Bucket { settings, curl })
    }

    fn url(&self, object: &str) -> String {
        let s = &self.settings;
        if s.endpoint.is_empty() {
            format!(
                "https://{}.s3.{}.amazonaws.com/{object}",
                s.bucket, s.region
            )
        } else {
            format!("{}/{}/{object}", s.endpoint.trim_end_matches('/'), s.bucket)
        }
    }

    /// One signed request; the answer's status, headers and body.
    fn call(&self, args: &[&str], payload: &[u8]) -> Result<Answer, LockError> {
        let s = &self.settings;
        let config = format!(
            "user = {}\naws-sigv4 = {}\n",
            crate::agents::run::curl_quote(&format!("{}:{}", s.access_key, s.secret)),
            crate::agents::run::curl_quote(&format!("aws:amz:{}:s3", s.region)),
        );
        let content_sha = format!("x-amz-content-sha256: {}", sha256::hex(payload));
        let mut child = Command::new(&self.curl)
            .args(["-sS", "--config", "-", "--max-time", TIMEOUT_SECS])
            .args(["-D", "-", "-H", "Expect:", "-H", &content_sha])
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| LockError::Unreachable(format!("couldn't run curl: {e}")))?;
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(config.as_bytes());
        }
        let output = child
            .wait_with_output()
            .map_err(|e| LockError::Unreachable(e.to_string()))?;
        if !output.status.success() {
            return Err(LockError::Unreachable(
                String::from_utf8_lossy(&output.stderr).trim().to_string(),
            ));
        }
        parse_answer(&output.stdout)
    }
}

impl Bucket for S3Bucket {
    fn get(&self, object: &str) -> Result<Got, LockError> {
        let answer = self.call(&[&self.url(object)], b"")?;
        let now = answer.now()?;
        match answer.status {
            200 => {
                let etag = answer
                    .header("etag")
                    .ok_or_else(|| answer.unexpected())?
                    .to_string();
                Ok(Got {
                    object: Some((answer.body, etag)),
                    now,
                })
            }
            404 => Ok(Got { object: None, now }),
            _ => Err(answer.unexpected()),
        }
    }

    fn put(&self, object: &str, body: &[u8], when: &Condition) -> Result<Put, LockError> {
        let condition = match when {
            Condition::Absent => "If-None-Match: *".to_string(),
            Condition::Matches(etag) => format!("If-Match: {etag}"),
        };
        let body_text = String::from_utf8_lossy(body);
        let url = self.url(object);
        let answer = self.call(
            &[
                "-X",
                "PUT",
                "-H",
                "Content-Type: application/json",
                "-H",
                &condition,
                "--data-binary",
                &body_text,
                &url,
            ],
            body,
        )?;
        match answer.status {
            200 => Ok(Put::Written(
                answer
                    .header("etag")
                    .ok_or_else(|| answer.unexpected())?
                    .to_string(),
            )),
            // 404: If-Match on an object that's gone.
            409 | 412 | 404 => Ok(Put::Conflict),
            _ => Err(answer.unexpected()),
        }
    }
}

/// An HTTP answer as curl's `-D -` prints it: headers, a blank line, the body.
#[derive(Debug)]
struct Answer {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Answer {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    fn now(&self) -> Result<i64, LockError> {
        self.header("date")
            .and_then(http_date)
            .ok_or_else(|| self.unexpected())
    }

    /// The error for any answer that isn't one the store expects, with S3's
    /// error code (`<Code>…</Code>`) when it gave one.
    fn unexpected(&self) -> LockError {
        let text = String::from_utf8_lossy(&self.body);
        let code = text
            .split_once("<Code>")
            .and_then(|(_, rest)| rest.split_once("</Code>"))
            .map_or_else(|| "no error code".to_string(), |(c, _)| c.to_string());
        match self.status {
            403 => LockError::Denied(code),
            status => LockError::Store { status, code },
        }
    }
}

fn parse_answer(raw: &[u8]) -> Result<Answer, LockError> {
    let garbled = || LockError::Unreachable("the answer wasn't HTTP".to_string());
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(garbled)?;
    let head = String::from_utf8_lossy(&raw[..split]);
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .ok_or_else(garbled)?;
    let headers = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(n, v)| (n.trim().to_string(), v.trim().to_string()))
        .collect();
    Ok(Answer {
        status,
        headers,
        body: raw[split + 4..].to_vec(),
    })
}

/// Seconds since 1970 for an HTTP date (`Fri, 20 Nov 2026 14:02:00 GMT`).
fn http_date(text: &str) -> Option<i64> {
    let parts: Vec<&str> = text.split_whitespace().collect();
    let [_, day, month, year, time, "GMT"] = parts.as_slice() else {
        return None;
    };
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let month = MONTHS.iter().position(|m| m == month)? + 1;
    let day: u32 = day.parse().ok()?;
    crate::runs::iso_seconds(&format!("{year}-{month:02}-{day:02}T{time}Z"))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    fn settings() -> S3Settings {
        S3Settings {
            bucket: "team-locks".into(),
            region: "eu-west-2".into(),
            endpoint: String::new(),
            access_key: "AKIAEXAMPLE".into(),
            secret: "very-secret-value".into(),
        }
    }

    #[test]
    fn reads_http_dates() {
        assert_eq!(
            http_date("Fri, 20 Nov 2026 14:02:00 GMT"),
            crate::runs::iso_seconds("2026-11-20T14:02:00Z")
        );
        assert_eq!(http_date("Thu, 01 Jan 1970 00:00:10 GMT"), Some(10));
        assert_eq!(http_date("20 Nov 2026"), None);
        assert_eq!(http_date("Fri, 20 Foo 2026 14:02:00 GMT"), None);
    }

    #[test]
    fn parses_curl_answers() {
        let raw = b"HTTP/1.1 412 Precondition Failed\r\nDate: Fri, 20 Nov 2026 14:02:00 GMT\r\nETag: \"abc\"\r\n\r\n<Error><Code>PreconditionFailed</Code></Error>";
        let answer = parse_answer(raw).unwrap();
        assert_eq!(answer.status, 412);
        assert_eq!(answer.header("etag"), Some("\"abc\""));
        assert!(answer.now().is_ok());
        assert_eq!(
            answer.unexpected(),
            LockError::Store {
                status: 412,
                code: "PreconditionFailed".into()
            }
        );
        let denied = parse_answer(b"HTTP/2 403\r\ndate: x\r\n\r\n<Code>AccessDenied</Code>")
            .unwrap()
            .unexpected();
        assert_eq!(denied, LockError::Denied("AccessDenied".into()));
        assert!(parse_answer(b"nonsense").is_err());
    }

    #[test]
    fn refuses_bad_settings() {
        let curl = PathBuf::from("curl");
        let mut s = settings();
        s.endpoint = "http://minio.local".into();
        assert!(S3Bucket::new(s, curl.clone()).is_err());
        let mut s = settings();
        s.bucket = "Team Locks".into();
        assert!(S3Bucket::new(s, curl.clone()).is_err());
        let mut s = settings();
        s.secret = "a\nurl = evil".into();
        assert!(S3Bucket::new(s, curl.clone()).is_err());
        let mut s = settings();
        s.endpoint = "https://r2.example.com/".into();
        let bucket = S3Bucket::new(s, curl).unwrap();
        assert_eq!(
            bucket.url("locks/x.json"),
            "https://r2.example.com/team-locks/locks/x.json"
        );
    }

    /// A stand-in curl that records its argv and stdin, and answers from a file.
    fn fake_curl(dir: &std::path::Path, answer: &str) -> PathBuf {
        fs::write(dir.join("answer"), answer).unwrap();
        let script = dir.join("curl");
        fs::write(
            &script,
            format!(
                "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{d}/argv'\ncat > '{d}/stdin'\ncat '{d}/answer'\n",
                d = dir.display()
            ),
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        script
    }

    #[test]
    fn the_secret_goes_on_stdin_and_conditions_in_headers() {
        let tmp = tempfile::tempdir().unwrap();
        let curl = fake_curl(
            tmp.path(),
            "HTTP/1.1 200 OK\r\nDate: Fri, 20 Nov 2026 14:02:00 GMT\r\nETag: \"e2\"\r\n\r\n",
        );
        let bucket = S3Bucket::new(settings(), curl).unwrap();
        let put = bucket
            .put(
                "locks/abc.json",
                b"{}",
                &Condition::Matches("\"e1\"".into()),
            )
            .unwrap();
        assert_eq!(put, Put::Written("\"e2\"".into()));

        let argv = fs::read_to_string(tmp.path().join("argv")).unwrap();
        let stdin = fs::read_to_string(tmp.path().join("stdin")).unwrap();
        assert!(!argv.contains("very-secret-value"));
        assert!(!argv.contains("AKIAEXAMPLE"));
        assert!(stdin.contains("user = \"AKIAEXAMPLE:very-secret-value\""));
        assert!(stdin.contains("aws-sigv4 = \"aws:amz:eu-west-2:s3\""));
        assert!(argv.contains("If-Match: \"e1\""));
        assert!(argv.contains(&format!("x-amz-content-sha256: {}", sha256::hex(b"{}"))));
        assert!(argv.contains("https://team-locks.s3.eu-west-2.amazonaws.com/locks/abc.json"));
    }

    #[test]
    fn a_lost_condition_is_a_conflict_and_a_missing_lock_is_none() {
        let tmp = tempfile::tempdir().unwrap();
        let curl = fake_curl(
            tmp.path(),
            "HTTP/1.1 412 Precondition Failed\r\nDate: Fri, 20 Nov 2026 14:02:00 GMT\r\n\r\n",
        );
        let bucket = S3Bucket::new(settings(), curl).unwrap();
        assert_eq!(
            bucket
                .put("locks/a.json", b"{}", &Condition::Absent)
                .unwrap(),
            Put::Conflict
        );
        let argv = fs::read_to_string(tmp.path().join("argv")).unwrap();
        assert!(argv.contains("If-None-Match: *"));

        fs::write(
            tmp.path().join("answer"),
            "HTTP/1.1 404 Not Found\r\nDate: Fri, 20 Nov 2026 14:02:00 GMT\r\n\r\n<Code>NoSuchKey</Code>",
        )
        .unwrap();
        let got = bucket.get("locks/a.json").unwrap();
        assert_eq!(got.object, None);
        assert_eq!(got.now, http_date("Fri, 20 Nov 2026 14:02:00 GMT").unwrap());
    }
}
