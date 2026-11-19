//! The agent's git worktrees, read only: git runs with optional locks off, so
//! even `status` doesn't refresh the index, and nothing is ever written there
//! (`--no-optional-locks` and `GIT_OPTIONAL_LOCKS=0`).
//!
//! Each worktree shows its branch or detached commit, the commits ahead of its
//! base (`origin/HEAD`, else `origin/main`, `origin/master`, `origin/develop`),
//! its uncommitted files, and the diff from the merge base to the files as they
//! are now.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Serialize;
use specta::Type;

use super::{OutputError, is_private, private_dirs, ticket_key};
use crate::manifest::scan::Project;
use crate::manifest::types::Manifest;

/// The diff view stops after this much.
const MAX_DIFF: usize = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Worktree {
    /// The folder relative to the project's root, e.g. `worktrees/x-DE-3215-pr3610`.
    pub id: String,
    pub name: String,
    pub ticket: Option<String>,
    /// The branch, or `None` when the worktree is on a detached commit.
    pub branch: Option<String>,
    /// The short commit it's on.
    pub head: Option<String>,
    /// What it's compared with, e.g. `origin/staging`.
    pub base: Option<String>,
    /// Commits on it that aren't on `base`.
    pub ahead: Option<u32>,
    /// Files changed and not committed, untracked ones included.
    pub uncommitted: u32,
    /// Seconds since 1970, from the folder.
    pub modified: u32,
    /// Why git couldn't read it, if it couldn't.
    pub error: Option<String>,
}

pub fn list(
    project: &Project,
    manifest: &Manifest,
    env: &BTreeMap<String, String>,
) -> Vec<Worktree> {
    let Some((dir, prefix, suffix)) = manifest
        .worktrees
        .as_deref()
        .and_then(crate::config::client_pattern)
    else {
        return Vec::new();
    };
    let root = Path::new(&project.dir);
    let folder = root.join(&dir);
    if dir.split('/').any(|p| p == "..") || is_private(&folder, &private_dirs(root, manifest)) {
        return Vec::new();
    }
    let found: Vec<(PathBuf, String, u32)> = fs::read_dir(&folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            name.strip_prefix(&prefix)?.strip_suffix(&suffix)?;
            let modified = e.metadata().map(|m| m.mtime()).unwrap_or(0);
            Some((e.path(), name, u32::try_from(modified).unwrap_or(0)))
        })
        .collect();
    // A few git calls each; read them side by side.
    let mut out: Vec<Worktree> = std::thread::scope(|scope| {
        let handles: Vec<_> = found
            .into_iter()
            .map(|(path, name, modified)| {
                let id = format!("{dir}/{name}").trim_start_matches('/').to_string();
                scope.spawn(move || read(&path, id, name, modified, env))
            })
            .collect();
        handles.into_iter().filter_map(|h| h.join().ok()).collect()
    });
    out.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.id.cmp(&b.id)));
    out
}

