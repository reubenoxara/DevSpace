//! The user's login-shell environment. GUI apps and launchd jobs on macOS don't
//! get the `PATH` a terminal has, so `node`, `gh`, `jq` and `claude` wouldn't be
//! found. We run the login shell once, read its environment and use it for every run.
//!
//! The environment is kept in memory and handed to runners as their process
//! environment; it is never written to disk, since shells often export tokens.
//! It's read once in the background at start-up, with a 5 second timeout. If
//! that fails, runs use DevSpace's own environment and Settings shows why.
//! Schedules' plists get the same `PATH` (`schedule::launchd`).

use std::collections::BTreeMap;
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use specta::Type;

const MARKER: &str = "__DEVSPACE_ENV_START__";
const TIMEOUT: Duration = Duration::from_secs(5);

/// Variables that describe the shell session itself, not the user's setup.
const DROP: &[&str] = &[
    "_",
    "SHLVL",
    "PWD",
    "OLDPWD",
    "TERM_SESSION_ID",
    "TERM_PROGRAM",
    "TERM_PROGRAM_VERSION",
];

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ShellEnvStatus {
    pub shell: String,
    /// `PATH` as the runs will see it.
    pub path: Option<String>,
    /// Why the shell couldn't be read; runs then use DevSpace's own environment.
    pub error: Option<String>,
}

#[derive(Default)]
pub struct ShellEnv(Mutex<Option<Resolved>>);

#[derive(Clone)]
struct Resolved {
    shell: String,
    env: Result<BTreeMap<String, String>, String>,
}

impl ShellEnv {
    /// The environment for runs, resolving it on first use.
    pub fn get(&self) -> BTreeMap<String, String> {
        let resolved = self.resolved(false);
        resolved.env.unwrap_or_else(|_| std::env::vars().collect())
    }

    pub fn status(&self, refresh: bool) -> ShellEnvStatus {
        let resolved = self.resolved(refresh);
        match resolved.env {
            Ok(env) => ShellEnvStatus {
                shell: resolved.shell,
                path: env.get("PATH").cloned(),
                error: None,
            },
            Err(error) => ShellEnvStatus {
                shell: resolved.shell,
                path: std::env::var("PATH").ok(),
                error: Some(error),
            },
        }
    }

    fn resolved(&self, refresh: bool) -> Resolved {
        let mut slot = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if refresh || slot.is_none() {
            let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
            let env = read_login_env(&shell, TIMEOUT);
            *slot = Some(Resolved { shell, env });
        }
        slot.clone().expect("just filled")
    }
}

/// Runs `$SHELL -l -i -c` and reads `env -0` after a marker, so anything the
/// shell prints on start-up (banners, prompts) is ignored.
fn read_login_env(shell: &str, timeout: Duration) -> Result<BTreeMap<String, String>, String> {
    let mut child = Command::new(shell)
        .args(["-l", "-i", "-c", &format!("printf '{MARKER}'; env -0")])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Couldn't start {shell}: {e}"))?;

    let mut stdout = child.stdout.take().expect("piped");
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        let _ = stdout.read_to_end(&mut out);
        out
    });

    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed() > timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "{shell} took more than {}s to start. Check your shell start-up files.",
                    timeout.as_secs()
                ));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => return Err(format!("Couldn't wait for {shell}: {e}")),
        }
    }
    let out = reader
        .join()
        .map_err(|_| "Couldn't read the shell's output".to_string())?;
    parse_env(&out).ok_or_else(|| format!("{shell} didn't print its environment"))
}

fn parse_env(out: &[u8]) -> Option<BTreeMap<String, String>> {
    let text = String::from_utf8_lossy(out);
    let (_, after) = text.split_once(MARKER)?;
    let env: BTreeMap<String, String> = after
        .split('\0')
        .filter_map(|entry| entry.split_once('='))
        .filter(|(k, _)| !k.is_empty() && !k.contains('\n') && !DROP.contains(k))
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    env.contains_key("PATH").then_some(env)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_env_after_the_marker() {
        let out = format!(
            "Welcome!\n{MARKER}PATH=/opt/homebrew/bin:/usr/bin\0MULTI=a\nb\0SHLVL=2\0EMPTY=\0"
        );
        let env = parse_env(out.as_bytes()).unwrap();
        assert_eq!(env["PATH"], "/opt/homebrew/bin:/usr/bin");
        assert_eq!(env["MULTI"], "a\nb");
        assert_eq!(env["EMPTY"], "");
        assert!(!env.contains_key("SHLVL"));
    }

    #[test]
    fn needs_the_marker_and_a_path() {
        assert!(parse_env(b"PATH=/usr/bin\0").is_none());
        assert!(parse_env(format!("{MARKER}HOME=/Users/x\0").as_bytes()).is_none());
    }

    #[test]
    fn reads_a_real_shell() {
        let env = read_login_env("/bin/sh", TIMEOUT).unwrap();
        assert!(env.contains_key("PATH"));
    }

    #[test]
    fn times_out_a_slow_shell() {
        let dir = tempfile::tempdir().unwrap();
        let slow = dir.path().join("slow.sh");
        std::fs::write(&slow, "#!/bin/sh\nsleep 5\n").unwrap();
        std::fs::set_permissions(&slow, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();

        let err = read_login_env(slow.to_str().unwrap(), Duration::from_millis(200)).unwrap_err();
        assert!(err.contains("took more than"), "{err}");
    }
}
