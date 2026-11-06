//! DevSpace's own sandbox, for harnesses without one (pi): a macOS sandbox
//! profile (`sandbox-exec`) that a harness's shell commands run inside. It
//! refuses reading the deny list and the home folder's login folders,
//! writing anywhere but the agent's own folders (and the system's temporary
//! ones), any outbound network connection, and the keychain.
//!
//! Unlike Claude Code's sandbox it can't allow some hosts and not others:
//! `sandbox-exec` filters by address, not name, so commands get no network
//! at all. The harness itself (which talks to the model) runs outside it.

use std::path::{Path, PathBuf};

/// The `sandbox-exec` binary, part of macOS.
pub const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";

/// Login folders under the home folder no command may read.
const HOME_SECRETS: &[&str] = &[
    ".ssh",
    ".aws",
    ".gnupg",
    ".config/gh",
    ".claude",
    ".pi/agent/auth.json",
    ".docker",
    ".kube",
    ".netrc",
    "Library/Keychains",
];

/// A string quoted for a sandbox profile.
fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Whether a deny entry is a glob (`clients/*.env`).
pub fn is_glob(p: &str) -> bool {
    p.contains(['*', '?', '['])
}

/// The folder a deny entry starts from: everything before its first glob.
pub fn literal_dir(p: &str) -> &str {
    match p.find(['*', '?', '[']) {
        Some(i) => p[..i].rfind('/').map_or("/", |j| &p[..j.max(1)]),
        None => p,
    }
}

/// A deny entry as an anchored regex for it and anything under it, with
/// `**` any folders, `*` and `?` within one name.
pub fn path_regex(p: &str) -> String {
    let mut re = String::from("^");
    let mut chars = p.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '*' if chars.peek() == Some(&'*') => {
                chars.next();
                re.push_str(".*");
            }
            '*' => re.push_str("[^/]*"),
            '?' => re.push_str("[^/]"),
            '"' => re.push('.'),
            c if "\\.+()[]{}|^$".contains(c) => {
                re.push('\\');
                re.push(c);
            }
            c => re.push(c),
        }
    }
    re.push_str("(/.*)?$");
    re
}