fn read(
    path: &Path,
    id: String,
    name: String,
    modified: u32,
    env: &BTreeMap<String, String>,
) -> Worktree {
    let git = Git { dir: path, env };
    let mut tree = Worktree {
        ticket: ticket_key(&name),
        id,
        name,
        branch: None,
        head: None,
        base: None,
        ahead: None,
        uncommitted: 0,
        modified,
        error: None,
    };
    // Without its own `.git`, git would answer for whatever repo the folder is in.
    if !path.join(".git").exists() {
        tree.error = Some("Not a git worktree".into());
        return tree;
    }
    match git.run(&["rev-parse", "--short", "HEAD"]) {
        Ok(head) => tree.head = Some(head),
        Err(e) => {
            tree.error = Some(e);
            return tree;
        }
    }
    tree.branch = git
        .run(&["symbolic-ref", "--quiet", "--short", "HEAD"])
        .ok();
    tree.base = git.base();
    if let Some(base) = &tree.base {
        tree.ahead = git
            .run(&["rev-list", "--count", &format!("{base}..HEAD")])
            .ok()
            .and_then(|n| n.parse().ok());
    }
    tree.uncommitted = git
        .run(&["status", "--porcelain"])
        .map(|s| s.lines().count() as u32)
        .unwrap_or(0);
    tree
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeDiff {
    pub base: Option<String>,
    /// Per file: lines added and removed (`None` for binary files).
    pub files: Vec<DiffStat>,
    /// The unified diff from where it left `base` to the files as they are now.
    pub diff: String,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DiffStat {
    pub path: String,
    pub added: Option<u32>,
    pub removed: Option<u32>,
}

pub fn diff(
    project: &Project,
    manifest: &Manifest,
    id: &str,
    env: &BTreeMap<String, String>,
) -> Result<WorktreeDiff, OutputError> {
    // Only a worktree the list shows.
    let tree = list(project, manifest, env)
        .into_iter()
        .find(|t| t.id == id)
        .ok_or_else(|| OutputError::NotFound(id.to_string()))?;
    let path = PathBuf::from(&project.dir).join(&tree.id);
    let git = Git { dir: &path, env };
    let Some(base) = tree.base.clone() else {
        return Ok(WorktreeDiff {
            base: None,
            files: Vec::new(),
            diff: String::new(),
            truncated: false,
        });
    };
    let from = git
        .run(&["merge-base", &base, "HEAD"])
        .unwrap_or_else(|_| base.clone());
    let files = git
        .run(&["diff", "--numstat", "--no-renames", &from])
        .unwrap_or_default()
        .lines()
        .filter_map(|line| {
            let mut parts = line.splitn(3, '\t');
            let added = parts.next()?.parse().ok();
            let removed = parts.next()?.parse().ok();
            Some(DiffStat {
                path: parts.next()?.to_string(),
                added,
                removed,
            })
        })
        .collect();
    let mut diff = git
        .run_raw(&["diff", "--no-color", "--no-ext-diff", "--no-renames", &from])
        .map_err(|e| OutputError::Io(std::io::Error::other(e)))?;
    let truncated = diff.len() > MAX_DIFF;
    if truncated {
        let mut end = MAX_DIFF;
        while !diff.is_char_boundary(end) {
            end -= 1;
        }
        diff.truncate(end);
    }
    Ok(WorktreeDiff {
        base: Some(base),
        files,
        diff,
        truncated,
    })
}

struct Git<'a> {
    dir: &'a Path,
    env: &'a BTreeMap<String, String>,
}

impl Git<'_> {
    /// Trimmed stdout, or git's error.
    fn run(&self, args: &[&str]) -> Result<String, String> {
        self.run_raw(args).map(|s| s.trim().to_string())
    }

    fn run_raw(&self, args: &[&str]) -> Result<String, String> {
        let out = Command::new("git")
            .arg("--no-optional-locks")
            .arg("-C")
            .arg(self.dir)
            .args(args)
            .env_clear()
            .envs(self.env)
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(std::process::Stdio::null())
            .output()
            .map_err(|e| format!("Couldn't run git: {e}"))?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        } else {
            Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
        }
    }

    /// `origin/HEAD` (the remote's default branch), else the first of
    /// `origin/main`, `origin/master` and `origin/develop` that exists.
    fn base(&self) -> Option<String> {
        if let Ok(head) = self.run(&["rev-parse", "--abbrev-ref", "origin/HEAD"])
            && head != "origin/HEAD"
        {
            return Some(head);
        }
        ["origin/main", "origin/master", "origin/develop"]
            .into_iter()
            .find(|b| self.run(&["rev-parse", "--verify", "--quiet", b]).is_ok())
            .map(String::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outputs::tests::project;

    fn git(dir: &Path, args: &[&str]) {
        let ok = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .env("GIT_AUTHOR_NAME", "T")
            .env("GIT_AUTHOR_EMAIL", "t@example.com")
            .env("GIT_COMMITTER_NAME", "T")
            .env("GIT_COMMITTER_EMAIL", "t@example.com")
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "git {args:?}");
    }

    #[test]
    fn reads_branch_commits_ahead_and_the_diff() {
        let dir = tempfile::tempdir().unwrap();
        let origin = dir.path().join("origin");
        fs::create_dir(&origin).unwrap();
        git(&origin, &["init", "-q", "-b", "main"]);
        fs::write(origin.join("a.txt"), "one\n").unwrap();
        git(&origin, &["add", "."]);
        git(&origin, &["commit", "-q", "-m", "base"]);

        let root = dir.path().join("agent");
        let tree = root.join("worktrees/repo-DE-7");
        fs::create_dir_all(root.join("worktrees")).unwrap();
        git(
            dir.path(),
            &[
                "clone",
                "-q",
                origin.to_str().unwrap(),
                tree.to_str().unwrap(),
            ],
        );
        git(&tree, &["checkout", "-q", "-b", "fix/DE-7"]);
        fs::write(tree.join("a.txt"), "one\ntwo\n").unwrap();
        git(&tree, &["commit", "-q", "-am", "two"]);
        fs::write(tree.join("b.txt"), "new\n").unwrap();
        fs::create_dir_all(root.join("worktrees/not-a-repo")).unwrap();

        let (p, m) = project(
            &root,
            serde_json::json!({ "id": "p", "name": "P", "tools": [], "worktrees": "worktrees/*" }),
        );
        let env: BTreeMap<String, String> = std::env::vars().collect();
        let index = fs::read(tree.join(".git/index")).unwrap();

        let trees = list(&p, &m, &env);
        let t = trees.iter().find(|t| t.name == "repo-DE-7").unwrap();
        assert_eq!(t.branch.as_deref(), Some("fix/DE-7"));
        assert_eq!(t.base.as_deref(), Some("origin/main"));
        assert_eq!(t.ahead, Some(1));
        assert_eq!(t.uncommitted, 1);
        assert_eq!(t.ticket.as_deref(), Some("DE-7"));
        let broken = trees.iter().find(|t| t.name == "not-a-repo").unwrap();
        assert!(broken.error.is_some() && broken.head.is_none());

        let d = diff(&p, &m, "worktrees/repo-DE-7", &env).unwrap();
        assert_eq!(
            d.files,
            [DiffStat {
                path: "a.txt".into(),
                added: Some(1),
                removed: Some(0)
            }]
        );
        assert!(d.diff.contains("+two"));
        assert!(matches!(
            diff(&p, &m, "worktrees/../origin", &env),
            Err(OutputError::NotFound(_))
        ));
        // Reading it left the index alone.
        assert_eq!(fs::read(tree.join(".git/index")).unwrap(), index);
    }
}