/// The real path, so `/var/…` and `/private/var/…` match as the kernel sees them.
fn real(p: &Path) -> String {
    std::fs::canonicalize(p)
        .unwrap_or_else(|_| p.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

/// The profile: `deny` (files and folders) unreadable, along with the home
/// folder's login folders; writes only into `writable`; no outbound
/// network; no keychain.
pub fn profile(deny: &[String], writable: &[PathBuf], home: &Path) -> String {
    let mut unreadable: Vec<String> = deny.to_vec();
    unreadable.extend(
        HOME_SECRETS
            .iter()
            .map(|s| home.join(s).to_string_lossy().into_owned()),
    );
    let rule = |p: &str| {
        if is_glob(p) {
            let dir = literal_dir(p);
            let real_dir = real(Path::new(dir));
            return format!(
                "(regex #\"{}\")",
                path_regex(&format!("{real_dir}{}", &p[dir.len()..]))
            );
        }
        let path = Path::new(p);
        let r = real(path);
        if path.is_file() {
            format!("(literal {})", quote(&r))
        } else {
            format!("(subpath {})", quote(&r))
        }
    };
    let deny_read = unreadable
        .iter()
        .map(|p| rule(p))
        .collect::<Vec<_>>()
        .join("\n    ");
    let mut write_ok: Vec<String> = writable
        .iter()
        .map(|p| format!("(subpath {})", quote(&real(p))))
        .collect();
    write_ok.extend(
        ["/private/tmp", "/private/var/folders", "/dev"]
            .iter()
            .map(|p| format!("(subpath {})", quote(p))),
    );
    format!(
        r#"(version 1)
(allow default)
(deny file-read*
    {deny_read})
(deny file-write*
    (require-not (require-any
        {})))
(deny network-outbound (remote ip))
(deny mach-lookup (global-name "com.apple.SecurityServer") (global-name "com.apple.securityd"))
"#,
        write_ok.join("\n        ")
    )
}

/// `command` wrapped to run inside the profile at `profile_file` (the pi
/// extension does the same in TypeScript).
#[cfg(test)]
pub fn wrap(command: &str, profile_file: &Path) -> String {
    let q = |s: &str| format!("'{}'", s.replace('\'', r"'\''"));
    format!(
        "{SANDBOX_EXEC} -f {} /bin/bash -c {}",
        q(&profile_file.to_string_lossy()),
        q(command)
    )
}

/// [`wrap`] with every secret-looking name among `names` (the variables pi
/// has) taken out of the command's environment, as the pi extension does.
#[cfg(test)]
pub fn wrap_scrubbed<'a>(
    command: &str,
    profile_file: &Path,
    names: impl IntoIterator<Item = &'a str>,
) -> String {
    let mut unset: Vec<&str> = super::pi::ALWAYS_UNSET.to_vec();
    for n in names {
        if crate::runs::redact::is_secret_key(n) && !unset.contains(&n) {
            unset.push(n);
        }
    }
    let flags: Vec<String> = unset.iter().map(|n| format!("-u {n}")).collect();
    format!(
        "/usr/bin/env {} {}",
        flags.join(" "),
        wrap(command, profile_file)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::process::Command;

    fn run(profile_file: &Path, command: &str) -> (bool, String) {
        let o = Command::new("/bin/bash")
            .arg("-c")
            .arg(wrap(command, profile_file))
            .output()
            .unwrap();
        (
            o.status.success(),
            format!(
                "{}{}",
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            ),
        )
    }

    /// Runs real commands inside a real profile.
    #[test]
    fn refuses_secrets_writes_outside_and_the_network() {
        let tmp = tempfile::tempdir().unwrap();
        // Outside the temporary folders the profile always allows.
        let base = std::env::current_dir().unwrap().join("target/sandbox-test");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let work = base.join("worktree");
        let elsewhere = base.join("elsewhere");
        let secrets = base.join("clients");
        fs::create_dir_all(&work).unwrap();
        fs::create_dir_all(&elsewhere).unwrap();
        fs::create_dir_all(&secrets).unwrap();
        fs::write(secrets.join("acme.env"), "TOKEN=x").unwrap();
        fs::write(work.join("a.ts"), "code").unwrap();
        let home = tmp.path().join("home");
        fs::create_dir_all(home.join(".ssh")).unwrap();
        fs::write(home.join(".ssh/id_rsa"), "key").unwrap();

        let p = profile(
            &[secrets.join("*.env").to_string_lossy().into_owned()],
            std::slice::from_ref(&work),
            &home,
        );
        let file = base.join("profile.sb");
        fs::write(&file, &p).unwrap();

        assert!(run(&file, &format!("cat {}", work.join("a.ts").display())).0);
        assert!(
            !run(
                &file,
                &format!("cat {}", secrets.join("acme.env").display())
            )
            .0
        );
        assert!(
            !run(
                &file,
                &format!("cat {}", home.join(".ssh/id_rsa").display())
            )
            .0
        );
        fs::write(secrets.join("notes.txt"), "fine").unwrap();
        assert!(
            run(
                &file,
                &format!("cat {}", secrets.join("notes.txt").display())
            )
            .0
        );
        assert!(
            run(
                &file,
                &format!("echo ok > {}", work.join("b.txt").display())
            )
            .0
        );
        assert!(
            !run(
                &file,
                &format!("echo no > {}", elsewhere.join("c.txt").display())
            )
            .0
        );
        assert!(!elsewhere.join("c.txt").exists());
        // No outbound connections at all: refused, not just unanswered.
        let (ok, out) = run(&file, "exec 3<>/dev/tcp/127.0.0.1/9");
        assert!(!ok);
        assert!(out.contains("not permitted"), "{out}");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn quotes_commands_and_paths() {
        let w = wrap("echo 'hi'; ls", Path::new("/tmp/a b.sb"));
        assert_eq!(
            w,
            r"/usr/bin/sandbox-exec -f '/tmp/a b.sb' /bin/bash -c 'echo '\''hi'\''; ls'"
        );
        assert!(profile(&["/x\"y".into()], &[], Path::new("/h")).contains(r#"/x\"y"#));
    }

    #[test]
    fn turns_globs_into_regexes() {
        assert_eq!(path_regex("/a/c.d/*.env"), r"^/a/c\.d/[^/]*\.env(/.*)?$");
        assert_eq!(path_regex("/a/**/x?"), r"^/a/.*/x[^/](/.*)?$");
        assert_eq!(literal_dir("/a/clients/*.env"), "/a/clients");
        assert_eq!(literal_dir("/a/b"), "/a/b");
        assert!(is_glob("/a/*.env") && !is_glob("/a/b.env"));
    }
}
