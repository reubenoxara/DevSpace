//! Agent mode: `DevSpace __agent <id> --manifest <path> --client <name>
//! [--target <KEY>]`, started as an ordinary run, so its output is the run's
//! terminal (secrets masked by the run's runner).
//!
//! It carries every guardrail, none optional:
//!
//! - The ticket and its images are fetched here, with the client's Jira token
//!   passed to curl on stdin (never in argv, a log or the agent's reach), and
//!   saved for the agent to read.
//! - The agent works in a worktree in DevSpace's data folder: detached at the
//!   default branch (read-only agents, whose edits there are refused), on its
//!   own branch for the ticket, or at a pull request's head (`pull.rs`):
//!   detached for a review, on its own branch for a fix. Nothing is ever
//!   pushed.
//! - Claude Code runs with a settings file per run: attribution off, and the
//!   sandbox on with no way around it, unable to read the tools' `.env` files,
//!   `settings.json` or Claude logins, writing only to its worktree and the
//!   npm cache, reaching only the package registries (none for read-only
//!   agents).
//! - No MCP servers or claude.ai connectors but DevSpace's own read-only
//!   connectors (`connect.rs`), and only the reads ticked on the agent; no
//!   web, wakeup or cron tools; the agent's tools only, and its max turns.
//! - A lock per agent and ticket, so two runs never share a worktree.
//! - The session is logged as `stream-json` (the Agent view reads it), and the
//!   report is checked for its fields and for Claude/AI mentions.
//! - With `onlyNamedSubagents`, the agent hands work only to its own named
//!   sub-agents and its plugins': Claude Code's built-in ones are denied by
//!   name ([`BUILTIN_AGENTS`]), since an allow list can't narrow the Agent tool.
//! - git reads that name the worktree (`git -C <worktree> log`) are allowed by
//!   that run's exact worktree path ([`worktree_git_rules`]); plugin scripts
//!   the agent ticks by their exact path with their interpreter
//!   (`Bash(node <path>:*)`).
//! - A runner agent's `harness` is Claude Code (the default) or pi (`pi.rs`).
//!
//! What the user gives before a run (the agent's `inputs`: notes, a choice, a
//! file) reaches it as `inputs.json` in a folder of the run's own under its
//! `out/inputs/`, with copies of the files given ([`prepare_inputs`]); a file
//! that looks like a login or a key is refused.
//!
//! The run's folder (`DEVSPACE_RUN_DIR`, [`RUN_DIR_ENV`]) keeps what the run
//! page shows, each written only into a folder the runner made:
//!
//! - `report.md`, a copy of the report, so the page shows this run's report
//!   even after a later run replaces it.
//! - `refusals.json`, every refusal in the session log, its sub-agents' too,
//!   with which made each, so the Refused tab's count matches the session's;
//!   Allow (`allow.rs`) reads it.
//! - `reads.json` (`reads.rs`), `session.json` (the session id and cost, so a
//!   pipeline step can resume it) and `version.txt` (`versions.rs`).
//! - `fields.json`, for later pipeline steps ([`RUN_FIELDS`]): a ticket run's
//!   worktree, branch, repository and ticket link, and the PR description
//!   file the agent wrote beside its report (`prFile`); a PR fix's worktree,
//!   branch, repository, `pr` and `key`. Never a secret.
//!
//! A run that resumes its session (`DEVSPACE_RESUME_SESSION` and
//! `DEVSPACE_RESUME_MESSAGE`, set by a pipeline's Request changes) keeps the
//! worktree and the commits on it. A fresh run on a ticket starts again from
//! origin, keeping an earlier run's commits on a `-kept-` branch of their own.

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::Instant;

use regex::Regex;
use serde_json::{Value, json};

use super::{AgentDef, Found, Permissions, Service, Workspace, find};
use crate::manifest::scan::load_project;
use crate::manifest::types::Manifest;

/// Exit status when another run holds the lock (EX_TEMPFAIL), as the
/// hand-written agents use.
pub const LOCKED: i32 = 75;

/// Package registries a read-write agent's commands may reach.
const REGISTRIES: &[&str] = &["registry.npmjs.org", "registry.yarnpkg.com"];

pub(crate) const READ_ONLY_TOOLS: &[&str] = &[
    "Read",
    "Glob",
    "Grep",
    "Write",
    "Skill",
    "Agent",
    "Bash(git log:*)",
    "Bash(git show:*)",
    "Bash(git diff:*)",
    "Bash(git blame:*)",
    "Bash(git status:*)",
    "Bash(git grep:*)",
    "Bash(git ls-files:*)",
    "Bash(git --no-pager log:*)",
    "Bash(git --no-pager show:*)",
    "Bash(git --no-pager diff:*)",
    "Bash(ls:*)",
    "Bash(find:*)",
];

pub(super) const EDIT_TOOLS: &[&str] = &[
    "Edit",
    "Bash(npm:*)",
    "Bash(npx:*)",
    "Bash(node:*)",
    "Bash(git add:*)",
    "Bash(git commit:*)",
    "Bash(git restore:*)",
    "Bash(git checkout:*)",
];

/// Never allowed, whatever the agent asks for: deleting or running things
/// through `find`, the web, and timers (a wakeup keeps `claude -p` alive
/// after the work is done).
pub(crate) const DENIED_TOOLS: &[&str] = &[
    "Bash(find * -delete*)",
    "Bash(find * -exec*)",
    "Bash(find * -ok*)",
    "Bash(find * -fprint*)",
    "Bash(find * -fls*)",
    "WebFetch",
    "WebSearch",
    "ScheduleWakeup",
    "CronCreate",
    "CronDelete",
    "CronList",
    "Monitor",
    "RemoteTrigger",
];

/// Claude Code's built-in sub-agents (2.1.311's, as its `init` event lists
/// them), refused when an agent hands work only to named sub-agents. A newer
/// Claude Code may add more: a run says which it offers that aren't here.
pub(super) const BUILTIN_AGENTS: &[&str] = &[
    "general-purpose",
    "Explore",
    "Plan",
    "claude",
    "claude-code-guide",
    "statusline-setup",
    "web-fetch",
];

/// The programs and folders a run uses; tests swap in stand-ins.
pub struct Setup {
    pub claude: PathBuf,
    /// DevSpace's own binary, which serves the connectors (`__connector`).
    pub devspace: PathBuf,
    pub gh: PathBuf,
    pub curl: PathBuf,
    pub git: PathBuf,
    /// Where runner agents' worktrees go, in DevSpace's data folder.
    pub worktrees: PathBuf,
    /// Where downloaded plugins are kept, in DevSpace's data folder.
    pub plugins: PathBuf,
    /// Where agents' versions are kept, in DevSpace's data folder.
    pub versions: PathBuf,
    /// pi, for agents whose harness is pi.
    pub pi: PathBuf,
    /// pi-claude-code's extension, which pi's model requests go through.
    pub pi_claude_code: PathBuf,
    /// Prepare everything but don't start the agent.
    pub dry_run: bool,
    /// Pull request agents: review the whole PR, not just the new commits.
    pub full: bool,
    /// Pull request agents: fold the notes into the existing report.
    pub revise: bool,
    /// The run's folder in DevSpace's data folder, where a copy of the report
    /// is kept for the run page (`RUN_DIR_ENV`, set by the runner).
    pub run_dir: Option<PathBuf>,
    /// A session to resume with a message file: a pipeline step the user
    /// asked to change, with their feedback.
    pub resume: Option<(String, PathBuf)>,
    /// The account, model and effort the run chose for itself.
    pub choice: RunChoice,
}

/// What a run chose for itself (on the Run form, or saved by a schedule or
/// pipeline step), from its `CLAUDE_ACCOUNT`, `CLAUDE_MODEL` and
/// `CLAUDE_EFFORT` inputs; fail-over sets the account too.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunChoice {
    pub account: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
}

impl RunChoice {
    fn from_env() -> Self {
        let get = |k: &str| {
            std::env::var(k)
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        RunChoice {
            account: get(super::ACCOUNT_ENV),
            model: get(super::MODEL_ENV),
            effort: get(super::EFFORT_ENV),
        }
    }
}

/// Where agent mode keeps the run's session id and cost, in the run's folder.
pub const RUN_SESSION: &str = "session.json";

/// The variable the runner sets to the run's folder, for every run. A runner
/// agent keeps a copy of its report there; a script's `report.md` there gives
/// its pipeline step's fields and the run page's Report tab (masked when the
/// run ends, removed if it isn't a plain file: `runs::runner::mask_report`).
/// Only a runner agent's run is trusted for `fields.json`.
pub const RUN_DIR_ENV: &str = "DEVSPACE_RUN_DIR";

/// The copy of the report kept in the run's folder.
pub const RUN_REPORT: &str = "report.md";

/// The calls the run was refused, kept in the run's folder for Allow.
pub const RUN_REFUSALS: &str = "refusals.json";

impl Setup {
    pub(crate) fn from_env() -> Self {
        Setup {
            claude: "claude".into(),
            devspace: std::env::current_exe().unwrap_or_else(|_| "DevSpace".into()),
            gh: "gh".into(),
            curl: "curl".into(),
            git: "git".into(),
            worktrees: crate::paths::home_dir()
                .join("Library/Application Support/DevSpace/worktrees"),
            plugins: crate::paths::home_dir().join("Library/Application Support/DevSpace/plugins"),
            versions: crate::paths::home_dir()
                .join("Library/Application Support/DevSpace/agent-versions"),
            pi: "pi".into(),
            pi_claude_code: super::pi::claude_code_extension(&crate::paths::home_dir()),
            dry_run: flag("DRY_RUN"),
            full: flag(super::FULL_ENV),
            revise: flag(super::REVISE_ENV),
            run_dir: std::env::var_os(RUN_DIR_ENV).map(PathBuf::from),
            resume: match (
                std::env::var(super::RESUME_SESSION_ENV),
                std::env::var_os(super::RESUME_MESSAGE_ENV),
            ) {
                (Ok(s), Some(m)) if !s.is_empty() && !m.is_empty() => Some((s, PathBuf::from(m))),
                _ => None,
            },
            choice: RunChoice::from_env(),
        }
    }
}

/// A boolean env input: set and neither empty nor `0`.
fn flag(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| !v.is_empty() && v != "0")
}

/// Entry point for `DevSpace __agent …`; returns the exit status.
pub fn main(args: &[String]) -> i32 {
    let args = match Args::parse(args) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            return 2;
        }
    };
    match run(&args, &Setup::from_env(), &mut std::io::stdout()) {
        Ok(code) => code,
        Err(e) => {
            println!("\n{e}");
            1
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct Args {
    pub agent: String,
    pub manifest: PathBuf,
    pub client: String,
    pub target: Option<String>,
    /// `--input name=value`, from the agent's inputs.
    pub inputs: BTreeMap<String, String>,
}

impl Args {
    pub fn parse(args: &[String]) -> Result<Args, String> {
        let usage = "usage: DevSpace __agent <id> --manifest <path> --client <name> [--target <KEY>] [--input <name>=<value>]…";
        let mut it = args.iter();
        let agent = it.next().ok_or(usage)?.clone();
        let (mut manifest, mut client, mut target) = (None, None, None);
        let mut inputs = BTreeMap::new();
        while let Some(flag) = it.next() {
            let value = it.next().ok_or(usage)?.clone();
            match flag.as_str() {
                "--manifest" => manifest = Some(PathBuf::from(value)),
                "--client" => client = Some(value),
                "--target" => target = Some(value),
                "--input" => {
                    let (name, v) = value.split_once('=').ok_or(usage)?;
                    inputs.insert(name.to_string(), v.to_string());
                }
                _ => return Err(usage.into()),
            }
        }
        Ok(Args {
            agent,
            manifest: manifest.ok_or(usage)?,
            client: client.ok_or(usage)?,
            target,
            inputs,
        })
    }
}

/// Runs one agent, writing what it does to `out`. `Ok` carries the exit
/// status; `Err` is a reason it couldn't run.
pub fn run(args: &Args, setup: &Setup, out: &mut dyn Write) -> Result<i32, String> {
    let started = Instant::now();
    let project = load_project(&args.manifest, 0);
    let m = project
        .manifest
        .as_ref()
        .ok_or_else(|| format!("The manifest has problems: {}", project.errors.join("; ")))?;
    let root = PathBuf::from(&project.dir);
    let pattern = m
        .agents
        .as_deref()
        .ok_or("This manifest names no agents.")?;
    let (found, _) = find(&root, pattern);
    let agent = found
        .into_iter()
        .find(|a| a.id == args.agent)
        .ok_or_else(|| format!("No agent called `{}`.", args.agent))?;
    let def = &agent.def;

    // The version this run is, kept with the run for Evaluate.
    let version = super::versions::snapshot(&setup.versions, &agent, &root)?;
    if let Some(dir) = &setup.run_dir
        && dir.join("output.log").is_file()
    {
        let _ = crate::envfile::write_atomic(
            &dir.join(super::versions::RUN_VERSION),
            &format!("{version}\n"),
            0o600,
        );
    }

    let client = Client::load(m, &root, &args.client)?;
    let reviews = def.workspace == Workspace::PullRequest;
    // A pull request agent's target is a ticket, a PR or both, worked out
    // once the repository is known.
    let pr_target = match (&args.target, reviews) {
        (Some(t), true) => Some(super::pull::Target::parse(t)?),
        (None, true) => {
            return Err("This agent reviews a pull request: name a ticket or pr<n>.".into());
        }
        (_, false) => None,
    };
    let key = match (&args.target, def.context.ticket && !reviews) {
        (Some(t), true) => Some(ticket_key(t)?),
        (None, true) => return Err("This agent works on a ticket: name one.".into()),
        (_, false) => None,
    };

    let work = agent.dir.join("out");
    for dir in ["logs", "reports", "tickets", "locks", "pulls"] {
        fs::create_dir_all(work.join(dir)).map_err(|e| e.to_string())?;
    }
    fs::set_permissions(&work, fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
    clean_leftovers(&work);

    let say = |out: &mut dyn Write, line: String| {
        let _ = writeln!(out, "{line}");
        let _ = out.flush();
    };
    say(
        out,
        format!(
            "{} (version {version}) for {}{}",
            def.name,
            args.client,
            key.as_deref()
                .or(args.target.as_deref().filter(|_| reviews))
                .map(|k| format!(" on {}", k.trim()))
                .unwrap_or_default()
        ),
    );
    say(out, format!("Client settings: {}", client.source));
    // What the connectors did, for the run page's Reads section.
    let mut run_reads = super::reads::RunReads::default();
    // An agent reads only the services its repo is connected to, so one
    // agent can tick a service for every client: on a repo without it, its
    // reads are skipped with a line. Sigrid's also need the repo's system.
    let mut skip: Vec<(super::Service, String)> = Vec::new();
    for service in super::Service::ALL {
        if !def.connectors.keys().any(|c| c.service() == service) {
            continue;
        }
        let name = super::connectors::service_name(service);
        if !client.allows(service) {
            skip.push((service, format!("{name} isn't connected on this repo.")));
        } else if service == super::Service::Sigrid && !super::sigrid::set_up(&client) {
            skip.push((
                service,
                "Not set up for this repo (no SIGRID_SYSTEM).".into(),
            ));
        }
    }
    let trimmed;
    let def = if skip.is_empty() {
        def
    } else {
        let mut d = def.clone();
        for (service, reason) in skip {
            say(
                out,
                format!(
                    "{}: {reason} Its reads are skipped.",
                    super::connectors::service_name(service)
                ),
            );
            d.connectors.retain(|c, _| c.service() != service);
            run_reads
                .skipped
                .push(super::reads::SkippedService { service, reason });
        }
        trimmed = d;
        &trimmed
    };

    // The repository and its default branch, from the client's REPO_DIR.
    let repo = match (def.workspace, &client.repo_dir) {
        (Workspace::None, _) => None,
        (_, None) => return Err("Set REPO_DIR in the client's settings.".into()),
        (_, Some(dir)) => Some(Repo::open(setup, dir)?),
    };
    let prefix = repo
        .as_ref()
        .map(|r| r.slug.replace('/', "__"))
        .unwrap_or_else(|| args.client.to_lowercase());
    // The pull request it reviews: named, or found by the ticket's key.
    let pick = match (&pr_target, &repo) {
        (Some(t), Some(r)) => Some({
            client.require(Service::Github)?;
            super::pull::pick(
                setup,
                &r.slug,
                t,
                setup.revise,
                &work.join("reports"),
                &prefix,
            )?
        }),
        _ => None,
    };
    let key = pick.as_ref().map(|p| p.key.clone()).or(key);
    let name = match (&key, &pick) {
        (Some(k), Some(p)) => format!("{prefix}-{k}-pr{}", p.number),
        (Some(k), None) => format!("{prefix}-{k}"),
        (None, _) => prefix.clone(),
    };

    let lock = match Lock::take(&work.join("locks").join(&name)) {
        Ok(lock) => lock,
        Err(owner) => {
            say(
                out,
                format!("Another run of this agent is already on {name} ({owner}): not starting."),
            );
            return Ok(LOCKED);
        }
    };

    // A pull request agent's PR, worktree and diffs, and which round this is.
    // An `edit` agent fixes it on a branch of its own.
    let fix_branch = def
        .fixes_pull_request()
        .then(|| format!("agent/{}/{name}", agent.id));
    let pull = match (&pick, &repo) {
        (Some(p), Some(r)) => {
            let wt = setup.worktrees.join(&agent.id).join(&name);
            let resuming = setup.resume.is_some()
                && wt.join(".git").exists()
                && fix_branch
                    .as_deref()
                    .is_some_and(|b| r.current_branch(setup, &wt).as_deref() == Some(b));
            let review = super::pull::Review {
                setup,
                client: &client,
                repo: r,
                number: p.number,
                name: &name,
                work: &work,
                wt: &wt,
                branch: fix_branch.as_deref(),
                resuming,
            };
            let prepared = if setup.revise {
                review.prepare_revise(out)?
            } else {
                review.prepare(out)?
            };
            match prepared {
                Some(files) => Some(files),
                None => {
                    drop(lock);
                    return Ok(0);
                }
            }
        }
        _ => None,
    };

    // What the user told it, checked and kept with the run's other inputs.
    let deny = deny_paths(m, &root);
    let inputs_file = prepare_inputs(
        def,
        &args.inputs,
        &work
            .join("inputs")
            .join(format!("{name}-{}", chrono_stamp())),
        &deny,
    )?;
    if let Some(f) = &inputs_file {
        say(out, format!("Inputs: {}", crate::paths::tilde(f)));
    }

    // The ticket and its images, fetched with the client's token.
    let mut ticket_file = None;
    let mut images_dir = None;
    let mut fetched = Vec::new();
    if let Some(k) = key.as_ref().filter(|_| def.context.ticket) {
        let file = work.join("tickets").join(format!("{k}.json"));
        if pull.as_ref().is_some_and(|p| p.revise) && file.is_file() {
            // Revising: the ticket the review read.
            say(out, format!("Ticket: {k}, as fetched for the review"));
            let dir = work.join("tickets").join(k);
            images_dir = (def.context.images && dir.is_dir()).then_some(dir);
        } else if pick.as_ref().is_some_and(|p| p.no_ticket) {
            // A PR with no ticket: a stand-in, so the skill reads the same
            // file either way.
            super::pull::write_stand_in(
                &file,
                k,
                pull.as_ref().map(|p| p.title.as_str()).unwrap_or_default(),
            )?;
            say(out, format!("No ticket: {k} stands in for one"));
        } else {
            say(out, format!("Fetching {k} from Jira…"));
            client.require(Service::Jira)?;
            client.fetch_ticket(setup, k, &file)?;
            if def.context.images {
                let dir = work.join("tickets").join(k);
                let n = client.fetch_images(setup, &file, &dir, out);
                say(out, format!("  {n} image{}", if n == 1 { "" } else { "s" }));
                images_dir = Some(dir);
            }
            let before = def.before();
            if !before.is_empty() {
                let slug = connector_repo(setup, def, &client, repo.as_ref())?;
                let ticket: Value = fs::read_to_string(&file)
                    .ok()
                    .and_then(|t| serde_json::from_str(&t).ok())
                    .unwrap_or_default();
                let dir = work.join("tickets").join(format!("{k}-context"));
                let _ = fs::remove_dir_all(&dir);
                let live = super::connect::Live {
                    setup,
                    client: &client,
                };
                let reads = super::connect::Connectors::new(before, slug, &live, client.secrets());
                let (got, notes) = reads.fetch_before(&ticket, &dir);
                for n in notes {
                    say(out, format!("  couldn't fetch {n}"));
                    run_reads.before.push(failed_read(&n));
                }
                run_reads.before.extend(got.iter().map(read_ok));
                say(
                    out,
                    format!(
                        "  {} fetched before the run from what the ticket links",
                        got.len()
                    ),
                );
                fetched = got;
            }
        }
        ticket_file = Some(file);
    }

    // Sigrid's Before reads come from the repo itself, with or without a
    // ticket: a pull request's own files, else the whole repo.
    if def
        .before()
        .iter()
        .any(|c| c.service() == super::Service::Sigrid)
    {
        let before: Vec<_> = def
            .before()
            .into_iter()
            .filter(|c| c.service() == super::Service::Sigrid)
            .collect();
        let files = pull.as_ref().map(|p| super::pull::changed_files(&p.pull));
        let live = super::connect::Live {
            setup,
            client: &client,
        };
        let reads = super::connect::Connectors::new(before, None, &live, client.secrets());
        let dir = work.join("tickets").join(format!("{name}-sigrid"));
        let _ = fs::remove_dir_all(&dir);
        let (got, notes) = reads.fetch_before_sigrid(files.as_deref(), &dir);
        for n in notes {
            say(out, format!("  couldn't fetch {n}"));
            run_reads.before.push(failed_read(&n));
        }
        run_reads.before.extend(got.iter().map(read_ok));
        if !got.is_empty() {
            say(
                out,
                format!(
                    "Sigrid: {}",
                    got.iter()
                        .map(|f| f.what.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            );
        }
        fetched.extend(got);
    }

    // Where it works.
    let cwd = match &repo {
        // Made by the pull request's preparation, at the PR's head.
        Some(r) if pull.is_some() => {
            let wt = setup.worktrees.join(&agent.id).join(&name);
            // What the publish step needs from a fix: the worktree, its
            // branch, the PR and its key. Never a secret.
            if let (Some(b), Some(p), Some(dir)) = (&fix_branch, &pick, &setup.run_dir) {
                let mut fields = serde_json::Map::new();
                fields.insert("worktree".into(), wt.to_string_lossy().into_owned().into());
                fields.insert("branch".into(), b.clone().into());
                fields.insert("repo".into(), r.slug.clone().into());
                fields.insert("pr".into(), p.number.to_string().into());
                fields.insert("key".into(), p.key.clone().into());
                if let Ok(ssh) = client.var("GIT_SSH_KEY")
                    && !crate::clients::is_secret("GIT_SSH_KEY", ssh)
                {
                    fields.insert("gitSshKey".into(), ssh.to_string().into());
                }
                let _ = keep_run_fields(&Value::Object(fields), dir);
            }
            wt
        }
        Some(r) => {
            let wt = setup.worktrees.join(&agent.id).join(&name);
            let branch = (def.workspace == Workspace::Ticket)
                .then(|| format!("agent/{}/{}", agent.id, key.as_deref().unwrap_or("work")));
            // A run that resumes a session (a pipeline step asked to change)
            // keeps the worktree and branch the session made its commits on.
            let resuming = setup.resume.is_some()
                && wt.join(".git").exists()
                && branch
                    .as_deref()
                    .is_none_or(|b| r.current_branch(setup, &wt).as_deref() == Some(b));
            if resuming {
                say(
                    out,
                    "Worktree kept from the run this one resumes, with its commits.".into(),
                );
            } else {
                // A fresh run starts again from origin, but an earlier run's
                // commits (waiting for review or publishing, say) are kept
                // on a branch of their own rather than lost.
                if let Some(b) = &branch
                    && wt.join(".git").exists()
                    && r.current_branch(setup, &wt).as_deref() == Some(b.as_str())
                    && !r.commits_since_base(setup, &wt).trim().is_empty()
                {
                    let kept = format!("{b}-kept-{}", chrono_stamp());
                    match r.git(setup, &client, &["branch", &kept, b]) {
                        Ok(()) => say(
                            out,
                            format!("The earlier run's commits are kept on {kept}."),
                        ),
                        Err(e) => {
                            return Err(format!(
                                "The worktree has an earlier run's commits that couldn't be kept ({e}), so it wasn't started again."
                            ));
                        }
                    }
                }
                r.worktree(setup, &client, &wt, branch.as_deref())?;
            }
            // What later pipeline steps need from this run: the worktree, its
            // branch, the repository and the ticket's link. Never a secret.
            if let Some(dir) = &setup.run_dir {
                let mut fields = serde_json::Map::new();
                fields.insert("worktree".into(), wt.to_string_lossy().into_owned().into());
                fields.insert("repo".into(), r.slug.clone().into());
                fields.insert("base".into(), r.base.clone().into());
                if let Some(b) = &branch {
                    fields.insert("branch".into(), b.clone().into());
                }
                if let (Some(k), Ok(url)) = (&key, client.var("JIRA_URL")) {
                    fields.insert(
                        "ticketUrl".into(),
                        format!("{}/browse/{k}", url.trim_end_matches('/')).into(),
                    );
                }
                if let Ok(ssh) = client.var("GIT_SSH_KEY")
                    && !crate::clients::is_secret("GIT_SSH_KEY", ssh)
                {
                    fields.insert("gitSshKey".into(), ssh.to_string().into());
                }
                let _ = keep_run_fields(&Value::Object(fields), dir);
            }
            say(
                out,
                format!(
                    "Worktree of {} at origin/{}{}: {}",
                    r.slug,
                    r.base,
                    branch
                        .map(|b| format!(" on {b}"))
                        .unwrap_or_else(|| " (read-only)".into()),
                    crate::paths::tilde(&wt)
                ),
            );
            wt
        }
        None => {
            let dir = work.join("work").join(&name);
            fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            dir
        }
    };

    let report = work.join("reports").join(format!("{name}.md"));
    // A pull request's rounds are kept by its preparation.
    if pull.is_none() {
        keep_earlier_round(&report);
    }

    let pid = std::process::id();
    let plugin = work.join(format!(".plugin-{pid}"));
    let settings_file = work.join(format!(".settings-{pid}.json"));
    let mcp_file = work.join(format!(".mcp-{pid}.json"));
    let library = work.join(format!(".plugins-{pid}"));
    let mut cleanup = Cleanup(vec![
        plugin.clone(),
        settings_file.clone(),
        mcp_file.clone(),
        library.clone(),
    ]);
    write_plugin(&agent, &plugin)?;
    let (tools, tool_warnings) = super::tools::install(&root, &def.tools, &plugin)?;
    for w in &tool_warnings {
        say(out, format!("Note: {w}"));
    }
    if !fetched.is_empty() {
        let skill = plugin.join("skills").join(&agent.id).join("SKILL.md");
        let mut text = fs::read_to_string(&skill).map_err(|e| e.to_string())?;
        text.push_str(&super::connect::before_section(&fetched));
        fs::write(&skill, text).map_err(|e| e.to_string())?;
    }
    if !tools.is_empty() {
        let skill = plugin.join("skills").join(&agent.id).join("SKILL.md");
        let mut text = fs::read_to_string(&skill).map_err(|e| e.to_string())?;
        text.push_str(&super::tools::skill_section(&tools));
        fs::write(&skill, text).map_err(|e| e.to_string())?;
        say(
            out,
            format!(
                "Tools: {}",
                tools
                    .iter()
                    .map(|t| t.file.trim_start_matches("tools/"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        );
    }
    let mut allowed = allowed_tools(def, &client.extra_tools);
    for t in &tools {
        allowed.push(',');
        allowed.push_str(&t.rule());
    }
    let mut plugin_dirs = vec![plugin.clone()];
    if !def.plugins.is_empty() {
        let pins = super::plugins::read_pins(&root).map_err(|e| e.to_string())?;
        let mut loaded = Vec::new();
        let mut scripts = Vec::new();
        for usage in &def.plugins {
            let dir = library.join(&usage.name);
            let built = super::plugins::build_for_run(&setup.plugins, &pins, usage, &dir)?;
            loaded.push(format!("{} ({})", usage.name, built.items));
            scripts.extend(built.scripts.into_iter().map(|s| (usage.name.clone(), s)));
            plugin_dirs.push(dir);
        }
        say(out, format!("Plugins: {}", loaded.join(", ")));
        // The scripts it ticked: allowed by this run's exact path and their
        // interpreter, written fresh every run like the library's tools.
        if !scripts.is_empty() {
            let skill = plugin.join("skills").join(&agent.id).join("SKILL.md");
            let mut text = fs::read_to_string(&skill).map_err(|e| e.to_string())?;
            text.push_str(&super::plugins::scripts_section(&scripts));
            fs::write(&skill, text).map_err(|e| e.to_string())?;
            for (_, s) in &scripts {
                allowed.push(',');
                allowed.push_str(&s.rule());
            }
            say(
                out,
                format!(
                    "Plugin scripts: {}",
                    scripts
                        .iter()
                        .map(|(p, s)| format!("{p}/{}", s.id))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            );
        }
    }
    if def.only_named_subagents {
        say(
            out,
            "Sub-agents: named ones only; Claude Code's built-in ones are refused".into(),
        );
    }
    let mcp = if def.during().is_empty() {
        None
    } else {
        let slug = connector_repo(setup, def, &client, repo.as_ref())?;
        // The Google files the ticket links, which the connector may open.
        let google_files: Vec<String> = ticket_file
            .as_ref()
            .and_then(|f| fs::read_to_string(f).ok())
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .map(|t| super::connect::ticket_google_files(&t))
            .unwrap_or_default();
        let config = mcp_config(
            setup,
            def,
            &args.manifest,
            &args.client,
            slug.as_deref(),
            &google_files,
        );
        crate::envfile::write_atomic(&mcp_file, &config.to_string(), 0o600)
            .map_err(|e| e.to_string())?;
        say(
            out,
            format!(
                "Connectors: {}",
                def.during()
                    .iter()
                    .map(|c| c.tool())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        );
        Some(mcp_file.as_path())
    };
    // git reads that name the worktree (`git -C <worktree> log`), which the
    // prefix rules above don't match: by this run's exact path, and only
    // what's already allowed in it.
    let git_rules = if repo.is_some() {
        worktree_git_rules(&allowed, &cwd)
    } else {
        Vec::new()
    };
    let mut settings = settings(def, &deny, &cwd, &client.sandbox_domains, &git_rules);
    if pull.is_some() {
        // The PR, its threads and diffs are DevSpace's: read, never written.
        super::pull::protect(&mut settings, &work.join("pulls"));
    }
    fs::write(
        &settings_file,
        serde_json::to_string_pretty(&settings).unwrap_or_default(),
    )
    .map_err(|e| e.to_string())?;

    let prompt = prompt(
        &agent,
        ticket_file.as_deref(),
        images_dir.as_deref(),
        inputs_file.as_deref(),
        &report,
        pull.as_ref(),
    );
    let claude = choose_claude(&crate::clients::Store::user(), def, &client, &setup.choice)?;
    for line in &claude.lines {
        say(out, line.clone());
    }
    let mut launch = claude_args(
        def,
        claude.model.as_deref(),
        claude.effort.as_deref(),
        &prompt,
        &plugin_dirs,
        &settings_file,
        mcp,
        &work,
        &allowed,
        &disallowed_tools(def, &deny),
    );
    if let Some((session, message)) = &setup.resume {
        // A pipeline step the user asked to change: the same session, told
        // what to change.
        let text = fs::read_to_string(message)
            .map_err(|e| format!("couldn't read the feedback to resume with: {e}"))?;
        launch.resume = Some(session.clone());
        launch.prompt = text;
        say(
            out,
            format!("Resuming session {session} with your feedback."),
        );
    }
    let claude_args = launch.args();

    if setup.dry_run {
        say(
            out,
            "Dry run: everything is ready; the agent wasn't started.".into(),
        );
        say(
            out,
            format!("  report would go to {}", crate::paths::tilde(&report)),
        );
        say(out, format!("  tools: {allowed}"));
        if !git_rules.is_empty() {
            say(
                out,
                format!(
                    "  git in the worktree: {} rules by its path",
                    git_rules.len()
                ),
            );
        }
        drop(lock);
        return Ok(0);
    }

    let log = work
        .join("logs")
        .join(format!("{name}-{}.jsonl", chrono_stamp()));
    say(
        out,
        format!(
            "Starting the agent{}, up to {} turns{}",
            claude
                .model
                .as_deref()
                .map(|m| format!(" ({m})"))
                .unwrap_or_default(),
            def.max_turns,
            claude
                .login
                .name()
                .map(|a| format!(", Claude account {a}"))
                .unwrap_or_default()
        ),
    );
    let outcome = if def.harness == super::Harness::Pi {
        let pi_args = pi_setup(
            setup,
            def,
            &agent,
            &work,
            &cwd,
            &report,
            &deny,
            &plugin_dirs,
            &prompt,
            claude.model.as_deref().unwrap_or(super::pi::DEFAULT_MODEL),
            claude.effort.as_deref(),
            &mut cleanup,
            out,
        )?;
        run_pi(setup, &cwd, &pi_args, &claude.login, &log, out)?
    } else {
        run_claude(
            setup,
            &cwd,
            &claude_args,
            &claude.login,
            &log,
            def.only_named_subagents,
            out,
        )?
    };
    // Nothing a review tried in the PR's worktree stays; a fix keeps its
    // commits, and only what it left uncommitted is undone.
    if pull.is_some() {
        let _ = Command::new(&setup.git)
            .arg("-C")
            .arg(&cwd)
            .args(["reset", "--quiet", "--hard"])
            .output();
    }

    // The session and its cost, so a pipeline step can resume it.
    if let Some(dir) = &setup.run_dir
        && dir.join("output.log").is_file()
    {
        let _ = crate::envfile::write_atomic(
            &dir.join(RUN_SESSION),
            &serde_json::json!({ "sessionId": outcome.session_id, "costUsd": outcome.cost })
                .to_string(),
            0o600,
        );
    }

    // What it left.
    if report.is_file() {
        let text = fs::read_to_string(&report).unwrap_or_default();
        let fields = report_fields(&text);
        say(out, format!("\nReport: {}", crate::paths::tilde(&report)));
        for f in &def.report_fields {
            match fields.get(f) {
                Some(v) => say(out, format!("  {f}: {v}")),
                None => say(
                    out,
                    format!("  {f}: missing (the report should start with `{f}: …`)"),
                ),
            }
        }
        if mentions_ai(&text) {
            say(out, "  Note: the report mentions Claude or AI. It stays on this Mac, but don't paste it anywhere as is.".into());
        }
        if let Some(dir) = &setup.run_dir
            && let Err(e) = keep_with_run(&report, dir)
        {
            say(out, format!("  Couldn't keep a copy with the run: {e}"));
        }
    } else {
        say(out, "\nNo report was written.".into());
    }
    // Every refusal in the session, the sub-agents' too, with which made it:
    // the same count the run's header shows. The result's own list (the main
    // agent's, once per call) stands in when the log can't be read.
    let refusals = fs::read_to_string(&log)
        .map(|text| crate::agentlogs::parse(&text).refused_calls())
        .unwrap_or_else(|_| outcome.refusals.clone());
    if !refusals.is_empty() {
        let n = refusals.len();
        say(
            out,
            format!(
                "  {n} call{} refused: the run's page lists {} with Allow.",
                if n == 1 { " was" } else { "s were" },
                if n == 1 { "it" } else { "them" }
            ),
        );
        if let Some(dir) = &setup.run_dir {
            let _ = keep_refusals(&refusals, dir);
        }
    }
    // The PR description the agent wrote beside its report, as the runner's
    // own field: a later step publishes this file and no other, whatever the
    // report says.
    if let Some(dir) = &setup.run_dir
        && let Ok(text) = fs::read_to_string(dir.join(RUN_FIELDS))
        && let Ok(Value::Object(mut fields)) = serde_json::from_str::<Value>(&text)
    {
        let pr = report.with_extension("pr.md");
        let plain = fs::symlink_metadata(&pr).is_ok_and(|m| m.file_type().is_file());
        fields.insert(
            "prFile".into(),
            if plain {
                pr.to_string_lossy().into_owned()
            } else {
                String::new()
            }
            .into(),
        );
        let _ = keep_run_fields(&Value::Object(fields), dir);
    }
    // What the connectors did: Before reads, skipped services and the calls
    // made during the run.
    if !def.during().is_empty() {
        let log_text = fs::read_to_string(&log).unwrap_or_default();
        run_reads.during = super::reads::count_during(&log_text, &def.during());
    }
    if let Some(dir) = &setup.run_dir
        && !run_reads.is_empty()
    {
        let _ = super::reads::keep(&run_reads, dir);
    }
    // The runner pauses the account's queued runs until it resets.
    if let (Some(resets), Some(dir)) = (outcome.rate_limited, &setup.run_dir)
        && dir.join("output.log").is_file()
    {
        let _ = crate::envfile::write_atomic(
            &dir.join(crate::runs::slots::RATE_LIMIT_FILE),
            &serde_json::json!({ "resetsAt": resets }).to_string(),
            0o600,
        );
    }
    let made = match (&repo, def.workspace, &pull) {
        (Some(r), Workspace::Ticket, _) => Some(r.commits_since_base(setup, &cwd)),
        (Some(_), Workspace::PullRequest, Some(p)) if def.fixes_pull_request() => {
            Some(commits_since(setup, &cwd, &p.sha))
        }
        _ => None,
    };
    if made.as_deref().is_some_and(mentions_ai) {
        say(
            out,
            "  Note: its commits mention Claude or AI. They're local only and never pushed.".into(),
        );
    }
    let secs = started.elapsed().as_secs();
    say(
        out,
        format!(
            "{} in {}m {}s{}{}.",
            if outcome.code == 0 && !outcome.is_error {
                "Finished"
            } else {
                "Ended with an error"
            },
            secs / 60,
            secs % 60,
            outcome
                .cost
                .map(|c| format!(", ${c:.2}"))
                .unwrap_or_default(),
            outcome
                .turns
                .map(|t| format!(", {t} turns"))
                .unwrap_or_default()
        ),
    );
    drop(lock);
    Ok(if outcome.code == 0 && outcome.is_error {
        1
    } else {
        outcome.code
    })
}

/// Largest text input, and largest file input.
const MAX_TEXT_INPUT: usize = 100 * 1024;
const MAX_FILE_INPUT: u64 = 10 * 1024 * 1024;

/// Folders that hold logins and keys, wherever they are.
const LOGIN_FOLDERS: &[&str] = &[
    ".ssh", ".aws", ".gnupg", ".config", ".claude", ".kube", ".docker", ".azure", ".gcloud",
    "accounts",
];

/// Whether a file the user named looks like it holds a login or a key: under
/// the deny list, in a hidden folder of the home folder (`~/.ssh`, `~/.aws`…)
/// or a login folder anywhere, a dotenv file, or a key file.
fn secret_looking(path: &Path, deny: &[String]) -> bool {
    let p = path.to_string_lossy();
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    deny.iter()
        .any(|d| p == d.as_str() || p.starts_with(&format!("{d}/")))
        || path
            .strip_prefix(crate::paths::home_dir())
            .ok()
            .and_then(|rest| rest.components().next())
            .is_some_and(|c| c.as_os_str().to_string_lossy().starts_with('.'))
        || path.components().any(
            |c| matches!(c, Component::Normal(n) if LOGIN_FOLDERS.contains(&&*n.to_string_lossy())),
        )
        || name == "env"
        || name.ends_with(".env")
        || name.contains(".env.")
        || [".pem", ".key", ".p12", ".pfx", ".keychain", ".keychain-db"]
            .iter()
            .any(|ext| name.ends_with(ext))
}

/// Checks what the user gave for the agent's inputs, copies any files into
/// `dir`, and writes `inputs.json` there. `None` when the agent has no inputs.
pub fn prepare_inputs(
    def: &AgentDef,
    given: &BTreeMap<String, String>,
    dir: &Path,
    deny: &[String],
) -> Result<Option<PathBuf>, String> {
    if let Some(unknown) = given
        .keys()
        .find(|k| !def.inputs.iter().any(|i| &i.name == *k))
    {
        return Err(format!("This agent has no input called `{unknown}`."));
    }
    if def.inputs.is_empty() {
        return Ok(None);
    }
    let io = |e: std::io::Error| e.to_string();
    fs::create_dir_all(dir).map_err(io)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).map_err(io)?;
    let mut values = serde_json::Map::new();
    for input in &def.inputs {
        let value = given
            .get(&input.name)
            .filter(|v| !v.trim().is_empty())
            .cloned()
            .or_else(|| input.default.clone());
        let Some(value) = value else {
            if input.required {
                return Err(format!("Give {} for this run.", input.label));
            }
            continue;
        };
        let json = match input.kind {
            super::InputKind::Choice => {
                if !input.options.contains(&value) {
                    return Err(format!(
                        "{} must be one of: {}.",
                        input.label,
                        input.options.join(", ")
                    ));
                }
                Value::from(value)
            }
            super::InputKind::File => {
                let path = match value.trim().strip_prefix("~/") {
                    Some(rest) => crate::paths::home_dir().join(rest),
                    None => PathBuf::from(value.trim()),
                };
                let meta = fs::symlink_metadata(&path)
                    .map_err(|_| format!("{}: no file at {}.", input.label, value.trim()))?;
                if !meta.is_file() {
                    return Err(format!("{}: {} isn't a file.", input.label, value.trim()));
                }
                if meta.len() > MAX_FILE_INPUT {
                    return Err(format!("{}: the file is over 10 MB.", input.label));
                }
                if secret_looking(&path, deny) {
                    return Err(format!(
                        "{}: {} looks like it holds a login or a key, so it isn't given to agents.",
                        input.label,
                        crate::paths::tilde(&path)
                    ));
                }
                let file_name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().replace('/', "_"))
                    .unwrap_or_else(|| input.name.clone());
                let copy = dir.join(format!("{}-{file_name}", input.name));
                fs::copy(&path, &copy).map_err(io)?;
                fs::set_permissions(&copy, fs::Permissions::from_mode(0o600)).map_err(io)?;
                json!({ "file": copy, "name": file_name })
            }
            super::InputKind::Text | super::InputKind::LongText => {
                if value.len() > MAX_TEXT_INPUT {
                    return Err(format!("{} is over 100 KB.", input.label));
                }
                Value::from(value)
            }
        };
        values.insert(input.name.clone(), json);
    }
    let file = dir.join("inputs.json");
    crate::envfile::write_atomic(
        &file,
        &serde_json::to_string_pretty(&values).unwrap_or_default(),
        0o600,
    )
    .map_err(io)?;
    Ok(Some(file))
}

/// The fields a run offers later pipeline steps beside its report's, kept
/// in its folder (one the runner made).
pub const RUN_FIELDS: &str = "fields.json";

fn keep_run_fields(fields: &Value, run_dir: &Path) -> Result<(), String> {
    if !run_dir.join("output.log").is_file() {
        return Err("the run's folder wasn't found".into());
    }
    crate::envfile::write_atomic(&run_dir.join(RUN_FIELDS), &fields.to_string(), 0o600)
        .map_err(|e| e.to_string())
}

/// A Before read that worked, for `reads.json`.
fn read_ok(f: &super::connect::Fetched) -> super::reads::BeforeRead {
    super::reads::BeforeRead {
        status: super::reads::BeforeStatus::Read,
        what: f.what.clone(),
        read: Some(f.read),
        reason: None,
    }
}

/// A Before read that failed, from its note (`what: why`, already masked).
fn failed_read(note: &str) -> super::reads::BeforeRead {
    let (what, reason) = note.split_once(": ").unwrap_or((note, ""));
    super::reads::BeforeRead {
        status: super::reads::BeforeStatus::Failed,
        what: what.to_string(),
        read: None,
        reason: (!reason.is_empty()).then(|| reason.to_string()),
    }
}

/// Writes the refused calls into the run's folder (one the runner made), for
/// the run's page to offer Allow.
fn keep_refusals(refusals: &[Value], run_dir: &Path) -> Result<(), String> {
    if !run_dir.join("output.log").is_file() {
        return Err("the run's folder wasn't found".into());
    }
    crate::envfile::write_atomic(
        &run_dir.join(RUN_REFUSALS),
        &Value::from(refusals.to_vec()).to_string(),
        0o600,
    )
    .map_err(|e| e.to_string())
}

/// Copies the report into the run's folder, so the run page shows the report
/// this run wrote even after a later run on the ticket replaces it. Only into
/// a run folder the runner made (it holds the run's `output.log`).
fn keep_with_run(report: &Path, run_dir: &Path) -> Result<(), String> {
    if !run_dir.join("output.log").is_file() {
        return Err("the run's folder wasn't found".into());
    }
    let copy = run_dir.join(RUN_REPORT);
    let tmp = run_dir.join(format!(".{RUN_REPORT}.tmp"));
    fs::copy(report, &tmp).map_err(|e| e.to_string())?;
    fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;
    fs::rename(&tmp, &copy).map_err(|e| e.to_string())
}

/// Where a repo's settings in DevSpace's clients came from, for the run's
/// output: `DevSpace's clients (Chill › Chill_Backend)`.
fn store_source(resolved: &crate::clients::Resolved) -> String {
    format!(
        "DevSpace's clients ({} › {})",
        resolved.client, resolved.name
    )
}

/// A client's settings: DevSpace's own (the logins, then the repo's client,
/// then the repo's file, in its data folder) when the repo is there, else, until
/// it's imported, the manifest's `clients` file (jira-pickup's
/// `clients/<name>.env`) after the shared `env` beside its `clients` folder.
pub struct Client {
    /// The tool folder its Claude logins (`accounts/`) are in.
    pub home: PathBuf,
    vars: BTreeMap<String, String>,
    pub repo_dir: Option<PathBuf>,
    pub account: Option<String>,
    pub extra_tools: Vec<String>,
    pub sandbox_domains: Vec<String>,
    /// Where the settings came from, in words, for the run's output.
    pub source: String,
    /// The services the repo is connected to (DevSpace's clients); `None`
    /// for a tool's own client file, which reads whatever it has settings for.
    pub connected: Option<std::collections::BTreeSet<Service>>,
}

impl Client {
    /// Reads DevSpace's clients first and falls back to the manifest's.
    pub fn load(m: &Manifest, root: &Path, name: &str) -> Result<Client, String> {
        Self::load_from(&crate::clients::Store::user(), m, root, name)
    }

    pub fn load_from(
        store: &crate::clients::Store,
        m: &Manifest,
        root: &Path,
        name: &str,
    ) -> Result<Client, String> {
        let file = m
            .clients
            .iter()
            .filter_map(|p| glob::glob(&root.join(p).to_string_lossy()).ok())
            .flat_map(|paths| paths.flatten())
            .find(|p| {
                p.is_file()
                    && p.file_stem()
                        .and_then(|s| s.to_str())
                        .is_some_and(|s| s.eq_ignore_ascii_case(name))
            })
            .map(|f| fs::canonicalize(&f).unwrap_or(f));
        let in_store = store
            .resolve(name)
            .map_err(|e| format!("Couldn't read {name} in DevSpace's clients: {e}"))?;
        if let Some(resolved) = in_store {
            // Claude logins stay in the tool folder the manifest names.
            let home = file
                .as_deref()
                .map(tool_home)
                .or_else(|| {
                    m.clients.first().map(|p| {
                        let full = normalize(&root.join(p));
                        let full = full.to_string_lossy();
                        tool_home_of_dir(Path::new(super::sandbox::literal_dir(&full)))
                    })
                })
                .unwrap_or_else(|| store.dir.clone());
            let mut client = Self::from_vars(resolved.plain(), home, store_source(&resolved));
            client.connected = store
                .connected(&resolved.name)
                .map_err(|e| format!("Couldn't read {name}'s connectors: {e}"))?;
            return Ok(client);
        }
        let file = file.ok_or_else(|| {
            format!("No settings for client `{name}`: add it in Settings › Clients.")
        })?;
        let home = tool_home(&file);
        let mut vars = BTreeMap::new();
        for path in [home.join("env"), file.clone()] {
            if let Ok(text) = fs::read_to_string(&path) {
                for v in crate::envfile::parse(&text).vars() {
                    vars.insert(v.key.to_string(), v.value.to_string());
                }
            }
        }
        Ok(Self::from_vars(
            vars,
            home,
            format!(
                "{} (not in DevSpace's clients yet)",
                crate::paths::tilde(&file)
            ),
        ))
    }

    /// A client from DevSpace's clients alone, without a manifest (the
    /// Test buttons in Settings › Clients).
    pub fn from_store(store: &crate::clients::Store, name: &str) -> Result<Client, String> {
        let resolved = store
            .resolve(name)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("There's no {name} repo in DevSpace's clients."))?;
        let mut client =
            Self::from_vars(resolved.plain(), store.dir.clone(), store_source(&resolved));
        client.connected = store.connected(&resolved.name).map_err(|e| e.to_string())?;
        Ok(client)
    }

    pub(crate) fn from_vars(
        vars: BTreeMap<String, String>,
        home: PathBuf,
        source: String,
    ) -> Client {
        let get = |k: &str| vars.get(k).filter(|v| !v.is_empty()).cloned();
        let list = |k: &str| {
            get(k)
                .map(|v| {
                    v.split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect()
                })
                .unwrap_or_default()
        };
        Client {
            repo_dir: get("REPO_DIR").map(|d| match d.strip_prefix("~/") {
                Some(rest) => crate::paths::home_dir().join(rest),
                None => PathBuf::from(d),
            }),
            account: get("CLAUDE_ACCOUNT"),
            extra_tools: list("EXTRA_TOOLS"),
            sandbox_domains: list("SANDBOX_DOMAINS"),
            home,
            vars,
            source,
            connected: None,
        }
    }

    /// Whether a run on this repo may read `service`: it's connected, or
    /// the settings are a tool's own file, which has no connections.
    pub fn allows(&self, service: Service) -> bool {
        self.connected.as_ref().is_none_or(|c| c.contains(&service))
    }

    /// Refuses a read of `service` the repo isn't connected to.
    pub fn require(&self, service: Service) -> Result<(), String> {
        if self.allows(service) {
            return Ok(());
        }
        Err(format!(
            "{} isn't connected on this repo: add it under Connectors on the repo's page in Settings › Clients.",
            super::connectors::service_name(service)
        ))
    }

    pub(crate) fn var(&self, key: &str) -> Result<&str, String> {
        self.vars
            .get(key)
            .map(String::as_str)
            .filter(|v| !v.is_empty())
            .ok_or_else(|| format!("Set {key} in the client's settings."))
    }

    /// The client's secret values, to mask in what the connectors return.
    pub(crate) fn secrets(&self) -> Vec<String> {
        let mut secrets = crate::runs::redact::secrets_from_env(self.vars.clone());
        // A database URL's password, on its own, as an error might show it.
        if let Some(pw) = self
            .vars
            .get("DATABASE_URL")
            .and_then(|u| super::connect::PgUrl::parse(u).ok())
            .map(|c| c.password)
            .filter(|p| p.len() >= 6)
        {
            secrets.push(pw);
        }
        secrets
    }

    /// curl with the Jira login passed on stdin, so it's never in argv.
    pub(super) fn curl(&self, setup: &Setup, args: &[&str]) -> Result<Vec<u8>, String> {
        let user = format!(
            "{}:{}",
            self.var("JIRA_EMAIL")?,
            self.var("JIRA_API_TOKEN")?
        );
        curl(setup, &format!("user = {}\n", curl_quote(&user)), args)
    }
}

/// A value quoted for a curl config file.
pub(crate) fn curl_quote(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

/// curl with `config` (a login or a header) passed on stdin, so it's never in
/// argv. Fails on an HTTP error status.
pub(super) fn curl(setup: &Setup, config: &str, args: &[&str]) -> Result<Vec<u8>, String> {
    let mut child = Command::new(&setup.curl)
        .args(["-sSf", "--config", "-"])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Couldn't run curl: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(config.as_bytes());
    }
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
    }
}

impl Client {
    fn fetch_ticket(&self, setup: &Setup, key: &str, file: &Path) -> Result<(), String> {
        let url = format!(
            "{}/rest/api/2/issue/{key}?fields=summary,description,comment,issuetype,status,priority,labels,components,attachment,subtasks,parent,issuelinks",
            self.var("JIRA_URL")?.trim_end_matches('/')
        );
        let body = self
            .curl(setup, &["-H", "Accept: application/json", &url])
            .map_err(|e| format!("Couldn't fetch {key} from Jira: {e}"))?;
        serde_json::from_slice::<Value>(&body)
            .map_err(|_| format!("Jira's answer for {key} wasn't JSON."))?;
        crate::envfile::write_atomic(file, &String::from_utf8_lossy(&body), 0o600)
            .map_err(|e| e.to_string())
    }

    /// Downloads the ticket's image attachments up to 10 MB each, keeping
    /// files already there. Returns how many images the folder holds.
    fn fetch_images(&self, setup: &Setup, ticket: &Path, dir: &Path, out: &mut dyn Write) -> usize {
        let _ = fs::create_dir_all(dir);
        let ticket: Value = fs::read_to_string(ticket)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        for a in ticket["fields"]["attachment"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let mime = a["mimeType"].as_str().unwrap_or_default();
            let (Some(name), Some(url)) = (a["filename"].as_str(), a["content"].as_str()) else {
                continue;
            };
            if !mime.starts_with("image/") {
                continue;
            }
            let name = name.replace('/', "_").trim_start_matches('.').to_string();
            let size = a["size"].as_u64().unwrap_or(0);
            if name.is_empty() {
                continue;
            }
            if size > 10 * 1024 * 1024 {
                let _ = writeln!(out, "  skipping {name}: larger than 10 MB");
                continue;
            }
            let path = dir.join(&name);
            if fs::metadata(&path).is_ok_and(|m| m.len() == size) {
                continue;
            }
            match self.curl(setup, &["-L", url]) {
                Ok(bytes) => {
                    let _ = fs::write(&path, bytes);
                }
                Err(_) => {
                    let _ = writeln!(out, "  couldn't download {name}");
                }
            }
        }
        fs::read_dir(dir).map(|d| d.flatten().count()).unwrap_or(0)
    }
}

/// `de-3215` → `DE-3215`; anything that isn't a ticket key is refused.
pub fn ticket_key(target: &str) -> Result<String, String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"^[A-Z][A-Z0-9]+-[0-9]+$").expect("valid regex"));
    let key = target.trim().to_uppercase();
    if re.is_match(&key) {
        Ok(key)
    } else if key.starts_with("PR") {
        Err("This agent works on tickets, not PRs: name a ticket.".into())
    } else {
        Err(format!("`{target}` isn't a ticket key like DE-3215."))
    }
}

/// `gh repo view` in a repository's folder: the field `q` picks, e.g.
/// `.nameWithOwner` (its GitHub slug, `owner/name`) or
/// `.defaultBranchRef.name`. `run` runs the command, so a caller can give it
/// an environment or a timeout.
pub(crate) fn gh_repo_view(
    gh: &Path,
    dir: &Path,
    q: &str,
    run: impl FnOnce(&mut Command) -> std::io::Result<std::process::Output>,
) -> Result<String, String> {
    let mut cmd = Command::new(gh);
    cmd.args([
        "repo",
        "view",
        "--json",
        "nameWithOwner,defaultBranchRef",
        "-q",
        q,
    ])
    .current_dir(dir);
    let o = run(&mut cmd).map_err(|e| format!("Couldn't run gh: {e}"))?;
    if !o.status.success() {
        return Err(format!(
            "gh couldn't read the repository: {}",
            String::from_utf8_lossy(&o.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&o.stdout).trim().to_string())
}

pub(crate) struct Repo {
    pub(super) dir: PathBuf,
    pub(crate) slug: String,
    pub(super) base: String,
}

impl Repo {
    pub(crate) fn open(setup: &Setup, dir: &Path) -> Result<Repo, String> {
        if !dir.join(".git").exists() {
            return Err(format!(
                "REPO_DIR isn't a git repository: {}",
                crate::paths::tilde(dir)
            ));
        }
        let view = |q: &str| gh_repo_view(&setup.gh, dir, q, |c| c.output());
        Ok(Repo {
            dir: dir.to_path_buf(),
            slug: view(".nameWithOwner")?,
            base: view(".defaultBranchRef.name")?,
        })
    }

    pub(super) fn git(&self, setup: &Setup, client: &Client, args: &[&str]) -> Result<(), String> {
        self.git_out(setup, client, args).map(|_| ())
    }

    /// git in the repository, with the client's SSH key; its output.
    pub(super) fn git_out(
        &self,
        setup: &Setup,
        client: &Client,
        args: &[&str],
    ) -> Result<String, String> {
        let mut cmd = Command::new(&setup.git);
        cmd.arg("-C").arg(&self.dir).args(args);
        if let Some(key) = client.vars.get("GIT_SSH_KEY").filter(|k| !k.is_empty()) {
            let key = key.strip_prefix("~/").map_or_else(
                || PathBuf::from(key),
                |rest| crate::paths::home_dir().join(rest),
            );
            cmd.env(
                "GIT_SSH_COMMAND",
                format!("ssh -o IdentitiesOnly=yes -i '{}'", key.display()),
            );
        }
        let o = cmd.output().map_err(|e| format!("Couldn't run git: {e}"))?;
        if o.status.success() {
            Ok(String::from_utf8_lossy(&o.stdout).trim().to_string())
        } else {
            Err(format!(
                "git {} failed: {}",
                args.first().unwrap_or(&""),
                String::from_utf8_lossy(&o.stderr).trim()
            ))
        }
    }

    /// A fresh worktree at the default branch: detached, or on `branch`.
    fn worktree(
        &self,
        setup: &Setup,
        client: &Client,
        wt: &Path,
        branch: Option<&str>,
    ) -> Result<(), String> {
        self.git(setup, client, &["fetch", "--quiet", "origin", &self.base])?;
        self.add_worktree(setup, client, wt, &format!("origin/{}", self.base), branch)
    }

    /// A fresh worktree at `at` (removed and made again): detached, or on
    /// `branch`.
    pub(super) fn add_worktree(
        &self,
        setup: &Setup,
        client: &Client,
        wt: &Path,
        at: &str,
        branch: Option<&str>,
    ) -> Result<(), String> {
        if wt.exists() {
            let _ = self.git(
                setup,
                client,
                &["worktree", "remove", "--force", &wt.to_string_lossy()],
            );
            let _ = fs::remove_dir_all(wt);
        }
        let _ = self.git(setup, client, &["worktree", "prune"]);
        if let Some(parent) = wt.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let path = wt.to_string_lossy();
        match branch {
            Some(b) => self.git(
                setup,
                client,
                &["worktree", "add", "--quiet", "-B", b, &path, at],
            ),
            None => self.git(
                setup,
                client,
                &["worktree", "add", "--quiet", "--detach", &path, at],
            ),
        }
    }

    /// The branch a worktree is on, if it's on one.
    fn current_branch(&self, setup: &Setup, wt: &Path) -> Option<String> {
        Command::new(&setup.git)
            .arg("-C")
            .arg(wt)
            .args(["symbolic-ref", "--quiet", "--short", "HEAD"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|b| !b.is_empty())
    }

    fn commits_since_base(&self, setup: &Setup, wt: &Path) -> String {
        Command::new(&setup.git)
            .arg("-C")
            .arg(wt)
            .args(["log", "--format=%B", &format!("origin/{}..HEAD", self.base)])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default()
    }
}

/// The messages of the commits on `wt`'s HEAD since `sha`.
fn commits_since(setup: &Setup, wt: &Path, sha: &str) -> String {
    Command::new(&setup.git)
        .arg("-C")
        .arg(wt)
        .args(["log", "--format=%B", &format!("{sha}..HEAD")])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

/// `a/b/../c` → `a/c`, without touching the disk (globs can't be resolved).
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            c => out.push(c),
        }
    }
    out
}

/// The tool folder of a client file: the folder above `clients/`, else its own.
fn tool_home(file: &Path) -> PathBuf {
    tool_home_of_dir(file.parent().unwrap_or(Path::new("/")))
}

fn tool_home_of_dir(dir: &Path) -> PathBuf {
    if dir.file_name().is_some_and(|n| n == "clients") {
        dir.parent().unwrap_or(dir).to_path_buf()
    } else {
        dir.to_path_buf()
    }
}

/// A deny entry as the path in Claude Code's `Read(…)` rule: a folder (Claude
/// logins, DevSpace's clients) with everything in it.
fn read_target(p: &str) -> String {
    let store = crate::clients::Store::user();
    if p.ends_with("/accounts")
        || Path::new(p) == store.dir
        || Path::new(p) == store.claude_config_root()
        // A folder (the home folder's logins): everything in it.
        || Path::new(p).is_dir()
    {
        format!("{p}/**")
    } else {
        p.to_string()
    }
}

/// Logins and keys under the home folder that no agent, sub-agent, command
/// or chat may read, whatever the harness: SSH and GPG keys, cloud and
/// container logins, gh's token, Claude Code's own folder, pi's login, git's
/// stored passwords, `.netrc` and the keychains.
pub(crate) const HOME_SECRETS: &[&str] = &[
    ".ssh",
    ".aws",
    ".gnupg",
    ".config/gh",
    ".config/gcloud",
    ".azure",
    ".claude",
    ".pi/agent/auth.json",
    ".docker",
    ".kube",
    ".netrc",
    ".git-credentials",
    ".password-store",
    "Library/Keychains",
];

/// What the agent may never read: the home folder's logins (`HOME_SECRETS`),
/// DevSpace's clients (with its Claude accounts) and its accounts' Claude
/// Code config folders, every config file the manifest names, and beside
/// each, its tool's `env`, `settings.json` and Claude logins (`accounts`),
/// for a file in a `clients` folder one level up.
pub fn deny_paths(m: &Manifest, root: &Path) -> Vec<String> {
    let mut paths = Vec::new();
    let mut push = |p: String| {
        if !paths.contains(&p) {
            paths.push(p);
        }
    };
    let store = crate::clients::Store::user();
    push(store.dir.to_string_lossy().into_owned());
    push(store.claude_config_root().to_string_lossy().into_owned());
    if let Some(home) = std::env::var_os("HOME").filter(|h| !h.is_empty()) {
        let home = PathBuf::from(home);
        for s in HOME_SECRETS {
            push(home.join(s).to_string_lossy().into_owned());
        }
    }
    for file in &m.config_files {
        let full = normalize(&root.join(&file.path));
        let dir = full.parent().unwrap_or(Path::new("/"));
        let home = if dir.file_name().is_some_and(|n| n == "clients") {
            dir.parent().unwrap_or(dir)
        } else {
            dir
        };
        push(full.to_string_lossy().into_owned());
        for name in ["env", "settings.json", "accounts"] {
            push(home.join(name).to_string_lossy().into_owned());
        }
    }
    paths
}

/// `git -C <worktree> …` forms of the allowed git rules (`Bash(git log:*)`
/// → `Bash(git -C "<worktree>" log:*)`), quoted and not, so an agent or
/// sub-agent that names the folder it already works in isn't refused. They
/// allow nothing the plain rules don't: the folder is the run's own worktree.
pub fn worktree_git_rules(allowed: &str, wt: &Path) -> Vec<String> {
    let wt = wt.to_string_lossy();
    let mut rules = Vec::new();
    for rule in allowed.split(',') {
        let Some(rest) = rule
            .strip_prefix("Bash(git ")
            .and_then(|r| r.strip_suffix(":*)"))
        else {
            continue;
        };
        if rest.starts_with("-C") || rest.contains(['"', '\'', '(', ')']) {
            continue;
        }
        for path in [format!("\"{wt}\""), format!("'{wt}'"), wt.to_string()] {
            let r = format!("Bash(git -C {path} {rest}:*)");
            if !rules.contains(&r) {
                rules.push(r);
            }
        }
    }
    rules
}

/// Claude Code's settings for the run. `allow` adds rules that can't travel
/// in `--allowedTools`, such as ones with quotes in them.
pub fn settings(
    def: &AgentDef,
    deny: &[String],
    cwd: &Path,
    extra_domains: &[String],
    allow: &[String],
) -> Value {
    let read_rule = |p: &String| format!("Read(/{})", read_target(p));
    let mut rules: Vec<String> = deny.iter().map(read_rule).collect();
    if def.workspace == Workspace::ReadOnly || def.permissions == Permissions::ReadOnly {
        let wt = cwd.to_string_lossy();
        rules.push(format!("Edit(/{wt}/**)"));
        rules.push(format!("Write(/{wt}/**)"));
    }
    let domains: Vec<String> = match def.permissions {
        Permissions::ReadOnly => extra_domains.to_vec(),
        Permissions::Edit => REGISTRIES
            .iter()
            .map(|d| d.to_string())
            .chain(extra_domains.iter().cloned())
            .collect(),
    };
    json!({
        "attribution": { "commit": "", "pr": "" },
        "includeCoAuthoredBy": false,
        "sandbox": {
            "enabled": true,
            "failIfUnavailable": true,
            "allowUnsandboxedCommands": false,
            "autoAllowBashIfSandboxed": false,
            "filesystem": { "denyRead": deny, "allowWrite": ["~/.npm"] },
            "network": { "strictAllowlist": true, "allowedDomains": domains },
        },
        "permissions": { "allow": allow, "deny": rules },
    })
}

pub fn allowed_tools(def: &AgentDef, client_extra: &[String]) -> String {
    let mut tools: Vec<String> = READ_ONLY_TOOLS.iter().map(|t| t.to_string()).collect();
    if def.permissions == Permissions::Edit {
        tools.extend(EDIT_TOOLS.iter().map(|t| t.to_string()));
    }
    tools.extend(def.during().iter().map(|c| c.allowed_tool()));
    for t in def.extra_tools.iter().chain(client_extra) {
        // The web and timers stay off whatever an agent asks for.
        if !tools.contains(t) && !DENIED_TOOLS.contains(&t.as_str()) {
            tools.push(t.clone());
        }
    }
    tools.join(",")
}

pub fn disallowed_tools(def: &AgentDef, deny: &[String]) -> String {
    let mut tools: Vec<String> = DENIED_TOOLS.iter().map(|t| t.to_string()).collect();
    if def.only_named_subagents {
        // Only a deny rule holds: Claude Code never asks before starting a
        // sub-agent, so an allow list can't narrow the Agent tool.
        for a in BUILTIN_AGENTS {
            let rule = format!("Agent({a})");
            if !def.extra_tools.contains(&rule) {
                tools.push(rule);
            }
        }
    }
    for p in deny {
        // `--disallowedTools` splits on spaces, so a path with one (DevSpace's
        // own folder is in "Application Support") is held by the settings'
        // deny rules and the sandbox alone.
        if p.contains(char::is_whitespace) {
            continue;
        }
        tools.push(format!("Read(/{})", read_target(p)));
    }
    tools.join(",")
}

/// The skill as a one-off plugin: `devspace-agent:<id>`, with its sub-agents
/// as named agents.
fn write_plugin(agent: &Found, dir: &Path) -> Result<(), String> {
    let io = |e: std::io::Error| e.to_string();
    let _ = fs::remove_dir_all(dir);
    fs::create_dir_all(dir.join(".claude-plugin")).map_err(io)?;
    fs::write(
        dir.join(".claude-plugin/plugin.json"),
        json!({ "name": "devspace-agent", "version": "0.0.0", "description": "A DevSpace runner agent" })
            .to_string(),
    )
    .map_err(io)?;
    let skill_dir = dir.join("skills").join(&agent.id);
    fs::create_dir_all(&skill_dir).map_err(io)?;
    let skill = fs::read_to_string(agent.dir.join("SKILL.md")).map_err(io)?;
    let skill = if skill.starts_with("---") {
        skill
    } else {
        format!(
            "---\nname: {}\ndescription: {}\n---\n\n{skill}",
            agent.id,
            agent
                .def
                .description
                .as_deref()
                .unwrap_or(&agent.def.name)
                .replace('\n', " ")
        )
    };
    fs::write(skill_dir.join("SKILL.md"), skill).map_err(io)?;
    // Extra skills, `skills/<name>.md`, as skills of the plugin the agent may
    // use: the agent's own, then the shared ones beside the agents
    // (`super::SHARED_SKILLS_DIR`) it doesn't have one of the same name of.
    let shared = agent.dir.parent().map(|p| p.join(super::SHARED_SKILLS_DIR));
    for from in std::iter::once(agent.dir.join("skills")).chain(shared) {
        let Ok(entries) = fs::read_dir(&from) else {
            continue;
        };
        for e in entries.flatten() {
            let p = e.path();
            let Some(stem) = p.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let to = dir.join("skills").join(stem);
            if p.extension().is_some_and(|x| x == "md")
                && e.file_type().is_ok_and(|t| t.is_file())
                && super::is_slug(stem)
                && stem != agent.id
                && !to.exists()
            {
                fs::create_dir_all(&to).map_err(io)?;
                fs::copy(&p, to.join("SKILL.md")).map_err(io)?;
            }
        }
    }
    let subagents = agent.dir.join("subagents");
    if let Ok(entries) = fs::read_dir(&subagents) {
        fs::create_dir_all(dir.join("agents")).map_err(io)?;
        for e in entries.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "md") && p.is_file() {
                fs::copy(&p, dir.join("agents").join(e.file_name())).map_err(io)?;
            }
        }
    }
    Ok(())
}

pub fn prompt(
    agent: &Found,
    ticket: Option<&Path>,
    images: Option<&Path>,
    inputs: Option<&Path>,
    report: &Path,
    pull: Option<&super::pull::PullFiles>,
) -> String {
    let mut p = format!("/devspace-agent:{}", agent.id);
    if let Some(i) = inputs {
        p.push_str(&format!(" inputs=\"{}\"", i.display()));
    }
    if let Some(t) = ticket {
        p.push_str(&format!(" ticket=\"{}\"", t.display()));
    }
    if let Some(i) = images {
        p.push_str(&format!(" images=\"{}\"", i.display()));
    }
    p.push_str(&format!(" report=\"{}\"", report.display()));
    if !agent.def.report_fields.is_empty() {
        p.push_str(&format!(
            " fields=\"{}\"",
            agent.def.report_fields.join(",")
        ));
    }
    if let Some(pr) = pull {
        p.push_str(&pr.prompt_args());
    }
    p
}

/// Checks the client has what the agent's connectors read with, and finds the
/// repository GitHub reads stay inside.
fn connector_repo(
    setup: &Setup,
    def: &AgentDef,
    client: &Client,
    repo: Option<&Repo>,
) -> Result<Option<String>, String> {
    let uses = |s: Service| def.connectors.keys().any(|c| c.service() == s);
    if uses(Service::Jira) {
        for key in ["JIRA_URL", "JIRA_EMAIL", "JIRA_API_TOKEN"] {
            client.var(key)?;
        }
    }
    if uses(Service::Confluence) {
        for key in ["JIRA_EMAIL", "JIRA_API_TOKEN"] {
            client.var(key)?;
        }
        if client.var("CONFLUENCE_URL").is_err() {
            client
                .var("JIRA_URL")
                .map_err(|_| "Set CONFLUENCE_URL (or JIRA_URL) for the Confluence reads.")?;
        }
    }
    if uses(Service::Slack) {
        client
            .var("SLACK_TOKEN")
            .map_err(|_| "Set SLACK_TOKEN in the client's settings for the Slack reads.")?;
    }
    if uses(Service::Database) {
        let url = client
            .var("DATABASE_URL")
            .map_err(|_| "Set DATABASE_URL (a read-only user) in the client's settings for the database reads.")?;
        super::connect::PgUrl::parse(url)?;
        super::connect::find_psql().ok_or("The database reads need psql: brew install libpq.")?;
    }
    if uses(Service::Figma) {
        client
            .var("FIGMA_TOKEN")
            .map_err(|_| "Set FIGMA_TOKEN in the client's settings for the Figma reads.")?;
    }
    if uses(Service::Google) {
        for key in super::google::LOGIN {
            client.var(key).map_err(|_| {
                format!("Set {key} in Settings › Connectors › Google for the Google reads.")
            })?;
        }
    }
    if !uses(Service::Github) {
        return Ok(None);
    }
    match (repo, &client.repo_dir) {
        (Some(r), _) => Ok(Some(r.slug.clone())),
        (None, Some(dir)) => Ok(Some(Repo::open(setup, dir)?.slug)),
        (None, None) => Err("Set REPO_DIR in the client's settings for the GitHub reads.".into()),
    }
}

/// Claude Code's MCP config: DevSpace's connector server and nothing else.
pub fn mcp_config(
    setup: &Setup,
    def: &AgentDef,
    manifest: &Path,
    client: &str,
    repo: Option<&str>,
    google_files: &[String],
) -> Value {
    let reads: Vec<String> = def.during().iter().map(|c| c.id()).collect();
    let mut args = vec![
        super::connect::CONNECTOR_ARG.to_string(),
        "--manifest".into(),
        manifest.to_string_lossy().into_owned(),
        "--client".into(),
        client.into(),
        "--reads".into(),
        reads.join(","),
    ];
    if let Some(r) = repo {
        args.extend(["--repo".into(), r.into()]);
    }
    if !google_files.is_empty() && def.during().iter().any(|c| c.service() == Service::Google) {
        args.extend(["--google-files".into(), google_files.join(",")]);
    }
    // Only what curl and gh need to start; never a token.
    let mut env = serde_json::Map::new();
    for key in ["PATH", "HOME"] {
        if let Ok(v) = std::env::var(key) {
            env.insert(key.into(), v.into());
        }
    }
    json!({
        "mcpServers": {
            super::connect::SERVER: {
                "type": "stdio",
                "command": setup.devspace,
                "args": args,
                "env": env,
            }
        }
    })
}

/// The variable Claude Code reads a `setup-token` token from.
const TOKEN_ENV: &str = crate::clients::accounts::TOKEN_KEY;
/// Makes Claude Code strip `CLAUDE_CODE_OAUTH_TOKEN`, API keys and every
/// secret-looking variable from the environment of the commands it runs.
pub const SCRUB_ENV: &str = "CLAUDE_CODE_SUBPROCESS_ENV_SCRUB";
/// The run's own choices, which only agent mode reads.
const RUN_CHOICE_ENV: [&str; 3] = [super::ACCOUNT_ENV, super::MODEL_ENV, super::EFFORT_ENV];

/// The Claude login a run uses.
pub(crate) enum Login {
    /// One of DevSpace's accounts: its token, given to Claude Code in its
    /// environment, and its own config folder.
    DevSpace {
        name: String,
        token: String,
        config: PathBuf,
    },
    /// A login made with jira-pickup's `login.sh`, in its `accounts/`.
    Folder { name: String, dir: PathBuf },
    /// Claude Code's normal login.
    Normal,
}

impl Login {
    pub(crate) fn name(&self) -> Option<&str> {
        match self {
            Login::DevSpace { name, .. } | Login::Folder { name, .. } => Some(name),
            Login::Normal => None,
        }
    }
}

/// The account, model and effort a run uses, and lines saying which and why.
pub(crate) struct ClaudeChoice {
    pub login: Login,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub lines: Vec<String>,
}

/// Works out the run's Claude account: its own choice, else `agent.json`'s
/// `account`, else the client's `CLAUDE_ACCOUNT`, else DevSpace's default
/// account (Settings › Claude accounts), else Claude Code's normal
/// login (the same order as `runs::slots::account_for`). A name is one of
/// DevSpace's accounts, else a `login.sh` login in the client's tool folder.
/// Then the model and effort: the run's, else `agent.json`'s, else the
/// account's defaults, else Claude Code's. A DevSpace account reaches Claude
/// Code as `CLAUDE_CODE_OAUTH_TOKEN` with `CLAUDE_CONFIG_DIR`, and pi as the
/// same token with `PI_CLAUDE_CODE_CONFIG_DIR`.
pub(crate) fn choose_claude(
    store: &crate::clients::Store,
    def: &AgentDef,
    client: &Client,
    choice: &RunChoice,
) -> Result<ClaudeChoice, String> {
    fn named(v: &Option<String>) -> Option<&str> {
        v.as_deref().map(str::trim).filter(|v| !v.is_empty())
    }
    // `default` is the queue's name for runs that use no account, never an
    // account's: one that comes back as a run's account means "none".
    fn account(v: &Option<String>) -> Option<&str> {
        named(v).filter(|a| !a.eq_ignore_ascii_case(crate::runs::slots::DEFAULT_ACCOUNT))
    }
    let default_account = store.default_account().map(|a| a.name);
    let picked = account(&choice.account)
        .map(|a| (a, "chosen for this run"))
        .or_else(|| account(&def.account).map(|a| (a, "from agent.json")))
        .or_else(|| account(&client.account).map(|a| (a, "from the client's settings")))
        .or_else(|| {
            default_account
                .as_deref()
                .map(|a| (a, "DevSpace's default account (Settings)"))
        });
    let mut lines = Vec::new();
    let mut account_defaults = None;
    let login = match picked {
        None => {
            lines.push("Claude account: your normal Claude Code login".to_string());
            Login::Normal
        }
        Some((name, why)) => {
            let found = store
                .account(name)
                .map_err(|e| format!("Couldn't read DevSpace's Claude accounts: {e}"))?;
            match found {
                Some(account) => {
                    let token = account.token.clone().ok_or_else(|| {
                        format!(
                            "The {} account has no token: add one in Settings › Claude accounts.",
                            account.name
                        )
                    })?;
                    let config = store
                        .account_config_dir(&account.name)
                        .map_err(|e| format!("Couldn't make the account's config folder: {e}"))?;
                    lines.push(format!(
                        "Claude account: {} (DevSpace), {why}",
                        account.name
                    ));
                    account_defaults = Some(account.clone());
                    Login::DevSpace {
                        name: account.name,
                        token,
                        config,
                    }
                }
                None => {
                    let dir = client.home.join("accounts").join(name);
                    if !dir.is_dir() {
                        return Err(format!(
                            "There's no Claude account named {name}. Add it in Settings › Claude accounts."
                        ));
                    }
                    lines.push(format!(
                        "Claude account: {name} (login.sh's, {why}): add it in Settings › Claude accounts so DevSpace looks after it."
                    ));
                    Login::Folder {
                        name: name.to_string(),
                        dir,
                    }
                }
            }
        }
    };
    let account_name = account_defaults.as_ref().map(|a| a.name.clone());
    let pick = |run: &Option<String>, agent: &Option<String>, account: Option<&String>| {
        named(run)
            .map(|v| (v.to_string(), "chosen for this run".to_string()))
            .or_else(|| named(agent).map(|v| (v.to_string(), "from agent.json".to_string())))
            .or_else(|| {
                account.map(|v| {
                    (
                        v.clone(),
                        format!(
                            "the {} account's default",
                            account_name.as_deref().unwrap_or_default()
                        ),
                    )
                })
            })
    };
    let model = pick(
        &choice.model,
        &def.model,
        account_defaults.as_ref().and_then(|a| a.model.as_ref()),
    );
    let effort = pick(
        &choice.effort,
        &def.effort,
        account_defaults.as_ref().and_then(|a| a.effort.as_ref()),
    );
    let say = |what: &str, v: &Option<(String, String)>| match v {
        Some((value, why)) => format!("{what}: {value} ({why})"),
        None => format!("{what}: Claude Code's default"),
    };
    lines.push(format!(
        "{}; {}",
        say("Model", &model),
        say("effort", &effort)
    ));
    Ok(ClaudeChoice {
        login,
        model: model.map(|(v, _)| v),
        effort: effort.map(|(v, _)| v),
        lines,
    })
}

#[allow(clippy::too_many_arguments)]
fn claude_args(
    def: &AgentDef,
    model: Option<&str>,
    effort: Option<&str>,
    prompt: &str,
    plugins: &[PathBuf],
    settings: &Path,
    mcp: Option<&Path>,
    work: &Path,
    allowed: &str,
    disallowed: &str,
) -> super::guard::Launch {
    super::guard::Launch {
        prompt: prompt.into(),
        resume: None,
        model: model.map(String::from),
        effort: effort.map(String::from),
        settings: settings.to_string_lossy().into_owned(),
        mcp: mcp.map(Path::to_path_buf),
        plugins: plugins.to_vec(),
        mode: super::guard::Mode::AcceptEdits,
        tools: None,
        add_dirs: vec![work.to_path_buf()],
        allowed: allowed.into(),
        disallowed: disallowed.into(),
        system_prompt: None,
        max_turns: Some(def.max_turns),
        partial_messages: false,
    }
}

struct Outcome {
    code: i32,
    is_error: bool,
    cost: Option<f64>,
    turns: Option<u64>,
    /// `{tool, input}` for each refused call, from the result.
    refusals: Vec<Value>,
    /// When the account's rate limit resets, if a request was rejected.
    rate_limited: Option<i64>,
    session_id: Option<String>,
}

/// Runs Claude Code, logging its `stream-json` and printing each tool call
/// as it happens.
fn run_claude(
    setup: &Setup,
    cwd: &Path,
    args: &[String],
    login: &Login,
    log: &Path,
    only_named: bool,
    out: &mut dyn Write,
) -> Result<Outcome, String> {
    let mut cmd = Command::new(&setup.claude);
    cmd.args(args)
        .current_dir(cwd)
        // The runner's environment (the login shell's) with the guardrails'
        // changes and the chosen login.
        .env_clear()
        .envs(super::guard::env(std::env::vars(), login))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Couldn't start Claude Code: {e}"))?;
    let stderr = child.stderr.take();
    let errors = std::thread::spawn(move || {
        let mut lines = Vec::new();
        if let Some(e) = stderr {
            for line in BufReader::new(e).lines().map_while(Result::ok) {
                lines.push(line);
            }
        }
        lines
    });

    let mut lines = LogLines::new(log, only_named)?;
    if let Some(stdout) = child.stdout.take() {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            lines.handle(&line, out);
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let mut outcome = lines.finish(errors.join().unwrap_or_default(), out);
    outcome.code = status.code().unwrap_or(1);
    Ok(outcome)
}

/// The run's session log as Claude Code's `stream-json`, written as it
/// arrives, with each tool call printed and the result read.
struct LogLines {
    file: fs::File,
    only_named: bool,
    outcome: Outcome,
    /// Refused sub-agents: error results, not permission denials.
    refused_agents: Vec<Value>,
}

impl LogLines {
    fn new(log: &Path, only_named: bool) -> Result<Self, String> {
        let file = fs::File::create(log).map_err(|e| e.to_string())?;
        let _ = fs::set_permissions(log, fs::Permissions::from_mode(0o600));
        Ok(LogLines {
            file,
            only_named,
            outcome: Outcome {
                code: 1,
                is_error: false,
                cost: None,
                turns: None,
                refusals: Vec::new(),
                rate_limited: None,
                session_id: None,
            },
            refused_agents: Vec::new(),
        })
    }

    fn handle(&mut self, line: &str, out: &mut dyn Write) {
        let _ = writeln!(self.file, "{line}");
        if let Some(resets) = crate::runs::slots::rejected_until(line) {
            self.outcome.rate_limited = Some(resets);
            let _ = writeln!(
                out,
                "  The account hit its rate limit; it resets at {}.",
                super::connect::iso_utc(resets)
            );
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            let _ = writeln!(out, "{line}");
            return;
        };
        if self.outcome.session_id.is_none()
            && let Some(s) = v["session_id"].as_str()
        {
            self.outcome.session_id = Some(s.to_string());
        }
        match v["type"].as_str() {
            Some("assistant") => {
                let indent = if v["parent_tool_use_id"].is_string() {
                    "    "
                } else {
                    "  "
                };
                for b in v["message"]["content"].as_array().into_iter().flatten() {
                    if b["type"] == "tool_use" {
                        let name = b["name"].as_str().unwrap_or("?");
                        let summary = crate::agentlogs::summarise(name, &b["input"]);
                        let _ = writeln!(out, "{indent}{name} {summary}");
                    }
                }
            }
            Some("system") if self.only_named && v["subtype"] == "init" => {
                let unknown = unblocked_agents(&v["agents"]);
                if !unknown.is_empty() {
                    let _ = writeln!(
                        out,
                        "Sub-agents not refused (neither named here nor built in): {}",
                        unknown.join(", ")
                    );
                }
            }
            Some("user") => {
                for b in v["message"]["content"].as_array().into_iter().flatten() {
                    if let Some(t) = crate::agentlogs::denied_agent_type(b) {
                        let _ = writeln!(out, "  Agent {t}: refused, not a named sub-agent");
                        self.refused_agents
                            .push(json!({ "tool": "Agent", "input": { "subagent_type": t } }));
                    }
                }
            }
            Some("result") => {
                self.outcome.is_error = v["is_error"].as_bool().unwrap_or(false);
                self.outcome.cost = v["total_cost_usd"].as_f64();
                self.outcome.turns = v["num_turns"].as_u64();
                // Each result lists the denials since the one before.
                let denials: Vec<Value> = v["permission_denials"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|d| json!({ "tool": d["tool_name"], "input": d["tool_input"] }))
                    .chain(self.refused_agents.drain(..))
                    .collect();
                self.outcome.refusals.extend(denials);
            }
            _ => {}
        }
        let _ = out.flush();
    }

    /// Writes what the harness printed to stderr, and returns the outcome.
    fn finish(mut self, errors: Vec<String>, out: &mut dyn Write) -> Outcome {
        for line in errors {
            let _ = writeln!(self.file, "{line}");
            let _ = writeln!(out, "{line}");
        }
        self.outcome
    }
}

/// Runs pi (`pi.rs`), translating its JSON events into the same log.
fn run_pi(
    setup: &Setup,
    cwd: &Path,
    args: &[String],
    login: &Login,
    log: &Path,
    out: &mut dyn Write,
) -> Result<Outcome, String> {
    let mut cmd = Command::new(&setup.pi);
    cmd.args(args)
        .current_dir(cwd)
        .env("PI_OFFLINE", "1")
        // For pi-claude-code's Claude Code child; pi's own commands go
        // through DevSpace's extension, which strips secrets itself.
        .env(SCRUB_ENV, "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for k in RUN_CHOICE_ENV {
        cmd.env_remove(k);
    }
    match login {
        Login::DevSpace { token, config, .. } => {
            // pi-claude-code's Claude Code child reads the token from the
            // environment it inherits, and the config folder from this.
            cmd.env(TOKEN_ENV, token)
                .env("PI_CLAUDE_CODE_CONFIG_DIR", config)
                .env_remove("ANTHROPIC_API_KEY")
                .env_remove("ANTHROPIC_AUTH_TOKEN");
        }
        Login::Folder { dir, .. } => {
            // pi-claude-code passes it to Claude Code as CLAUDE_CONFIG_DIR.
            cmd.env("PI_CLAUDE_CODE_CONFIG_DIR", dir);
        }
        Login::Normal => {}
    }
    let mut child = cmd.spawn().map_err(|e| format!("Couldn't start pi: {e}"))?;
    let stderr = child.stderr.take();
    let errors = std::thread::spawn(move || {
        stderr
            .map(|e| BufReader::new(e).lines().map_while(Result::ok).collect())
            .unwrap_or_default()
    });
    let mut lines = LogLines::new(log, false)?;
    let mut translator = super::pi::Translator::default();
    let mut settled = false;
    if let Some(stdout) = child.stdout.take() {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            let Ok(event) = serde_json::from_str::<Value>(&line) else {
                lines.handle(&line, out);
                continue;
            };
            settled |= event["type"] == "agent_settled";
            for v in translator.line(&event) {
                lines.handle(&v.to_string(), out);
            }
        }
    }
    if !settled {
        lines.handle(&translator.result().to_string(), out);
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let mut outcome = lines.finish(errors.join().unwrap_or_default(), out);
    outcome.code = status.code().unwrap_or(1);
    Ok(outcome)
}

/// What a pi run needs: DevSpace's sandbox profile and extension, written
/// for this run, and pi's command line.
#[allow(clippy::too_many_arguments)]
fn pi_setup(
    setup: &Setup,
    def: &AgentDef,
    agent: &Found,
    work: &Path,
    cwd: &Path,
    report: &Path,
    deny: &[String],
    plugin_dirs: &[PathBuf],
    prompt: &str,
    model: &str,
    effort: Option<&str>,
    cleanup: &mut Cleanup,
    out: &mut dyn Write,
) -> Result<Vec<String>, String> {
    let home = crate::paths::home_dir();
    let claude_code = setup.pi_claude_code.clone();
    if !claude_code.is_file() {
        return Err("The pi harness needs pi-claude-code: pi install https://github.com/earendil-works/pi-claude-code".into());
    }
    let pid = std::process::id();
    let profile = work.join(format!(".sandbox-{pid}.sb"));
    let extension = work.join(format!(".pi-{pid}.ts"));
    cleanup.0.push(profile.clone());
    cleanup.0.push(extension.clone());
    // The report's folder always; the worktree only for agents that edit it.
    let mut writable = vec![report.parent().unwrap_or(work).to_path_buf()];
    let edits = def.permissions == Permissions::Edit && def.workspace != Workspace::ReadOnly;
    if edits || def.workspace == Workspace::None {
        writable.push(cwd.to_path_buf());
    }
    let io = |e: std::io::Error| e.to_string();
    fs::write(&profile, super::sandbox::profile(deny, &writable, &home)).map_err(io)?;
    fs::write(
        &extension,
        super::pi::extension(&profile, deny, &writable, cwd),
    )
    .map_err(io)?;
    let say = |out: &mut dyn Write, line: &str| {
        let _ = writeln!(out, "{line}");
    };
    say(
        out,
        "Harness: pi, through Claude Code on the Claude account above; its commands run in DevSpace's sandbox (no network), without any secret-looking variable.",
    );
    if !def.during().is_empty() {
        say(
            out,
            "Note: connector reads during the run aren't available with pi yet; Before reads are.",
        );
    }
    if agent.dir.join("subagents").is_dir() || def.only_named_subagents {
        say(out, "Note: sub-agents aren't loaded with pi.");
    }
    let skills: Vec<PathBuf> = plugin_dirs
        .iter()
        .map(|d| d.join("skills"))
        .filter(|d| d.is_dir())
        .collect();
    Ok(super::pi::args(
        def,
        model,
        effort,
        &[claude_code, extension],
        &skills,
        &prompt.replacen("/devspace-agent:", "/skill:", 1),
    ))
}

/// The sub-agents Claude Code offers (its `init` event's `agents`) that a
/// run with only named sub-agents doesn't refuse and didn't name: neither a
/// plugin's (`plugin:name`) nor built in, e.g. one from the login's own folder.
fn unblocked_agents(agents: &Value) -> Vec<String> {
    agents
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|a| !a.contains(':') && !BUILTIN_AGENTS.contains(a))
        .map(String::from)
        .collect()
}

/// `field: value` lines at the top of a report, before its first blank line
/// or heading (YAML front matter's `---` fences are skipped).
pub fn report_fields(text: &str) -> BTreeMap<String, String> {
    let mut fields = BTreeMap::new();
    for line in text.lines().map(str::trim) {
        if line == "---" {
            continue;
        }
        if line.is_empty() || line.starts_with('#') {
            if fields.is_empty() {
                continue;
            }
            break;
        }
        let Some((k, v)) = line.split_once(':') else {
            break;
        };
        let k = k.trim().trim_matches('*').trim().to_lowercase();
        if k.is_empty() || k.contains(' ') {
            break;
        }
        fields.insert(k, v.trim().to_string());
    }
    fields
}

pub fn mentions_ai(text: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\b(claude|anthropic|co-authored-by|generated with|ai|llm)\b")
            .expect("valid regex")
    })
    .is_match(text)
}

/// Keeps an earlier report as `name.roundN.md`, as the hand-written agents
/// do. Returns N, when there was a report to keep.
pub(super) fn keep_earlier_round(report: &Path) -> Option<u32> {
    if !report.is_file() {
        return None;
    }
    let n = next_round(report);
    fs::rename(report, round_path(report, n)).ok().map(|_| n)
}

/// The round an earlier report would be kept as: the first N with no
/// `name.roundN.md`.
pub(super) fn next_round(report: &Path) -> u32 {
    let mut n = 1;
    while round_path(report, n).exists() {
        n += 1;
    }
    n
}

/// `name.md` → `name.roundN.md`.
pub(super) fn round_path(report: &Path, n: u32) -> PathBuf {
    PathBuf::from(format!(
        "{}.round{n}.md",
        report.with_extension("").display()
    ))
}

/// Removes plugin, settings and MCP files left by runs that were killed.
fn clean_leftovers(work: &Path) {
    let Ok(entries) = fs::read_dir(work) else {
        return;
    };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let pid = name
            .strip_prefix(".plugin-")
            .or_else(|| name.strip_prefix(".plugins-"))
            .or_else(|| {
                name.strip_prefix(".settings-")
                    .or_else(|| name.strip_prefix(".mcp-"))
                    .and_then(|n| n.strip_suffix(".json"))
            })
            .or_else(|| {
                name.strip_prefix(".pi-")
                    .and_then(|n| n.strip_suffix(".ts"))
            })
            .or_else(|| {
                name.strip_prefix(".sandbox-")
                    .and_then(|n| n.strip_suffix(".sb"))
            })
            .and_then(|p| p.parse::<i32>().ok());
        if let Some(pid) = pid
            && !alive(pid)
        {
            let _ = fs::remove_dir_all(e.path());
            let _ = fs::remove_file(e.path());
        }
    }
}

fn alive(pid: i32) -> bool {
    // SAFETY: signal 0 only checks that the process exists.
    pid > 0 && unsafe { libc::kill(pid, 0) } == 0
}

struct Cleanup(Vec<PathBuf>);

impl Drop for Cleanup {
    fn drop(&mut self) {
        for p in &self.0 {
            let _ = fs::remove_dir_all(p);
            let _ = fs::remove_file(p);
        }
    }
}

/// A lock folder holding the pid of the run that has it. A lock whose run is
/// gone is taken over.
struct Lock(PathBuf);

impl Lock {
    fn take(path: &Path) -> Result<Lock, String> {
        for _ in 0..3 {
            match fs::create_dir(path) {
                Ok(()) => {
                    let _ = fs::write(path.join("pid"), std::process::id().to_string());
                    return Ok(Lock(path.to_path_buf()));
                }
                Err(_) => {
                    let pid = fs::read_to_string(path.join("pid"))
                        .ok()
                        .and_then(|p| p.trim().parse::<i32>().ok());
                    match pid {
                        Some(pid) if alive(pid) => return Err(format!("pid {pid}")),
                        _ => {
                            let _ = fs::remove_dir_all(path);
                        }
                    }
                }
            }
        }
        Err(format!("its lock at {} can't be taken", path.display()))
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// `20261104-0910`, local time, for log names like the tools'.
pub(super) fn chrono_stamp() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as libc::time_t)
        .unwrap_or(0);
    // SAFETY: localtime_r writes only into the struct we pass.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&now, &mut tm) };
    format!(
        "{:04}{:02}{:02}-{:02}{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    const TOKEN: &str = "tok-secret-0123456789";

    fn script(path: &Path, body: &str) {
        fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn git(dir: &Path, args: &[&str]) {
        let ok = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@t")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@t")
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "git {args:?}");
    }

    /// A project with one agent, a client, a repository with an origin, and
    /// stand-ins for gh, curl and claude that record what they were given.
    struct World {
        _tmp: tempfile::TempDir,
        dir: PathBuf,
        manifest: PathBuf,
        setup: Setup,
    }

    fn world(agent_json: &str) -> World {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().canonicalize().unwrap();
        let agent = dir.join("agents/triage");
        fs::create_dir_all(agent.join("subagents")).unwrap();
        fs::write(agent.join("agent.json"), agent_json).unwrap();
        fs::write(agent.join("SKILL.md"), "Find the cause.\n").unwrap();
        fs::write(
            agent.join("subagents/code-reader.md"),
            "---\nname: code-reader\n---\nRead code.\n",
        )
        .unwrap();

        let home = dir.join("tools/pickup");
        fs::create_dir_all(home.join("clients")).unwrap();
        fs::create_dir_all(home.join("accounts/work")).unwrap();
        fs::write(home.join("env"), "JIRA_EMAIL=me@example.com\n").unwrap();

        let origin = dir.join("origin.git");
        let seed = dir.join("seed");
        fs::create_dir_all(&seed).unwrap();
        git(&seed, &["init", "-q", "-b", "main"]);
        fs::create_dir_all(seed.join("src")).unwrap();
        fs::write(seed.join("src/a.ts"), "export const a = 1;\n").unwrap();
        git(&seed, &["add", "."]);
        git(&seed, &["commit", "-qm", "first"]);
        git(
            &dir,
            &[
                "clone",
                "-q",
                "--bare",
                &seed.to_string_lossy(),
                &origin.to_string_lossy(),
            ],
        );
        let repo = dir.join("repo");
        git(
            &dir,
            &[
                "clone",
                "-q",
                &origin.to_string_lossy(),
                &repo.to_string_lossy(),
            ],
        );

        fs::write(
            home.join("clients/acme.env"),
            format!(
                "JIRA_URL=https://acme.example\nJIRA_API_TOKEN={TOKEN}\nREPO_DIR={}\nCLAUDE_ACCOUNT=work\n",
                repo.display()
            ),
        )
        .unwrap();

        let manifest = dir.join("agents.devspace.json");
        fs::write(
            &manifest,
            r#"{"id":"agents","name":"Agents","root":"agents","agents":"*/agent.json",
                "clients":["../tools/pickup/clients/*.env"],
                "configFiles":[{"path":"../tools/pickup/clients/*.env","format":"dotenv"},
                               {"path":"../tools/pickup/env","format":"dotenv"}]}"#,
        )
        .unwrap();

        let bin = dir.join("bin");
        fs::create_dir_all(&bin).unwrap();
        let rec = dir.join("rec");
        fs::create_dir_all(&rec).unwrap();
        script(
            &bin.join("gh"),
            r#"case "$*" in *defaultBranchRef.name*) echo main;; *) echo acme/shop;; esac"#,
        );
        script(
            &bin.join("curl"),
            &format!(
                r#"cat >> "{rec}/curl-stdin"; echo "$*" >> "{rec}/curl-args"
case "$*" in
  *"/issue/"*) printf '%s' '{{"key":"DE-1","fields":{{"summary":"Total wrong","attachment":[{{"filename":"shot.png","mimeType":"image/png","size":3,"content":"https://acme.example/a/1"}},{{"filename":"notes.pdf","mimeType":"application/pdf","size":3,"content":"https://acme.example/a/2"}}]}}}}' ;;
  *) printf 'PNG' ;;
esac"#,
                rec = rec.display()
            ),
        );
        script(
            &bin.join("claude"),
            &format!(
                r#"for a in "$@"; do echo "$a"; done > "{rec}/claude-args"
prev=""; for a in "$@"; do [ "$prev" = "--mcp-config" ] && cp "$a" "{rec}/mcp.json"; [ "$prev" = "--plugin-dir" ] && (cd "$a" && find . -type f | sort) >> "{rec}/plugin-files"; [ "$prev" = "--plugin-dir" ] && [ -f "$a/skills/triage/SKILL.md" ] && cp "$a/skills/triage/SKILL.md" "{rec}/skill.md"; prev="$a"; done
echo "$ENABLE_CLAUDEAI_MCP_SERVERS $CLAUDE_CONFIG_DIR" > "{rec}/claude-env"
echo "scrub=$CLAUDE_CODE_SUBPROCESS_ENV_SCRUB token=${{CLAUDE_CODE_OAUTH_TOKEN-unset}} account=${{CLAUDE_ACCOUNT-unset}}" > "{rec}/claude-auth"
pwd > "{rec}/claude-cwd"
report=$(printf '%s' "$2" | sed -E 's/.*report="([^"]*)".*/\1/')
printf 'size: S\ncause: Rounding before the discount\n\n## Summary\nIt rounds.\n' > "$report"
echo '{{"type":"assistant","message":{{"id":"m1","content":[{{"type":"tool_use","id":"t1","name":"Read","input":{{"file_path":"src/a.ts"}}}}],"usage":{{"input_tokens":5}}}},"parent_tool_use_id":null,"timestamp":"2026-11-04T10:00:00.000Z"}}'
echo '{{"type":"result","subtype":"success","is_error":false,"total_cost_usd":0.42,"num_turns":3}}'"#,
                rec = rec.display()
            ),
        );
        let setup = Setup {
            claude: bin.join("claude"),
            devspace: bin.join("DevSpace"),
            plugins: dir.join("plugin-store"),
            versions: dir.join("versions"),
            pi: bin.join("pi"),
            pi_claude_code: bin.join("pi-claude-code.ts"),
            gh: bin.join("gh"),
            curl: bin.join("curl"),
            git: "git".into(),
            worktrees: dir.join("worktrees"),
            dry_run: false,
            full: false,
            revise: false,
            run_dir: None,
            resume: None,
            choice: RunChoice::default(),
        };
        World {
            _tmp: tmp,
            dir,
            manifest,
            setup,
        }
    }

    fn args(w: &World, target: Option<&str>) -> Args {
        Args {
            agent: "triage".into(),
            manifest: w.manifest.clone(),
            client: "ACME".into(),
            target: target.map(String::from),
            inputs: BTreeMap::new(),
        }
    }

    fn read(w: &World, name: &str) -> String {
        fs::read_to_string(w.dir.join("rec").join(name)).unwrap_or_default()
    }

    #[test]
    fn runs_an_agent_with_every_guardrail() {
        let w = world(r#"{"name":"Triage","reportFields":["size","cause"],"maxTurns":12}"#);
        let mut out = Vec::new();
        let code = run(&args(&w, Some("de-1")), &w.setup, &mut out).unwrap();
        let out = String::from_utf8(out).unwrap();
        assert_eq!(code, 0, "{out}");

        // The ticket and its one image, fetched with the token on stdin only.
        assert!(out.contains("Fetching DE-1 from Jira"), "{out}");
        assert!(out.contains("1 image"), "{out}");
        let work = w.dir.join("agents/triage/out");
        assert!(work.join("tickets/DE-1.json").is_file());
        assert_eq!(
            fs::read(work.join("tickets/DE-1/shot.png")).unwrap(),
            b"PNG"
        );
        assert!(!work.join("tickets/DE-1/notes.pdf").exists());
        assert!(read(&w, "curl-stdin").contains(&format!("me@example.com:{TOKEN}")));
        assert!(!read(&w, "curl-args").contains(TOKEN));

        // A detached, read-only worktree in the worktrees folder.
        let wt = w.dir.join("worktrees/triage/acme__shop-DE-1");
        assert!(wt.join("src/a.ts").is_file());
        assert_eq!(read(&w, "claude-cwd").trim(), wt.to_string_lossy());

        // Claude Code with no MCP, the account's login, and the guardrails.
        assert_eq!(
            read(&w, "claude-env").trim(),
            format!(
                "false {}",
                w.dir.join("tools/pickup/accounts/work").display()
            )
        );
        let claude: Vec<String> = read(&w, "claude-args").lines().map(String::from).collect();
        let after = |flag: &str| {
            claude
                .iter()
                .position(|a| a == flag)
                .map(|i| claude[i + 1].clone())
                .unwrap()
        };
        assert!(claude.contains(&"--strict-mcp-config".to_string()));
        assert_eq!(
            after("--setting-sources"),
            "user",
            "never the worktree's own settings"
        );
        assert_eq!(
            read(&w, "claude-auth").trim(),
            "scrub=1 token=unset account=unset"
        );
        assert!(
            out.contains("Claude account: work (login.sh's, from the client's settings)"),
            "{out}"
        );
        assert!(out.contains("Model: Claude Code's default; effort: Claude Code's default"));
        assert_eq!(after("--max-turns"), "12");
        assert_eq!(after("--output-format"), "stream-json");
        assert!(!after("--allowedTools").contains("Edit"));
        let denied = after("--disallowedTools");
        for d in [
            "WebFetch",
            "ScheduleWakeup",
            "/tools/pickup/clients/*.env)",
            "/tools/pickup/accounts/**)",
        ] {
            assert!(denied.contains(d), "{d} not in {denied}");
        }
        assert!(
            claude[1].starts_with("/devspace-agent:triage ticket=\""),
            "{}",
            claude[1]
        );
        assert!(claude[1].contains(" fields=\"size,cause\""));
        assert!(!claude.iter().any(|a| a.contains(TOKEN)));

        // Its tool calls and outcome in the output, and the report's fields.
        assert!(out.contains("  Read src/a.ts"), "{out}");
        assert!(out.contains("size: S") && out.contains("cause: Rounding before the discount"));
        assert!(out.contains("$0.42") && out.contains("3 turns"), "{out}");
        assert_eq!(fs::read_dir(work.join("logs")).unwrap().count(), 1);

        // Nothing left behind: no settings, plugin or lock.
        let leftovers: Vec<_> = fs::read_dir(&work)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with('.'))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
        assert_eq!(fs::read_dir(work.join("locks")).unwrap().count(), 0);
        assert!(!out.contains(TOKEN));

        // A second run keeps the first report as an earlier round, and a copy
        // of its own report with the run.
        let run_dir = w.dir.join("runs/r2");
        fs::create_dir_all(&run_dir).unwrap();
        fs::write(run_dir.join("output.log"), "").unwrap();
        let mut w = w;
        w.setup.run_dir = Some(run_dir.clone());
        let mut out = Vec::new();
        run(&args(&w, Some("DE-1")), &w.setup, &mut out).unwrap();
        assert!(work.join("reports/acme__shop-DE-1.round1.md").is_file());
        let copy = run_dir.join(RUN_REPORT);
        assert!(fs::read_to_string(&copy).unwrap().starts_with("size: S"));
        assert_eq!(
            fs::metadata(&copy).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(!run_dir.join(".report.md.tmp").exists());

        // Never into a folder that isn't a run's.
        let elsewhere = w.dir.join("elsewhere");
        fs::create_dir_all(&elsewhere).unwrap();
        w.setup.run_dir = Some(elsewhere.clone());
        let mut out = Vec::new();
        run(&args(&w, Some("DE-1")), &w.setup, &mut out).unwrap();
        assert!(!elsewhere.join(RUN_REPORT).exists());
        assert!(
            String::from_utf8(out)
                .unwrap()
                .contains("Couldn't keep a copy with the run")
        );
    }

    #[test]
    fn the_plugin_carries_the_skill_subagents_and_extra_skills() {
        let tmp = tempfile::tempdir().unwrap();
        let a = tmp.path().join("agents/triage");
        fs::create_dir_all(a.join("subagents")).unwrap();
        fs::create_dir_all(a.join("skills")).unwrap();
        fs::write(a.join("agent.json"), r#"{"name":"Triage"}"#).unwrap();
        fs::write(a.join("SKILL.md"), "# Triage\n").unwrap();
        fs::write(a.join("subagents/checker.md"), "---\nname: checker\n---\n").unwrap();
        fs::write(a.join("skills/house-style.md"), "# Style\n").unwrap();
        fs::write(a.join("skills/Not Slug.md"), "x").unwrap();
        fs::write(a.join("skills/triage.md"), "would replace the main skill").unwrap();
        // Shared skills beside the agents: each agent gets them, its own
        // skill of the same name winning.
        let shared = tmp.path().join("agents/skills");
        fs::create_dir_all(&shared).unwrap();
        fs::write(shared.join("tone.md"), "# Tone\n").unwrap();
        fs::write(shared.join("house-style.md"), "# Shared style\n").unwrap();
        fs::write(shared.join("README.md"), "how to write your own").unwrap();
        let (found, _) = find(&tmp.path().join("agents"), "*/agent.json");
        let plugin = tmp.path().join("plugin");
        write_plugin(&found[0], &plugin).unwrap();

        let main = fs::read_to_string(plugin.join("skills/triage/SKILL.md")).unwrap();
        assert!(main.starts_with("---\nname: triage\n") && main.ends_with("# Triage\n"));
        assert!(plugin.join("agents/checker.md").is_file());
        assert_eq!(
            fs::read_to_string(plugin.join("skills/house-style/SKILL.md")).unwrap(),
            "# Style\n"
        );
        assert_eq!(
            fs::read_to_string(plugin.join("skills/tone/SKILL.md")).unwrap(),
            "# Tone\n"
        );
        let mut skills: Vec<_> = fs::read_dir(plugin.join("skills"))
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        skills.sort();
        assert_eq!(skills, ["house-style", "tone", "triage"]);
    }

    #[test]
    fn a_dry_run_prepares_everything_but_starts_no_agent() {
        let mut w = world(r#"{"name":"Triage"}"#);
        w.setup.dry_run = true;
        let mut out = Vec::new();
        let code = run(&args(&w, Some("DE-1")), &w.setup, &mut out).unwrap();
        let out = String::from_utf8(out).unwrap();
        assert_eq!(code, 0);
        assert!(out.contains("Dry run"), "{out}");
        assert!(read(&w, "claude-args").is_empty());
        assert!(w.dir.join("worktrees/triage/acme__shop-DE-1").is_dir());
        // git reads that name the worktree: 10 read rules, each quoted three ways.
        assert!(
            out.contains("git in the worktree: 30 rules by its path"),
            "{out}"
        );
    }

    #[test]
    fn allows_git_reads_that_name_the_worktree() {
        let wt = Path::new("/Users/me/Library/Application Support/DevSpace/worktrees/audit/acme");
        let def: AgentDef = serde_json::from_str(
            r#"{"name":"Audit","extraTools":["Bash(git shortlog:*)","Bash(git -C /elsewhere log:*)"]}"#,
        )
        .unwrap();
        let rules = worktree_git_rules(&allowed_tools(&def, &[]), wt);
        let p = wt.display();
        for want in [
            format!(r#"Bash(git -C "{p}" log:*)"#),
            format!("Bash(git -C '{p}' show:*)"),
            format!("Bash(git -C {p} diff:*)"),
            format!(r#"Bash(git -C "{p}" blame:*)"#),
            format!(r#"Bash(git -C "{p}" status:*)"#),
            format!(r#"Bash(git -C "{p}" grep:*)"#),
            format!(r#"Bash(git -C "{p}" ls-files:*)"#),
            format!(r#"Bash(git -C "{p}" --no-pager log:*)"#),
            // Allowed since a run: the worktree form comes with it.
            format!(r#"Bash(git -C "{p}" shortlog:*)"#),
        ] {
            assert!(rules.contains(&want), "{want} not in {rules:#?}");
        }
        assert!(!rules.iter().any(|r| r.contains("elsewhere")));
        assert!(!rules.iter().any(|r| r.contains(" commit:")), "read-only");
        // An agent that edits gets its git writes in the worktree too, as it
        // already has them there without naming it.
        let edit: AgentDef =
            serde_json::from_str(r#"{"name":"Fix","permissions":"edit"}"#).unwrap();
        assert!(
            worktree_git_rules(&allowed_tools(&edit, &[]), wt)
                .contains(&format!(r#"Bash(git -C "{p}" commit:*)"#))
        );
        // They travel in the settings file, where quotes are safe.
        let s = settings(&def, &[], wt, &[], &rules);
        assert_eq!(s["permissions"]["allow"], json!(rules));
    }

    #[test]
    fn works_on_its_own_branch_when_it_edits() {
        let w = world(r#"{"name":"Fixer","workspace":"ticket","permissions":"edit"}"#);
        let mut out = Vec::new();
        run(&args(&w, Some("DE-1")), &w.setup, &mut out).unwrap();
        let wt = w.dir.join("worktrees/triage/acme__shop-DE-1");
        let branch = Command::new("git")
            .arg("-C")
            .arg(&wt)
            .args(["rev-parse", "--abbrev-ref", "HEAD"])
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&branch.stdout).trim(),
            "agent/triage/DE-1"
        );
        let claude = read(&w, "claude-args");
        assert!(claude.contains("Edit") && claude.contains("Bash(npm:*)"));
    }

    /// A ticket run keeps the fields later pipeline steps need, and a run
    /// that resumes its session keeps the branch and the commits on it.
    #[test]
    fn keeps_its_worktree_fields_and_its_commits_when_resumed() {
        let mut w = world(r#"{"name":"Fixer","workspace":"ticket","permissions":"edit"}"#);
        let run_dir = w.dir.join("runs/r1");
        fs::create_dir_all(&run_dir).unwrap();
        fs::write(run_dir.join("output.log"), "").unwrap();
        w.setup.run_dir = Some(run_dir.clone());
        run(&args(&w, Some("DE-1")), &w.setup, &mut Vec::new()).unwrap();
        let wt = w.dir.join("worktrees/triage/acme__shop-DE-1");
        let fields: Value =
            serde_json::from_str(&fs::read_to_string(run_dir.join(RUN_FIELDS)).unwrap()).unwrap();
        assert_eq!(fields["worktree"], wt.to_string_lossy().as_ref());
        assert_eq!(fields["branch"], "agent/triage/DE-1");
        assert_eq!(fields["repo"], "acme/shop");
        assert_eq!(fields["ticketUrl"], "https://acme.example/browse/DE-1");
        assert!(!fields.to_string().contains(TOKEN));

        // The agent committed; asked for changes, the run resumes on top.
        fs::write(wt.join("fix.txt"), "fixed\n").unwrap();
        git(&wt, &["add", "fix.txt"]);
        git(
            &wt,
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "-qm",
                "DE-1: fix",
            ],
        );
        let message = w.dir.join("changes.md");
        fs::write(&message, "Add a test.").unwrap();
        w.setup.resume = Some(("sess-1".into(), message));
        let mut out = Vec::new();
        run(&args(&w, Some("DE-1")), &w.setup, &mut out).unwrap();
        assert!(String::from_utf8_lossy(&out).contains("Worktree kept"));
        let log = Command::new("git")
            .arg("-C")
            .arg(&wt)
            .args(["log", "--format=%s", "-1"])
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&log.stdout).trim(), "DE-1: fix");

        // No PR description: prFile is the runner's, and empty.
        let fields: Value =
            serde_json::from_str(&fs::read_to_string(run_dir.join(RUN_FIELDS)).unwrap()).unwrap();
        assert_eq!(fields["prFile"], "");

        // A fresh run (not resuming) starts again from origin, keeping the
        // earlier commits on a branch of their own.
        w.setup.resume = None;
        let mut out = Vec::new();
        run(&args(&w, Some("DE-1")), &w.setup, &mut out).unwrap();
        assert!(
            String::from_utf8_lossy(&out).contains("commits are kept on agent/triage/DE-1-kept-")
        );
        let log = Command::new("git")
            .arg("-C")
            .arg(&wt)
            .args(["log", "--format=%s", "-1"])
            .output()
            .unwrap();
        assert_ne!(String::from_utf8_lossy(&log.stdout).trim(), "DE-1: fix");
        let kept = Command::new("git")
            .arg("-C")
            .arg(&wt)
            .args([
                "log",
                "--format=%s",
                "-1",
                "--branches=agent/triage/DE-1-kept-*",
            ])
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&kept.stdout).trim(), "DE-1: fix");
    }

    #[test]
    fn gives_the_agent_its_connectors_and_nothing_else() {
        let w = world(r#"{"name":"Triage","connectors":["jiraIssue","githubPr"]}"#);
        let mut out = Vec::new();
        let code = run(&args(&w, Some("DE-1")), &w.setup, &mut out).unwrap();
        assert_eq!(code, 0, "{}", String::from_utf8_lossy(&out));

        let claude = read(&w, "claude-args");
        let lines: Vec<&str> = claude.lines().collect();
        assert!(lines.contains(&"--mcp-config") && lines.contains(&"--strict-mcp-config"));
        let allowed = lines[lines.iter().position(|l| *l == "--allowedTools").unwrap() + 1];
        assert!(allowed.contains("mcp__devspace__jira_issue"));
        assert!(allowed.contains("mcp__devspace__github_pr"));
        assert!(!allowed.contains("figma"));

        let mcp: Value = serde_json::from_str(&read(&w, "mcp.json")).unwrap();
        let servers = mcp["mcpServers"].as_object().unwrap();
        assert_eq!(servers.keys().collect::<Vec<_>>(), ["devspace"]);
        let server = &servers["devspace"];
        assert_eq!(
            server["command"],
            w.setup.devspace.to_string_lossy().as_ref()
        );
        let a: Vec<&str> = server["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert_eq!(a[0], "__connector");
        assert!(a.windows(2).any(|p| p == ["--reads", "jiraIssue,githubPr"]));
        assert!(a.windows(2).any(|p| p == ["--repo", "acme/shop"]));
        assert!(a.windows(2).any(|p| p == ["--client", "ACME"]));
        // The config names the client; the connector reads its tokens itself.
        assert!(!mcp.to_string().contains(TOKEN));
        // Nothing left behind once the run ends.
        let left: Vec<_> = fs::read_dir(w.dir.join("agents/triage/out"))
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with(".mcp-"))
            .collect();
        assert!(left.is_empty());
    }

    #[test]
    fn loads_only_the_ticked_parts_of_a_pinned_plugin() {
        let w = world(
            r#"{"name":"Triage","plugins":[{"name":"kit","only":["skills/tdd","agents/reviewer"],"tools":["skills/tdd/check.cjs"]}]}"#,
        );
        let commit = "c".repeat(40);
        fs::write(
            w.dir.join("agents/plugins.json"),
            format!(r#"{{"plugins":[{{"name":"kit","repo":"acme/kit","path":".","commit":"{commit}"}}]}}"#),
        )
        .unwrap();
        let kit = w.setup.plugins.join("kit").join(&commit);
        for (path, text) in [
            (
                ".claude-plugin/plugin.json",
                r#"{"name":"kit","hooks":"./hooks/hooks.json"}"#,
            ),
            ("skills/tdd/SKILL.md", "Test first, then run check.cjs."),
            ("skills/tdd/check.cjs", "'use strict';"),
            ("skills/tdd/check.test.cjs", "test"),
            ("skills/babysit/SKILL.md", "Watch CI."),
            ("agents/reviewer.md", "Review."),
            ("hooks/hooks.json", "{}"),
        ] {
            fs::create_dir_all(kit.join(path).parent().unwrap()).unwrap();
            fs::write(kit.join(path), text).unwrap();
        }
        let mut out = Vec::new();
        let code = run(&args(&w, Some("DE-1")), &w.setup, &mut out).unwrap();
        let out = String::from_utf8_lossy(&out);
        assert_eq!(code, 0, "{out}");
        assert!(out.contains("Plugins: kit (2)"));

        let claude = read(&w, "claude-args");
        assert_eq!(claude.lines().filter(|l| *l == "--plugin-dir").count(), 2);
        let files = read(&w, "plugin-files");
        assert!(files.contains("./skills/tdd/SKILL.md"));
        assert!(files.contains("./agents/reviewer.md"));
        assert!(!files.contains("babysit"));
        assert!(!files.contains("hooks"));

        // Its ticked script: allowed by this run's exact path with node, and
        // named in its skill; the test beside it isn't allowed.
        assert!(
            out.contains("Plugin scripts: kit/skills/tdd/check.cjs"),
            "{out}"
        );
        let lines: Vec<&str> = claude.lines().collect();
        let allowed = lines[lines.iter().position(|l| *l == "--allowedTools").unwrap() + 1];
        let rule = allowed
            .split(',')
            .find(|r| r.ends_with("/kit/skills/tdd/check.cjs:*)"))
            .expect("the script is allowed");
        assert!(rule.starts_with("Bash(node /"), "{rule}");
        assert!(rule.contains("/agents/triage/out/.plugins-"), "{rule}");
        assert!(!allowed.contains("check.test.cjs"));
        assert!(!allowed.split(',').any(|r| r == "Bash(node:*)"));
        let skill = read(&w, "skill.md");
        assert!(skill.contains("## Scripts from plugins"), "{skill}");
        assert!(skill.contains("/kit/skills/tdd/check.cjs` (kit, skills/tdd/check.cjs)"));
        // The run's copy is gone afterwards; the store is untouched.
        assert!(
            !fs::read_dir(w.dir.join("agents/triage/out"))
                .unwrap()
                .flatten()
                .any(|e| e.file_name().to_string_lossy().starts_with(".plugins-"))
        );
        assert!(kit.join("hooks/hooks.json").is_file());

        // A script the plugin doesn't have stops the run before it starts.
        let agent_json = w.dir.join("agents/triage/agent.json");
        fs::write(
            &agent_json,
            r#"{"name":"Triage","plugins":[{"name":"kit","tools":["skills/tdd/gone.cjs"]}]}"#,
        )
        .unwrap();
        let mut out = Vec::new();
        let err = run(&args(&w, Some("DE-1")), &w.setup, &mut out).unwrap_err();
        assert!(err.contains("has no script `skills/tdd/gone.cjs`"), "{err}");

        // A plugin that isn't in the library stops the run before it starts.
        fs::write(w.dir.join("agents/plugins.json"), r#"{"plugins":[]}"#).unwrap();
        let mut out = Vec::new();
        let err = run(&args(&w, Some("DE-1")), &w.setup, &mut out).unwrap_err();
        assert!(err.contains("isn't in the library"), "{err}");
    }

    #[test]
    fn gives_the_agent_its_tools_by_exact_path() {
        let w = world(r#"{"name":"Triage","tools":["routes.sh","broken.py"]}"#);
        let tools = w.dir.join("agents/tools");
        fs::create_dir_all(&tools).unwrap();
        fs::write(
            tools.join("routes.sh"),
            "#!/bin/sh\n# description: Lists the routes.\n# usage: [dir]\necho ok\n",
        )
        .unwrap();
        fs::write(tools.join("broken.py"), "print('x')\n").unwrap();
        let mut out = Vec::new();
        let code = run(&args(&w, Some("DE-1")), &w.setup, &mut out).unwrap();
        let out = String::from_utf8_lossy(&out);
        assert_eq!(code, 0, "{out}");
        assert!(out.contains("Tools: routes.sh"));
        assert!(out.contains("broken.py has no #! line"));

        let claude = read(&w, "claude-args");
        let lines: Vec<&str> = claude.lines().collect();
        let allowed = lines[lines.iter().position(|l| *l == "--allowedTools").unwrap() + 1];
        let rule = allowed
            .split(',')
            .find(|r| r.ends_with("/tools/routes.sh:*)"))
            .expect("the tool is allowed");
        assert!(rule.starts_with("Bash(/"), "{rule}");
        assert!(!allowed.split(',').any(|r| r == "Bash" || r == "Bash(*)"));
        assert!(!allowed.contains("broken.py"));
        let skill = read(&w, "skill.md");
        assert!(skill.contains("## Your tools"));
        assert!(skill.contains("/tools/routes.sh [dir]`: Lists the routes."));
    }

    #[test]
    fn runs_an_agent_on_pi_inside_devspaces_sandbox() {
        let w = world(r#"{"name":"Triage","harness":"pi","reportFields":["size"]}"#);
        let rec = w.dir.join("rec");
        fs::write(&w.setup.pi_claude_code, "// stand-in").unwrap();
        script(
            &w.setup.pi,
            &format!(
                r#"for a in "$@"; do echo "$a"; done > "{rec}/pi-args"
echo "$PI_CLAUDE_CODE_CONFIG_DIR" > "{rec}/pi-env"
echo "scrub=$CLAUDE_CODE_SUBPROCESS_ENV_SCRUB token=${{CLAUDE_CODE_OAUTH_TOKEN-unset}}" > "{rec}/pi-auth"
prev=""; for a in "$@"; do [ "$prev" = "--extension" ] && cp "$a" "{rec}/ext-$(basename "$a")"; prev="$a"; done
report=$(printf '%s' "${{@: -1}}" | sed -E 's/.*report="([^"]*)".*/\1/')
printf 'size: S\n' > "$report"
echo '{{"type":"session","id":"p1","timestamp":"2026-11-05T10:00:00.000Z"}}'
echo '{{"type":"message_end","message":{{"role":"assistant","model":"opus","timestamp":1762336800000,"usage":{{"input":1,"output":1,"cacheRead":0,"cacheWrite":0,"cost":{{"total":0.3}}}},"stopReason":"toolUse","content":[{{"type":"toolCall","id":"c1","name":"bash","arguments":{{"command":"ls"}}}}]}}}}'
echo '{{"type":"message_end","message":{{"role":"toolResult","toolCallId":"c1","isError":false,"content":"a.ts","timestamp":1762336801000}}}}'
echo '{{"type":"agent_settled","aborted":false}}'"#,
                rec = rec.display()
            ),
        );
        let mut out = Vec::new();
        let code = run(&args(&w, Some("DE-1")), &w.setup, &mut out).unwrap();
        let out = String::from_utf8_lossy(&out);
        assert_eq!(code, 0, "{out}");
        assert!(out.contains("Harness: pi"));
        assert!(out.contains("  Bash ls"), "the tool call is printed: {out}");
        assert!(out.contains("$0.30"));
        assert!(
            !w.dir.join("rec/claude-args").exists(),
            "Claude Code isn't run"
        );

        let pi_args = read(&w, "pi-args");
        let lines: Vec<&str> = pi_args.lines().collect();
        let after = |f: &str| lines[lines.iter().position(|l| *l == f).unwrap() + 1];
        assert_eq!(after("--provider"), "claude-code");
        assert!(lines.contains(&"--no-extensions") && lines.contains(&"--no-mcp"));
        assert!(lines.last().unwrap().starts_with("/skill:triage "));
        assert!(
            read(&w, "pi-env").contains("accounts/work"),
            "the Claude account"
        );
        // The extension it was given holds the guardrails.
        let ext = fs::read_dir(w.dir.join("rec"))
            .unwrap()
            .flatten()
            .find(|e| e.file_name().to_string_lossy().starts_with("ext-.pi-"))
            .map(|e| fs::read_to_string(e.path()).unwrap())
            .expect("DevSpace's extension");
        assert!(ext.contains("sandbox-exec"));
        assert!(ext.contains(r"clients/[^/]*\\.env"), "the deny list");
        // The log reads as a Claude Code session.
        let logs = w.dir.join("agents/triage/out/logs");
        let log = fs::read_dir(&logs)
            .unwrap()
            .flatten()
            .next()
            .unwrap()
            .path();
        let session = crate::agentlogs::parse(&fs::read_to_string(log).unwrap());
        assert_eq!(session.agents[0].tools[0].name, "Bash");
        assert!(session.result.is_some());
        // Nothing left behind.
        assert!(
            !fs::read_dir(w.dir.join("agents/triage/out"))
                .unwrap()
                .flatten()
                .any(|e| {
                    let n = e.file_name().to_string_lossy().into_owned();
                    n.starts_with(".pi-") || n.starts_with(".sandbox-")
                })
        );
    }

    /// An agent that ticks Sigrid runs for a repo without it: the reads are
    /// skipped quietly, and the run's Reads record says so.
    #[test]
    fn skips_sigrid_for_a_repo_without_it_and_records_the_reads() {
        let mut w = world(
            r#"{"name":"Triage","connectors":{"sigridSecurity":"before","sigridRatings":"during"}}"#,
        );
        let run_dir = w.dir.join("runs/r1");
        fs::create_dir_all(&run_dir).unwrap();
        fs::write(run_dir.join("output.log"), "").unwrap();
        w.setup.run_dir = Some(run_dir.clone());
        let mut out = Vec::new();
        run(&args(&w, Some("DE-1")), &w.setup, &mut out).unwrap();
        let out = String::from_utf8_lossy(&out);
        assert!(out.contains("Sigrid: Not set up for this repo"), "{out}");
        assert!(!out.contains("couldn't fetch Sigrid"), "{out}");
        let kept = super::super::reads::read(&run_dir).unwrap();
        assert_eq!(kept.skipped.len(), 1);
        assert_eq!(kept.skipped[0].service, super::super::Service::Sigrid);
        assert!(
            kept.during.is_empty(),
            "Sigrid's During read was dropped too"
        );
        let mcp = fs::read_dir(w.dir.join("agents/triage/out"))
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().starts_with(".mcp-"));
        assert!(!mcp, "no connector server for a run with no reads left");
    }

    #[test]
    fn keeps_the_refused_calls_with_the_run() {
        let mut w = world(r#"{"name":"Triage"}"#);
        script(
            &w.dir.join("bin/claude"),
            r#"report=$(printf '%s' "$2" | sed -E 's/.*report="([^"]*)".*/\1/')
printf 'size: S\n' > "$report"
echo '{"type":"result","is_error":false,"num_turns":2,"permission_denials":[{"tool_name":"Bash","tool_use_id":"t1","tool_input":{"command":"wc -l a.ts"}}]}'"#,
        );
        let run_dir = w.dir.join("runs/r1");
        fs::create_dir_all(&run_dir).unwrap();
        fs::write(run_dir.join("output.log"), "").unwrap();
        w.setup.run_dir = Some(run_dir.clone());
        let mut out = Vec::new();
        run(&args(&w, Some("DE-1")), &w.setup, &mut out).unwrap();
        assert!(String::from_utf8_lossy(&out).contains("1 call was refused"));
        let kept: Value =
            serde_json::from_str(&fs::read_to_string(run_dir.join(RUN_REFUSALS)).unwrap()).unwrap();
        assert_eq!(
            kept,
            json!([{ "tool": "Bash", "input": { "command": "wc -l a.ts" } }])
        );
        assert_eq!(
            fs::metadata(run_dir.join(RUN_REFUSALS))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }

    /// The run keeps its session id and cost in its folder, so a pipeline
    /// step can resume it when the user asks for changes.
    #[test]
    fn keeps_its_session_with_the_run() {
        let mut w = world(r#"{"name":"Triage"}"#);
        script(
            &w.dir.join("bin/claude"),
            r#"echo '{"type":"system","subtype":"init","session_id":"sess-9"}'
echo '{"type":"result","is_error":false,"num_turns":1,"total_cost_usd":0.25,"session_id":"sess-9"}'"#,
        );
        let run_dir = w.dir.join("runs/r1");
        fs::create_dir_all(&run_dir).unwrap();
        fs::write(run_dir.join("output.log"), "").unwrap();
        w.setup.run_dir = Some(run_dir.clone());
        run(&args(&w, Some("DE-1")), &w.setup, &mut Vec::new()).unwrap();
        let session: Value =
            serde_json::from_str(&fs::read_to_string(run_dir.join(RUN_SESSION)).unwrap()).unwrap();
        assert_eq!(session, json!({ "sessionId": "sess-9", "costUsd": 0.25 }));
    }

    /// A pipeline step the user asked to change resumes the agent's own
    /// session with their feedback.
    #[test]
    fn resumes_its_session_with_the_users_feedback() {
        let mut w = world(r#"{"name":"Triage"}"#);
        let args_file = w.dir.join("claude-args");
        script(
            &w.dir.join("bin/claude"),
            &format!(
                r#"printf '%s\n' "$@" > "{}"
echo '{{"type":"result","is_error":false,"num_turns":1,"total_cost_usd":0.1,"session_id":"sess-4"}}'"#,
                args_file.display()
            ),
        );
        let message = w.dir.join("feedback.md");
        fs::write(&message, "Please also check the mobile layout.").unwrap();
        w.setup.resume = Some(("sess-4".into(), message));
        let mut out = Vec::new();
        run(&args(&w, Some("DE-1")), &w.setup, &mut out).unwrap();
        let a = fs::read_to_string(&args_file).unwrap();
        let lines: Vec<&str> = a.lines().collect();
        assert_eq!(
            &lines[..4],
            [
                "--resume",
                "sess-4",
                "-p",
                "Please also check the mobile layout."
            ]
        );
        assert!(String::from_utf8_lossy(&out).contains("with your feedback"));
    }

    /// With only named sub-agents, Claude Code's own are denied by name (an
    /// allow list can't narrow the Agent tool), save one Allow let through;
    /// a refused one is kept with the run, and one DevSpace doesn't know is
    /// named in the output.
    #[test]
    fn hands_work_only_to_named_sub_agents_when_asked() {
        let mut w =
            world(r#"{"name":"Triage","onlyNamedSubagents":true,"extraTools":["Agent(Plan)"]}"#);
        let args_file = w.dir.join("named-args");
        script(
            &w.dir.join("bin/claude"),
            &format!(
                r#"printf '%s\n' "$@" > "{}"
report=$(printf '%s' "$2" | sed -E 's/.*report="([^"]*)".*/\1/')
printf 'size: S\n' > "$report"
echo '{{"type":"system","subtype":"init","agents":["general-purpose","Explore","Plan","devspace-agent:code-reader","my-own"]}}'
echo '{{"type":"user","message":{{"content":[{{"type":"tool_result","tool_use_id":"t1","is_error":true,"content":"Agent type '"'"'Explore'"'"' has been denied by permission rule '"'"'Agent(Explore)'"'"' from cliArg."}}]}}}}'
echo '{{"type":"result","is_error":false,"num_turns":2,"permission_denials":[]}}'"#,
                args_file.display()
            ),
        );
        let run_dir = w.dir.join("runs/r1");
        fs::create_dir_all(&run_dir).unwrap();
        fs::write(run_dir.join("output.log"), "").unwrap();
        w.setup.run_dir = Some(run_dir.clone());
        let mut out = Vec::new();
        run(&args(&w, Some("DE-1")), &w.setup, &mut out).unwrap();
        let out = String::from_utf8_lossy(&out);
        assert!(out.contains("Sub-agents: named ones only"), "{out}");
        assert!(out.contains("Agent Explore: refused"), "{out}");
        assert!(
            out.contains("Sub-agents not refused (neither named here nor built in): my-own"),
            "{out}"
        );

        let claude: Vec<String> = fs::read_to_string(&args_file)
            .unwrap()
            .lines()
            .map(String::from)
            .collect();
        let after = |flag: &str| claude[claude.iter().position(|a| a == flag).unwrap() + 1].clone();
        let denied = after("--disallowedTools");
        for a in ["Agent(general-purpose)", "Agent(Explore)", "Agent(claude)"] {
            assert!(denied.split(',').any(|d| d == a), "{a} not in {denied}");
        }
        assert!(!denied.contains("Agent(Plan)"), "Allow let Plan through");
        assert!(!denied.contains("code-reader"));

        let kept: Value =
            serde_json::from_str(&fs::read_to_string(run_dir.join(RUN_REFUSALS)).unwrap()).unwrap();
        assert_eq!(
            kept,
            json!([{ "tool": "Agent", "input": { "subagent_type": "Explore" } }])
        );

        // Off, as by default: no sub-agent is denied.
        let def: AgentDef = serde_json::from_str(r#"{"name":"Triage"}"#).unwrap();
        assert!(!disallowed_tools(&def, &[]).contains("Agent("));
    }

    #[test]
    fn fetches_before_reads_and_gives_them_no_tool() {
        let w = world(r#"{"name":"Triage","connectors":{"jiraIssue":"before"}}"#);
        script(
            &w.dir.join("bin/curl"),
            r#"cat > /dev/null
case "$*" in
  *"/issue/DE-1"*) printf '%s' '{"key":"DE-1","fields":{"summary":"Total wrong","issuelinks":[{"outwardIssue":{"key":"DE-2"}}]}}' ;;
  *"/issue/DE-2"*) printf '%s' '{"key":"DE-2","fields":{"summary":"The other one"}}' ;;
esac"#,
        );
        let mut out = Vec::new();
        let code = run(&args(&w, Some("DE-1")), &w.setup, &mut out).unwrap();
        let out = String::from_utf8_lossy(&out);
        assert_eq!(code, 0, "{out}");
        assert!(out.contains("1 fetched before the run"));
        let file = w
            .dir
            .join("agents/triage/out/tickets/DE-1-context/issue-DE-2.json");
        assert!(fs::read_to_string(&file).unwrap().contains("The other one"));
        let skill = read(&w, "skill.md");
        assert!(skill.contains("## Fetched before the run"));
        assert!(skill.contains("Linked issue DE-2"));
        // Fetched before, so the agent gets no connector of its own.
        assert!(!read(&w, "claude-args").contains("--mcp-config"));
    }

    #[test]
    fn says_what_a_connector_needs_before_starting() {
        let w = world(r#"{"name":"Designer","connectors":["figmaImage"]}"#);
        let mut out = Vec::new();
        let err = run(&args(&w, Some("DE-1")), &w.setup, &mut out).unwrap_err();
        assert!(err.contains("FIGMA_TOKEN"), "{err}");
        assert!(!w.dir.join("rec/claude-args").exists());

        let w = world(r#"{"name":"Plain"}"#);
        let mut out = Vec::new();
        run(&args(&w, Some("DE-1")), &w.setup, &mut out).unwrap();
        assert!(!read(&w, "claude-args").contains("--mcp-config"));
    }

    #[test]
    fn refuses_a_ticket_another_run_holds() {
        let w = world(r#"{"name":"Triage"}"#);
        let locks = w.dir.join("agents/triage/out/locks/acme__shop-DE-1");
        fs::create_dir_all(&locks).unwrap();
        fs::write(locks.join("pid"), std::process::id().to_string()).unwrap();
        let mut out = Vec::new();
        assert_eq!(
            run(&args(&w, Some("DE-1")), &w.setup, &mut out).unwrap(),
            LOCKED
        );
        assert!(
            String::from_utf8(out)
                .unwrap()
                .contains("already on acme__shop-DE-1")
        );
        assert!(read(&w, "claude-args").is_empty());
    }

    /// The world's agent as a pull request reviewer, with PR #7 (on
    /// `feature`) pushed to origin as `refs/pull/7/head`, and gh and claude
    /// stand-ins that answer for it and record what they were given.
    fn pr_world() -> (World, String) {
        pr_world_as(
            r#"{"name":"Review","workspace":"pullRequest","reportFields":["status","verdict"]}"#,
        )
    }

    fn pr_world_as(agent_json: &str) -> (World, String) {
        let w = world(agent_json);
        let rec = w.dir.join("rec");
        git(&w.dir.join("seed"), &["checkout", "-qb", "feature"]);
        let sha = push_pr(&w, "export const a = 2;\n", "Fix totals");
        fs::write(
            rec.join("pr-list.json"),
            r#"[{"number":7,"title":"DE-1: Fix totals","headRefName":"feature/fix"},
                {"number":8,"title":"Other work","headRefName":"de-12-other"}]"#,
        )
        .unwrap();
        script(
            &w.dir.join("bin/gh"),
            &format!(
                r#"echo "$*" >> "{rec}/gh-args"
case "$*" in
  *defaultBranchRef.name*) echo main ;;
  "repo view"*) echo acme/shop ;;
  "pr list"*) cat "{rec}/pr-list.json" ;;
  "pr view"*) cat "{rec}/pr-$3.json" ;;
  "api user"*) echo ana ;;
  *"repos/acme/shop/issues/7/comments"*) echo '[]' ;;
  *"repos/acme/shop/pulls/7 -q"*) echo '<p>before</p><img src="https://private-user-images.githubusercontent.com/9/ok-body.png?jwt=x">' ;;
  "api graphql"*) echo '{{"data":{{"repository":{{"pullRequest":{{"reviewThreads":{{"pageInfo":{{"hasNextPage":false}},"nodes":[{{"isResolved":false,"isOutdated":true,"comments":{{"nodes":[{{"databaseId":11}},{{"databaseId":12}}]}}}}]}}}}}}}}}}' ;;
  "api --paginate"*) printf '%s\n%s\n' '[{{"id":11,"user":{{"login":"ana"}},"path":"src/a.ts","line":1,"side":"RIGHT","body":"Why 2?","body_html":"<img src=\"https://private-user-images.githubusercontent.com/9/ok-thread.png?jwt=y\"><img src=\"https://private-user-images.githubusercontent.com/9/bad.png\">"}}]' '[{{"id":12,"in_reply_to_id":11,"user":{{"login":"dev"}},"path":"src/a.ts","line":1,"body":"The spec."}}]' ;;
  *) echo "unexpected gh $*" >&2; exit 1 ;;
esac"#,
                rec = rec.display()
            ),
        );
        script(
            &w.dir.join("bin/curl"),
            &format!(
                r#"cat >> "{rec}/curl-stdin"; echo "$*" >> "{rec}/curl-args"
case "$*" in
  *"/issue/"*) printf '%s' '{{"key":"DE-1","fields":{{"summary":"Total wrong"}}}}' ;;
  *private-user-images*/ok-*) printf '\211PNG\r\n\032\nimage' ;;
  *private-user-images*) printf '<html>sign in</html>' ;;
  *) printf 'PNG' ;;
esac"#,
                rec = rec.display()
            ),
        );
        script(
            &w.dir.join("bin/claude"),
            &format!(
                r#"printf '%s\n' "$2" > "{rec}/prompt"
pwd > "{rec}/claude-cwd"
report=$(printf '%s' "$2" | sed -E 's/.*report="([^"]*)".*/\1/')
printf 'status: done\nverdict: Approve\n\n**Verdict:** Approve\n' > "$report"
echo "tried something" >> src/a.ts
echo '{{"type":"result","subtype":"success","is_error":false,"total_cost_usd":0.1,"num_turns":2}}'"#,
                rec = rec.display()
            ),
        );
        (w, sha)
    }

    /// Commits a change on the seed's `feature` and force-pushes it as PR
    /// #7's head, with the PR's JSON saying so; returns the commit.
    fn push_pr(w: &World, text: &str, message: &str) -> String {
        let seed = w.dir.join("seed");
        fs::write(seed.join("src/a.ts"), text).unwrap();
        git(&seed, &["commit", "-qam", message]);
        git(
            &seed,
            &[
                "push",
                "-q",
                "--force",
                &w.dir.join("origin.git").to_string_lossy(),
                "HEAD:refs/pull/7/head",
            ],
        );
        let sha = String::from_utf8(
            Command::new("git")
                .arg("-C")
                .arg(&seed)
                .args(["rev-parse", "HEAD"])
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap()
        .trim()
        .to_string();
        fs::write(
            w.dir.join("rec/pr-7.json"),
            json!({
                "number": 7, "title": "DE-1: Fix totals", "baseRefName": "main",
                "headRefName": "feature/fix", "headRefOid": sha, "author": { "login": "dev" },
            })
            .to_string(),
        )
        .unwrap();
        sha
    }

    fn head_of(dir: &Path) -> String {
        String::from_utf8(
            Command::new("git")
                .arg("-C")
                .arg(dir)
                .args(["rev-parse", "HEAD"])
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap()
        .trim()
        .to_string()
    }

    fn review(w: &World, target: &str) -> (i32, String) {
        let mut out = Vec::new();
        let code = run(&args(w, Some(target)), &w.setup, &mut out).unwrap();
        (code, String::from_utf8(out).unwrap())
    }

    fn log_subjects(dir: &Path, range: &str) -> Vec<String> {
        let o = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["log", "--format=%s", range])
            .output()
            .unwrap();
        String::from_utf8_lossy(&o.stdout)
            .lines()
            .map(String::from)
            .collect()
    }

    /// A pull request agent that may edit fixes the PR on a branch of its
    /// own at the PR's head, keeps the commits it makes there (and only
    /// those), tells the publish step where they are, keeps them when the
    /// user asks for changes, and keeps unpublished ones aside when run again.
    #[test]
    fn fixes_a_pr_on_its_own_branch_and_keeps_its_commits() {
        let (mut w, sha) = pr_world_as(
            r#"{"name":"Fix","workspace":"pullRequest","permissions":"edit","reportFields":["outcome"]}"#,
        );
        let rec = w.dir.join("rec");
        script(
            &w.dir.join("bin/claude"),
            &format!(
                r#"printf '%s\n' "$2" > "{rec}/prompt"
report=$(printf '%s' "$2" | sed -E 's/.*report="([^"]*)".*/\1/')
printf 'outcome: ready-to-push\n\nFixed.\n' > "$report"
echo "export const a = $$;" > src/a.ts
git -c user.name=t -c user.email=t@t commit -qam "DE-1: answer review"
echo "left uncommitted" >> src/a.ts
echo '{{"type":"result","subtype":"success","is_error":false,"total_cost_usd":0.1,"num_turns":2}}'"#,
                rec = rec.display()
            ),
        );
        let run_dir = w.dir.join("runs/r1");
        fs::create_dir_all(&run_dir).unwrap();
        fs::write(run_dir.join("output.log"), "").unwrap();
        w.setup.run_dir = Some(run_dir.clone());

        let (code, out) = review(&w, "DE-1");
        assert_eq!(code, 0, "{out}");
        let name = "acme__shop-DE-1-pr7";
        let branch = format!("agent/triage/{name}");
        let wt = w.dir.join("worktrees/triage").join(name);
        assert!(out.contains(&format!("on {branch}")), "{out}");

        // On its own branch at the PR's head, with its commit kept and what
        // it left uncommitted undone.
        let on = Command::new("git")
            .arg("-C")
            .arg(&wt)
            .args(["symbolic-ref", "--short", "HEAD"])
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&on.stdout).trim(), branch);
        assert_eq!(
            log_subjects(&wt, &format!("{sha}..HEAD")),
            ["DE-1: answer review"]
        );
        let a = fs::read_to_string(wt.join("src/a.ts")).unwrap();
        assert!(
            !a.contains("left uncommitted") && a != "export const a = 2;\n",
            "{a}"
        );

        // The checks are read with the PR.
        assert!(read(&w, "gh-args").contains(",statusCheckRollup"));

        // What the publish step needs: the worktree, the PR and its key.
        let fields: Value =
            serde_json::from_str(&fs::read_to_string(run_dir.join(RUN_FIELDS)).unwrap()).unwrap();
        assert_eq!(fields["worktree"], wt.to_string_lossy().as_ref());
        assert_eq!(fields["branch"], branch.as_str());
        assert_eq!(fields["pr"], "7");
        assert_eq!(fields["key"], "DE-1");
        assert_eq!(fields["repo"], "acme/shop");
        assert!(!fields.to_string().contains(TOKEN));

        // Asked for changes, it resumes on top of its commit.
        let message = w.dir.join("changes.md");
        fs::write(&message, "Add a test.").unwrap();
        w.setup.resume = Some(("sess-1".into(), message));
        let (code, out) = review(&w, "DE-1");
        assert_eq!(code, 0, "{out}");
        assert!(out.contains("Worktree kept"), "{out}");
        assert_eq!(log_subjects(&wt, &format!("{sha}..HEAD")).len(), 2);

        // Run again with no new commits on the PR: it still runs (a review
        // wouldn't), starting again at the PR's head, with the unpublished
        // commits kept on a branch of their own.
        w.setup.resume = None;
        let (code, out) = review(&w, "DE-1");
        assert_eq!(code, 0, "{out}");
        assert!(!out.contains("No new commits"), "{out}");
        assert!(
            out.contains(&format!("unpublished commits are kept on {branch}-kept-")),
            "{out}"
        );
        assert_eq!(log_subjects(&wt, &format!("{sha}..HEAD")).len(), 1);
        let kept = log_subjects(&wt, &format!("--branches={branch}-kept-*"));
        assert_eq!(
            kept[..3],
            ["DE-1: answer review", "DE-1: answer review", "Fix totals"],
            "the two unpublished commits on top of the PR's own"
        );
    }

    #[test]
    fn reviews_the_open_pr_a_ticket_names() {
        let (w, sha) = pr_world();
        let (code, out) = review(&w, "de-1");
        assert_eq!(code, 0, "{out}");
        let name = "acme__shop-DE-1-pr7";
        let work = w.dir.join("agents/triage/out");

        // Found by the key in its title, among the open PRs; DE-12 isn't DE-1.
        let gh = read(&w, "gh-args");
        assert!(
            gh.contains(
                "pr list --repo acme/shop --state open --limit 200 --json number,title,headRefName"
            ),
            "{gh}"
        );
        assert!(gh.contains("pr view 7 --repo acme/shop --json number,url,title,body,author,state,isDraft,baseRefName,headRefName,headRefOid,commits,files,comments,reviews,reviewDecision,statusCheckRollup"));
        assert!(gh.contains(
            "api --paginate -H Accept: application/vnd.github.full+json -X GET repos/acme/shop/pulls/7/comments"
        ));
        assert!(
            out.contains("PR #7 (feature/fix by dev → main): DE-1: Fix totals"),
            "{out}"
        );
        assert!(out.contains("Full review."), "{out}");
        // The ticket is fetched as for any agent.
        assert!(work.join("tickets/DE-1.json").is_file());

        // The PR with its threads, its diff and the commit reviewed.
        let pull: Value = serde_json::from_str(
            &fs::read_to_string(work.join(format!("pulls/{name}.json"))).unwrap(),
        )
        .unwrap();
        assert_eq!(pull["number"], 7);
        assert_eq!(pull["review_threads"].as_array().unwrap().len(), 2);
        assert_eq!(pull["review_threads"][1]["in_reply_to_id"], 11);
        assert_eq!(pull["review_threads"][0]["user"], "ana");
        // Whose comments are the user's, and which threads are still open.
        assert_eq!(pull["viewer"], "ana");
        assert_eq!(pull["review_threads"][1]["thread_resolved"], false);
        assert_eq!(pull["review_threads"][1]["thread_outdated"], true);
        // The images in the description and threads, downloaded for the agent;
        // a link that isn't an image is left out, and the HTML isn't kept.
        let body_images = pull["body_images"].as_array().unwrap();
        assert_eq!(body_images.len(), 1);
        let thread_images = pull["review_threads"][0]["images"].as_array().unwrap();
        assert_eq!(thread_images.len(), 1);
        let image = PathBuf::from(thread_images[0].as_str().unwrap());
        assert_eq!(image.file_name().unwrap(), "thread-11-1.png");
        assert!(fs::read(&image).unwrap().starts_with(b"\x89PNG"));
        assert_eq!(
            fs::metadata(&image).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(
            !fs::read_to_string(work.join(format!("pulls/{name}.json")))
                .unwrap()
                .contains("body_html")
        );
        assert!(
            out.contains(
                "2 images from the PR's description and comments (1 couldn't be downloaded)"
            ),
            "{out}"
        );
        let diff = fs::read_to_string(work.join(format!("pulls/{name}.diff"))).unwrap();
        assert!(diff.contains("+export const a = 2;"), "{diff}");
        assert_eq!(
            fs::read_to_string(work.join(format!("pulls/{name}.sha")))
                .unwrap()
                .trim(),
            sha
        );
        for f in [format!("pulls/{name}.json"), format!("pulls/{name}.diff")] {
            assert_eq!(
                fs::metadata(work.join(&f)).unwrap().permissions().mode() & 0o777,
                0o600,
                "{f}"
            );
        }
        assert!(!work.join(format!("pulls/{name}.since.diff")).exists());

        // A detached worktree at the PR's head, reset after the agent.
        let wt = w.dir.join("worktrees/triage").join(name);
        assert_eq!(read(&w, "claude-cwd").trim(), wt.to_string_lossy());
        assert_eq!(head_of(&wt), sha);
        assert_eq!(
            fs::read_to_string(wt.join("src/a.ts")).unwrap(),
            "export const a = 2;\n",
            "what the agent tried is undone"
        );

        // The prompt names its files.
        let prompt = read(&w, "prompt");
        for want in [
            format!(
                " pull=\"{}\"",
                work.join(format!("pulls/{name}.json")).display()
            ),
            format!(
                " diff=\"{}\"",
                work.join(format!("pulls/{name}.diff")).display()
            ),
            " base=\"origin/main\"".to_string(),
            format!(" sha=\"{sha}\""),
            format!(
                " report=\"{}\"",
                work.join(format!("reports/{name}.md")).display()
            ),
            " fields=\"status,verdict\"".to_string(),
        ] {
            assert!(prompt.contains(&want), "{want} not in {prompt}");
        }
        assert!(!prompt.contains("since=") && !prompt.contains("revise="));
        assert!(out.contains("verdict: Approve"), "{out}");

        // Two runs on the same PR never overlap: the lock is on its name.
        let lock = work.join("locks").join(name);
        fs::create_dir_all(&lock).unwrap();
        fs::write(lock.join("pid"), std::process::id().to_string()).unwrap();
        let (code, out) = review(&w, "DE-1 pr7");
        assert_eq!(code, LOCKED);
        assert!(out.contains(&format!("already on {name}")), "{out}");
    }

    #[test]
    fn a_ticket_with_no_or_several_open_prs_is_named_not_guessed() {
        let (w, _) = pr_world();
        let rec = w.dir.join("rec");
        fs::write(
            rec.join("pr-list.json"),
            r#"[{"number":7,"title":"DE-1: Fix totals","headRefName":"feature/fix"},
                {"number":9,"title":"More","headRefName":"de-1-more"},
                {"number":8,"title":"DE-12","headRefName":"x"}]"#,
        )
        .unwrap();
        let err = run(&args(&w, Some("DE-1")), &w.setup, &mut Vec::new()).unwrap_err();
        assert!(err.starts_with("More than one open PR has DE-1"), "{err}");
        assert!(
            err.contains("#7 DE-1: Fix totals") && err.contains("#9 More"),
            "{err}"
        );
        assert!(!err.contains("#8"), "{err}");
        assert!(err.ends_with("name one as `DE-1 pr<n>`."), "{err}");

        fs::write(
            rec.join("pr-list.json"),
            r#"[{"number":8,"title":"DE-12","headRefName":"x"}]"#,
        )
        .unwrap();
        let err = run(&args(&w, Some("DE-1")), &w.setup, &mut Vec::new()).unwrap_err();
        assert_eq!(
            err,
            "No open PR has DE-1 in its title or branch: name one as `DE-1 pr<n>`."
        );
        assert!(read(&w, "prompt").is_empty(), "the agent never started");
        // Not a target at all.
        let err = run(&args(&w, Some("fix it")), &w.setup, &mut Vec::new()).unwrap_err();
        assert!(err.contains("isn't a ticket key"), "{err}");
    }

    #[test]
    fn a_pr_without_a_ticket_gets_a_stand_in() {
        let (w, _) = pr_world();
        let (code, out) = review(&w, "pr7");
        assert_eq!(code, 0, "{out}");
        let work = w.dir.join("agents/triage/out");
        let ticket: Value = serde_json::from_str(
            &fs::read_to_string(work.join("tickets/NOTICKET-7.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(
            ticket,
            json!({
                "key": "NOTICKET-7", "no_ticket": true,
                "fields": { "summary": "DE-1: Fix totals", "description": null, "comment": { "comments": [] } },
            })
        );
        // curl only downloads the PR's images: no Jira fetch.
        assert!(!read(&w, "curl-args").contains("/issue/"), "no Jira fetch");
        assert!(!read(&w, "gh-args").contains("pr list"));
        assert!(work.join("reports/acme__shop-NOTICKET-7-pr7.md").is_file());
        assert!(read(&w, "prompt").contains("tickets/NOTICKET-7.json"));
    }

    #[test]
    fn a_second_review_follows_up_on_the_commits_since() {
        let (mut w, first) = pr_world();
        let name = "acme__shop-DE-1-pr7";
        let work = w.dir.join("agents/triage/out");
        assert_eq!(review(&w, "DE-1 pr7").0, 0);

        // Nothing new: it says so and doesn't start the agent.
        fs::remove_file(w.dir.join("rec/prompt")).unwrap();
        let (code, out) = review(&w, "DE-1 pr7");
        assert_eq!(code, 0, "{out}");
        assert!(
            out.contains(&format!(
                "No new commits since the last review ({}); tick Full review to review it again.",
                &first[..7]
            )),
            "{out}"
        );
        assert!(read(&w, "prompt").is_empty());
        assert!(!work.join(format!("reports/{name}.round1.md")).exists());

        // New commits: a follow-up, the earlier round kept.
        let second = push_pr(&w, "export const a = 3;\n", "Round two");
        let (code, out) = review(&w, "DE-1 pr7");
        assert_eq!(code, 0, "{out}");
        assert!(
            out.contains(&format!(
                "Follow-up review of the commits since {}; the previous review is kept as {name}.round1.md.",
                &first[..7]
            )),
            "{out}"
        );
        let round1 = work.join(format!("reports/{name}.round1.md"));
        assert!(
            fs::read_to_string(&round1)
                .unwrap()
                .starts_with("status: done")
        );
        assert_eq!(
            fs::read_to_string(work.join(format!("pulls/{name}.round1.sha")))
                .unwrap()
                .trim(),
            first
        );
        assert_eq!(
            fs::read_to_string(work.join(format!("pulls/{name}.sha")))
                .unwrap()
                .trim(),
            second
        );
        let since = work.join(format!("pulls/{name}.since.diff"));
        let since_text = fs::read_to_string(&since).unwrap();
        assert!(
            since_text.contains("-export const a = 2;")
                && since_text.contains("+export const a = 3;")
        );
        let prompt = read(&w, "prompt");
        for want in [
            format!(" since=\"{}\"", since.display()),
            format!(" previous=\"{}\"", round1.display()),
            format!(" reviewed=\"{first}\""),
            format!(" sha=\"{second}\""),
        ] {
            assert!(prompt.contains(&want), "{want} not in {prompt}");
        }

        // A dry run says what it would review and moves nothing.
        let third = push_pr(&w, "export const a = 4;\n", "Round three");
        w.setup.dry_run = true;
        let (code, out) = review(&w, "DE-1 pr7");
        assert_eq!(code, 0, "{out}");
        assert!(
            out.contains("the previous review would be kept as"),
            "{out}"
        );
        assert!(out.contains("Dry run"), "{out}");
        assert!(!work.join(format!("reports/{name}.round2.md")).exists());
        assert_eq!(
            fs::read_to_string(work.join(format!("pulls/{name}.sha")))
                .unwrap()
                .trim(),
            second
        );
        w.setup.dry_run = false;

        // Full review: the whole PR again, still keeping the round.
        w.setup.full = true;
        let (code, out) = review(&w, "DE-1 pr7");
        assert_eq!(code, 0, "{out}");
        assert!(
            out.contains(&format!(
                "Full review; the previous review is kept as {name}.round2.md."
            )),
            "{out}"
        );
        assert_eq!(
            fs::read_to_string(work.join(format!("pulls/{name}.round2.sha")))
                .unwrap()
                .trim(),
            second
        );
        assert!(!read(&w, "prompt").contains("since="));
        assert!(!since.exists(), "a full review has no since diff");
        assert_eq!(head_of(&w.dir.join("worktrees/triage").join(name)), third);
        // Full also reviews a PR with nothing new.
        let (code, out) = review(&w, "DE-1 pr7");
        assert_eq!(code, 0);
        assert!(out.contains("round3.md"), "{out}");
    }

    #[test]
    fn revise_edits_the_report_in_place_without_a_new_round() {
        let (mut w, sha) = pr_world();
        let name = "acme__shop-DE-1-pr7";
        let work = w.dir.join("agents/triage/out");
        let report = work.join(format!("reports/{name}.md"));
        w.setup.revise = true;

        // Nothing to revise yet.
        let err = run(&args(&w, Some("DE-1 pr7")), &w.setup, &mut Vec::new()).unwrap_err();
        assert_eq!(err, "There's no report to revise yet: run a review first.");
        let err = run(&args(&w, Some("DE-1")), &w.setup, &mut Vec::new()).unwrap_err();
        assert_eq!(err, "There's no report to revise yet: run a review first.");

        w.setup.revise = false;
        assert_eq!(review(&w, "DE-1 pr7").0, 0);
        fs::write(&report, "status: done\nverdict: Request changes\n").unwrap();
        // The worktree is gone: made again at the commit reviewed.
        let wt = w.dir.join("worktrees/triage").join(name);
        Command::new("git")
            .arg("-C")
            .arg(w.dir.join("repo"))
            .args(["worktree", "remove", "--force", &wt.to_string_lossy()])
            .output()
            .unwrap();
        assert!(!wt.exists());
        // A newer head on GitHub doesn't matter: revise reads nothing new.
        push_pr(&w, "export const a = 9;\n", "Later");
        let views = read(&w, "gh-args").matches("pr view").count();

        w.setup.revise = true;
        // The ticket's key alone finds the PR by its report.
        let (code, out) = review(&w, "DE-1");
        assert_eq!(code, 0, "{out}");
        assert!(out.contains("making it again"), "{out}");
        assert_eq!(head_of(&wt), sha);
        assert_eq!(
            read(&w, "gh-args").matches("pr view").count(),
            views,
            "no PR fetch"
        );
        assert!(!read(&w, "gh-args").contains("pr list"));
        assert_eq!(
            fs::read_to_string(work.join(format!("reports/{name}.before-revise.md"))).unwrap(),
            "status: done\nverdict: Request changes\n"
        );
        assert!(
            fs::read_to_string(&report)
                .unwrap()
                .contains("verdict: Approve"),
            "edited in place"
        );
        assert!(
            !work.join(format!("reports/{name}.round1.md")).exists(),
            "no new round"
        );
        assert_eq!(
            fs::read_to_string(work.join(format!("pulls/{name}.sha")))
                .unwrap()
                .trim(),
            sha
        );
        let prompt = read(&w, "prompt");
        assert!(prompt.contains(" revise=\"1\""), "{prompt}");
        assert!(prompt.contains(&format!(" sha=\"{sha}\"")), "{prompt}");
        assert!(!prompt.contains("since="));
        assert!(
            out.contains("Ticket: DE-1, as fetched for the review"),
            "{out}"
        );
    }

    #[test]
    fn pull_request_agents_get_full_and_revise() {
        let (w, _) = pr_world();
        let (found, _) = find(&w.dir.join("agents"), "*/agent.json");
        let p = load_project(&w.manifest, 0);
        let m = p.manifest.unwrap();
        let tool = m.tools.iter().find(|t| t.id == "triage").unwrap();
        let env: Vec<_> = tool.env.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(&env[..3], ["DRY_RUN", "FULL", "REVISE"]);
        let target = tool.params.iter().find(|p| p.name == "target").unwrap();
        assert_eq!(
            target.placeholder.as_deref(),
            Some("ABC-123, pr456 or ABC-123 pr456")
        );
        assert!(target.required);
        assert_eq!(found[0].def.workspace, Workspace::PullRequest);
    }

    #[test]
    fn checks_its_inputs() {
        let w = world(r#"{"name":"Triage"}"#);
        let mut out = Vec::new();
        assert!(
            run(&args(&w, None), &w.setup, &mut out)
                .unwrap_err()
                .contains("name one")
        );
        assert!(ticket_key("pr12").unwrap_err().contains("not PRs"));
        assert!(ticket_key("not a key").is_err());
        let mut a = args(&w, Some("DE-1"));
        a.client = "nobody".into();
        assert!(
            run(&a, &w.setup, &mut out)
                .unwrap_err()
                .contains("No settings for client")
        );
        assert_eq!(
            Args::parse(&[
                "t".into(),
                "--manifest".into(),
                "/m".into(),
                "--client".into(),
                "c".into()
            ]),
            Ok(Args {
                agent: "t".into(),
                manifest: "/m".into(),
                client: "c".into(),
                target: None,
                inputs: BTreeMap::new(),
            })
        );
        let parsed = Args::parse(&[
            "t".into(),
            "--manifest".into(),
            "/m".into(),
            "--client".into(),
            "c".into(),
            "--input".into(),
            "notes=a = b".into(),
        ])
        .unwrap();
        assert_eq!(parsed.inputs["notes"], "a = b");
    }

    #[test]
    fn takes_what_the_user_told_it_and_keeps_secrets_out() {
        let tmp = tempfile::tempdir().unwrap();
        let def: AgentDef = serde_json::from_str(
            r#"{"name":"T","inputs":[
                {"name":"notes","label":"Notes","kind":"longText"},
                {"name":"focus","label":"Focus","kind":"choice","options":["web","api"],"default":"web"},
                {"name":"log","label":"Log","kind":"file"},
                {"name":"must","label":"Must","required":true}
            ]}"#,
        )
        .unwrap();
        let log = tmp.path().join("crash.log");
        fs::write(&log, "boom").unwrap();
        let given = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
            pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect()
        };
        let dir = tmp.path().join("out/inputs/run1");
        let file = prepare_inputs(
            &def,
            &given(&[
                ("notes", "Only on iOS"),
                ("log", &log.to_string_lossy()),
                ("must", "yes"),
            ]),
            &dir,
            &[],
        )
        .unwrap()
        .unwrap();
        let v: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(v["notes"], "Only on iOS");
        assert_eq!(v["focus"], "web", "the default");
        let copy = PathBuf::from(v["log"]["file"].as_str().unwrap());
        assert!(copy.starts_with(&dir));
        assert_eq!(fs::read_to_string(&copy).unwrap(), "boom");
        assert_eq!(
            fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );

        let err = |pairs: &[(&str, &str)], deny: &[String]| {
            prepare_inputs(&def, &given(pairs), &tmp.path().join("x"), deny).unwrap_err()
        };
        assert!(err(&[], &[]).contains("Give Must"));
        assert!(err(&[("must", "y"), ("focus", "mobile")], &[]).contains("one of: web, api"));
        assert!(err(&[("must", "y"), ("other", "z")], &[]).contains("no input called"));
        // Logins and keys are never handed over.
        let hidden = tmp.path().join(".ssh/id_rsa");
        fs::create_dir_all(hidden.parent().unwrap()).unwrap();
        fs::write(&hidden, "key").unwrap();
        let env = tmp.path().join("acme.env");
        fs::write(&env, "TOKEN=x").unwrap();
        let denied = tmp.path().join("settings.json");
        fs::write(&denied, "{}").unwrap();
        for (path, deny) in [
            (&hidden, vec![]),
            (&env, vec![]),
            (&denied, vec![denied.to_string_lossy().into_owned()]),
        ] {
            let e = err(&[("must", "y"), ("log", &path.to_string_lossy())], &deny);
            assert!(e.contains("looks like it holds a login"), "{e}");
        }
        let link = tmp.path().join("link.log");
        std::os::unix::fs::symlink(&log, &link).unwrap();
        assert!(
            err(&[("must", "y"), ("log", &link.to_string_lossy())], &[]).contains("isn't a file")
        );

        // An agent with no inputs takes none.
        let none: AgentDef = serde_json::from_str(r#"{"name":"T"}"#).unwrap();
        assert_eq!(prepare_inputs(&none, &BTreeMap::new(), &dir, &[]), Ok(None));
    }

    #[test]
    fn hands_the_agent_its_inputs() {
        let w = world(r#"{"name":"Triage","inputs":[{"name":"notes","label":"Notes"}]}"#);
        let mut a = args(&w, Some("DE-1"));
        a.inputs.insert("notes".into(), "Only on iOS".into());
        let mut out = Vec::new();
        let code = run(&a, &w.setup, &mut out).unwrap();
        assert_eq!(code, 0, "{}", String::from_utf8_lossy(&out));
        let claude = read(&w, "claude-args");
        let prompt = claude.lines().nth(1).unwrap();
        let file = prompt
            .split("inputs=\"")
            .nth(1)
            .and_then(|r| r.split('"').next())
            .expect("the prompt names the inputs file");
        let v: Value = serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap();
        assert_eq!(v["notes"], "Only on iOS");
        assert!(file.contains("/agents/triage/out/inputs/"));
    }

    /// The home folder's logins are on every deny list, and a folder on it
    /// is refused with everything inside it, for Claude Code's rules as for
    /// the sandbox.
    #[test]
    fn denies_the_home_folders_logins() {
        let m: Manifest =
            serde_json::from_value(serde_json::json!({ "id": "x", "name": "X" })).unwrap();
        let deny = deny_paths(&m, Path::new("/tmp"));
        let home = PathBuf::from(std::env::var("HOME").unwrap());
        for s in [".ssh", ".aws", ".config/gh", ".netrc", "Library/Keychains"] {
            let p = home.join(s).to_string_lossy().into_owned();
            assert!(deny.contains(&p), "{p}");
        }

        let tmp = tempfile::tempdir().unwrap();
        let folder = tmp.path().join("keys");
        fs::create_dir(&folder).unwrap();
        let file = tmp.path().join("token");
        fs::write(&file, "x").unwrap();
        let def: AgentDef = serde_json::from_value(serde_json::json!({ "name": "A" })).unwrap();
        let list = [
            folder.to_string_lossy().into_owned(),
            file.to_string_lossy().into_owned(),
        ];
        let settings = settings(&def, &list, tmp.path(), &[], &[]);
        let rules: Vec<&str> = settings["permissions"]["deny"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|r| r.as_str())
            .collect();
        assert!(rules.contains(&format!("Read(/{}/**)", folder.display()).as_str()));
        assert!(rules.contains(&format!("Read(/{})", file.display()).as_str()));
        assert_eq!(settings["sandbox"]["filesystem"]["denyRead"][0], list[0]);
    }

    #[test]
    fn reads_report_fields_and_flags_ai_mentions() {
        let f = report_fields("---\nsize: M\n**cause**: A bug\n---\n\n## Summary\nnot: a field\n");
        assert_eq!(f.get("size").map(String::as_str), Some("M"));
        assert_eq!(f.get("cause").map(String::as_str), Some("A bug"));
        assert!(!f.contains_key("not"));
        assert!(mentions_ai("Written by Claude"));
        assert!(mentions_ai("an AI tool"));
        assert!(!mentions_ai("a chair and a rail"));
    }

    const ACCOUNT_TOKEN: &str = "sk-ant-oat01-account-token-9f2c";

    /// A store with two of DevSpace's accounts, `work` (as the client names)
    /// with defaults and `spare` without.
    fn with_accounts(w: &World) -> crate::clients::Store {
        let store = crate::clients::Store::in_data_dir(&w.dir.join("data"));
        crate::clients::use_test_store(&store.dir);
        for name in ["work", "spare"] {
            store
                .add_account(name, ACCOUNT_TOKEN, "2026-11-06")
                .unwrap();
        }
        let path = store.dir.join("claude-accounts/work.env");
        store
            .save_account(
                "work",
                &crate::config::version(&path),
                &crate::clients::accounts::AccountChanges {
                    model: Some("sonnet".into()),
                    effort: Some("medium".into()),
                    ..Default::default()
                },
                "2026-11-06",
            )
            .unwrap();
        store
    }

    /// With nothing naming an account, DevSpace's default is used, and
    /// `default` (the queue's name for no account) is never looked up.
    #[test]
    fn falls_back_to_devspaces_default_account() {
        let tmp = tempfile::tempdir().unwrap();
        let store = crate::clients::Store::in_data_dir(tmp.path());
        for name in ["work", "spare"] {
            store
                .add_account(name, ACCOUNT_TOKEN, "2026-11-06")
                .unwrap();
        }
        let def: AgentDef = serde_json::from_value(serde_json::json!({ "name": "A" })).unwrap();
        let client = Client::from_vars(BTreeMap::new(), tmp.path().to_path_buf(), "test".into());
        let choose = |account: Option<&str>| {
            choose_claude(
                &store,
                &def,
                &client,
                &RunChoice {
                    account: account.map(String::from),
                    ..Default::default()
                },
            )
            .unwrap()
        };
        let login = |c: &ClaudeChoice| c.login.name().map(String::from);

        assert_eq!(login(&choose(None)), None, "Claude Code's own login");
        assert_eq!(login(&choose(Some("default"))), None, "never an account");

        store.set_default_account(Some("WORK")).unwrap();
        let c = choose(None);
        assert_eq!(login(&c), Some("work".into()));
        assert!(c.lines[0].contains("default account"), "{:?}", c.lines);
        assert_eq!(login(&choose(Some("default"))), Some("work".into()));
        // The run's own choice still wins.
        assert_eq!(login(&choose(Some("spare"))), Some("spare".into()));

        // One default at a time, and back to the own login.
        store.set_default_account(Some("spare")).unwrap();
        let defaults: Vec<String> = store
            .accounts()
            .unwrap()
            .into_iter()
            .filter(|a| a.is_default)
            .map(|a| a.name)
            .collect();
        assert_eq!(defaults, ["spare"]);
        store.set_default_account(None).unwrap();
        assert_eq!(login(&choose(None)), None);
        assert!(store.set_default_account(Some("gone")).is_err());
    }

    #[test]
    fn runs_claude_code_on_one_of_devspaces_accounts() {
        let w = world(r#"{"name":"Triage","effort":"high"}"#);
        let store = with_accounts(&w);
        let mut out = Vec::new();
        let code = run(&args(&w, Some("DE-1")), &w.setup, &mut out).unwrap();
        let out = String::from_utf8(out).unwrap();
        assert_eq!(code, 0, "{out}");

        // The client's account is DevSpace's: its token in Claude Code's
        // environment, its own config folder, never in argv or the output.
        let config = store.claude_config_root().join("work");
        assert!(config.is_dir());
        assert_eq!(
            read(&w, "claude-env").trim(),
            format!("false {}", config.display())
        );
        assert_eq!(
            read(&w, "claude-auth").trim(),
            format!("scrub=1 token={ACCOUNT_TOKEN} account=unset")
        );
        assert!(!read(&w, "claude-args").contains(ACCOUNT_TOKEN));
        assert!(!out.contains(ACCOUNT_TOKEN));
        assert!(
            out.contains("Claude account: work (DevSpace), from the client's settings"),
            "{out}"
        );
        // Model from the account, effort from agent.json.
        assert!(
            out.contains(
                "Model: sonnet (the work account's default); effort: high (from agent.json)"
            ),
            "{out}"
        );
        let claude: Vec<String> = read(&w, "claude-args").lines().map(String::from).collect();
        let after = |flag: &str| claude[claude.iter().position(|a| a == flag).unwrap() + 1].clone();
        assert_eq!(after("--model"), "sonnet");
        assert_eq!(after("--effort"), "high");
        // The config folder is on the deny list, like login.sh's accounts.
        let denied = after("--disallowedTools");
        let settings_deny = deny_paths(
            &serde_json::from_value(json!({"id": "a", "name": "A"})).unwrap(),
            &w.dir,
        );
        assert!(settings_deny.contains(&store.claude_config_root().to_string_lossy().into_owned()));
        assert!(!denied.contains(ACCOUNT_TOKEN));

        // The run's own choice wins over agent.json and the client.
        let mut w = w;
        w.setup.choice = RunChoice {
            account: Some("SPARE".into()),
            model: Some("opus".into()),
            effort: None,
        };
        let mut out = Vec::new();
        run(&args(&w, Some("DE-1")), &w.setup, &mut out).unwrap();
        let out = String::from_utf8(out).unwrap();
        assert!(
            out.contains("Claude account: spare (DevSpace), chosen for this run"),
            "{out}"
        );
        assert!(
            out.contains("Model: opus (chosen for this run); effort: high (from agent.json)"),
            "{out}"
        );
        assert!(read(&w, "claude-env").contains("claude-config/spare"));

        // A name that's neither DevSpace's nor login.sh's.
        w.setup.choice.account = Some("nobody".into());
        let err = run(&args(&w, Some("DE-1")), &w.setup, &mut Vec::new()).unwrap_err();
        assert_eq!(
            err,
            "There's no Claude account named nobody. Add it in Settings › Claude accounts."
        );
    }

    #[test]
    fn runs_pi_on_one_of_devspaces_accounts() {
        let w = world(r#"{"name":"Triage","harness":"pi","account":"spare"}"#);
        let store = with_accounts(&w);
        fs::write(&w.setup.pi_claude_code, "// stand-in").unwrap();
        let rec = w.dir.join("rec");
        script(
            &w.setup.pi,
            &format!(
                r#"for a in "$@"; do echo "$a"; done > "{rec}/pi-args"
echo "$PI_CLAUDE_CODE_CONFIG_DIR" > "{rec}/pi-env"
echo "scrub=$CLAUDE_CODE_SUBPROCESS_ENV_SCRUB token=${{CLAUDE_CODE_OAUTH_TOKEN-unset}}" > "{rec}/pi-auth"
echo '{{"type":"agent_settled","aborted":false}}'"#,
                rec = rec.display()
            ),
        );
        let mut out = Vec::new();
        run(&args(&w, Some("DE-1")), &w.setup, &mut out).unwrap();
        let out = String::from_utf8(out).unwrap();
        assert!(
            out.contains("Claude account: spare (DevSpace), from agent.json"),
            "{out}"
        );
        assert!(out.contains("Model: Claude Code's default"), "{out}");
        assert_eq!(
            read(&w, "pi-env").trim(),
            store.claude_config_root().join("spare").to_string_lossy()
        );
        assert_eq!(
            read(&w, "pi-auth").trim(),
            format!("scrub=1 token={ACCOUNT_TOKEN}")
        );
        let pi_args = read(&w, "pi-args");
        let lines: Vec<&str> = pi_args.lines().collect();
        let after = |f: &str| lines[lines.iter().position(|l| *l == f).unwrap() + 1];
        assert_eq!(after("--model"), "opus");
        assert!(!pi_args.contains(ACCOUNT_TOKEN));
    }

    #[test]
    fn reads_devspaces_clients_first_and_falls_back_to_the_manifests() {
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap();
        let pickup = root.join("pickup");
        fs::create_dir_all(pickup.join("clients")).unwrap();
        fs::write(pickup.join("env"), "CLAUDE_ACCOUNT=shared-acct\n").unwrap();
        fs::write(
            pickup.join("clients/Acme.env"),
            "JIRA_PROJECT=OLD\nREPO_DIR=/src/old\n",
        )
        .unwrap();
        let m: Manifest = serde_json::from_value(json!({
            "id": "agents", "name": "Agents", "clients": ["pickup/clients/*.env"]
        }))
        .unwrap();
        let store = crate::clients::Store::in_data_dir(&root.join("data"));

        // Nothing imported yet: the tool's files, as before.
        let c = Client::load_from(&store, &m, &root, "acme").unwrap();
        assert_eq!(c.var("JIRA_PROJECT").unwrap(), "OLD");
        assert_eq!(c.account.as_deref(), Some("shared-acct"));
        assert!(
            c.source.ends_with("(not in DevSpace's clients yet)"),
            "{}",
            c.source
        );
        assert_eq!(c.home, pickup);

        // Once it's in DevSpace's clients, only those files are read.
        fs::create_dir_all(store.dir.join("Acme")).unwrap();
        fs::write(store.dir.join("logins.env"), "JIRA_EMAIL=me@example.com\n").unwrap();
        fs::write(store.dir.join("Acme/ACME.env"), "JIRA_PROJECT=NEW\n").unwrap();
        let c = Client::load_from(&store, &m, &root, "Acme").unwrap();
        assert_eq!(c.var("JIRA_PROJECT").unwrap(), "NEW");
        assert_eq!(c.var("JIRA_EMAIL").unwrap(), "me@example.com");
        assert!(c.account.is_none(), "the tool's env isn't read");
        assert!(c.repo_dir.is_none());
        assert_eq!(c.source, "DevSpace's clients (Acme › ACME)");
        assert_eq!(c.home, pickup, "Claude logins stay in the tool's folder");

        // A client only in DevSpace's clients.
        fs::write(store.dir.join("Acme/Beta.env"), "JIRA_PROJECT=BE\n").unwrap();
        let c = Client::load_from(&store, &m, &root, "beta").unwrap();
        assert_eq!(c.var("JIRA_PROJECT").unwrap(), "BE");
        assert_eq!(c.home, pickup);
        let err = Client::load_from(&store, &m, &root, "nope").err().unwrap();
        assert!(err.contains("Settings › Clients"), "{err}");

        // Phase 16's flat files are never read: a flat repo isn't found, and
        // `shared.env` gives nothing to the repos that are.
        fs::write(
            store.dir.join("shared.env"),
            "JIRA_EMAIL=old@example.com\nJIRA_API_TOKEN=tok-flat-fixture-1\n",
        )
        .unwrap();
        fs::write(store.dir.join("Flat.env"), "JIRA_PROJECT=FLAT\n").unwrap();
        let err = Client::load_from(&store, &m, &root, "flat").err().unwrap();
        assert!(err.contains("No settings for client `flat`"), "{err}");
        assert!(Client::from_store(&store, "Flat").is_err());
        let c = Client::load_from(&store, &m, &root, "beta").unwrap();
        assert_eq!(c.var("JIRA_EMAIL").unwrap(), "me@example.com");
        assert!(c.var("JIRA_API_TOKEN").is_err());
        let c = Client::from_store(&store, "BETA").unwrap();
        assert_eq!(c.var("JIRA_EMAIL").unwrap(), "me@example.com");

        // A repo in a client's folder: the logins, then its client, then its own.
        fs::create_dir_all(store.dir.join("Gamma")).unwrap();
        fs::write(
            store.dir.join("logins.env"),
            "JIRA_EMAIL=login@example.com\n",
        )
        .unwrap();
        fs::write(
            store.dir.join("Gamma/client.env"),
            "JIRA_URL=https://gamma.example.net\nCLAUDE_ACCOUNT=gamma\n",
        )
        .unwrap();
        fs::write(
            store.dir.join("Gamma/Gamma_Web.env"),
            "JIRA_PROJECT=GW\nREPO_DIR=/src/gamma\n",
        )
        .unwrap();
        let c = Client::load_from(&store, &m, &root, "gamma_web").unwrap();
        assert_eq!(c.var("JIRA_PROJECT").unwrap(), "GW");
        assert_eq!(c.var("JIRA_URL").unwrap(), "https://gamma.example.net");
        assert_eq!(c.var("JIRA_EMAIL").unwrap(), "login@example.com");
        assert_eq!(c.account.as_deref(), Some("gamma"));
        assert_eq!(c.repo_dir.as_deref(), Some(Path::new("/src/gamma")));
        assert_eq!(c.source, "DevSpace's clients (Gamma › Gamma_Web)");
        assert_eq!(c.home, pickup);
        let c = Client::from_store(&store, "GAMMA_WEB").unwrap();
        assert_eq!(c.var("JIRA_URL").unwrap(), "https://gamma.example.net");
        // A client's own name isn't a repo.
        assert!(Client::from_store(&store, "Gamma").is_err());
    }

    /// DevSpace's clients are on the deny list of both harnesses, and a real
    /// sandbox-exec profile refuses reading them.
    #[test]
    fn devspaces_clients_are_unreadable_inside_an_agents_sandbox() {
        let tmp = tempfile::tempdir().unwrap();
        let base = fs::canonicalize(tmp.path()).unwrap();
        // With a space in it, like "Application Support".
        let store = base.join("Application Support/DevSpace/clients");
        fs::create_dir_all(&store).unwrap();
        fs::write(
            store.join("logins.env"),
            "JIRA_API_TOKEN=tok-in-the-store-1\n",
        )
        .unwrap();
        // And in clients' folders.
        fs::create_dir_all(store.join("Chill")).unwrap();
        fs::write(
            store.join("Chill/Chill_Backend.env"),
            "DATABASE_URL=postgres://u:pw-in-a-repo-2@db/x\n",
        )
        .unwrap();
        fs::write(
            store.join("Chill/client.env"),
            "SLACK_TOKEN=tok-in-a-client-3\n",
        )
        .unwrap();
        crate::clients::use_test_store(&store);
        // The accounts' Claude Code config folders beside it.
        let config = base.join("Application Support/DevSpace/claude-config");
        fs::create_dir_all(config.join("work")).unwrap();
        fs::write(config.join("work/.claude.json"), "tok-in-a-config-4").unwrap();
        let work = base.join("work");
        fs::create_dir_all(&work).unwrap();
        fs::write(work.join("a.txt"), "fine").unwrap();
        let m: Manifest =
            serde_json::from_value(json!({"id": "agents", "name": "Agents"})).unwrap();
        let def: AgentDef = serde_json::from_str(r#"{"name":"T"}"#).unwrap();

        let deny = deny_paths(&m, &base);
        let dir = store.to_string_lossy().into_owned();
        assert!(deny.contains(&dir), "{deny:?}");
        let config_dir = config.to_string_lossy().into_owned();
        assert!(deny.contains(&config_dir), "{deny:?}");

        // Claude Code: the settings' deny rules and its sandbox.
        let s = settings(&def, &deny, &work, &[], &[]);
        let rules: Vec<&str> = s["permissions"]["deny"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert!(
            rules.contains(&format!("Read(/{dir}/**)").as_str()),
            "{rules:?}"
        );
        assert!(
            rules.contains(&format!("Read(/{config_dir}/**)").as_str()),
            "{rules:?}"
        );
        assert!(
            s["sandbox"]["filesystem"]["denyRead"]
                .as_array()
                .unwrap()
                .contains(&json!(dir))
        );
        // `--disallowedTools` would split the path at its space.
        assert!(!disallowed_tools(&def, &deny).contains("Application"));

        // pi: the extension's read check and the sandbox-exec profile.
        let profile_file = base.join("profile.sb");
        let ext =
            crate::agents::pi::extension(&profile_file, &deny, std::slice::from_ref(&work), &work);
        assert!(ext.contains(&format!("\"dir\":\"{dir}\"")), "{ext}");
        let re = Regex::new(&crate::agents::sandbox::path_regex(&dir)).unwrap();
        assert!(re.is_match(&format!("{dir}/logins.env")));
        assert!(re.is_match(&format!("{dir}/Chill/Chill_Backend.env")));
        assert!(re.is_match(&format!("{dir}/Chill/client.env")));
        let profile =
            crate::agents::sandbox::profile(&deny, std::slice::from_ref(&work), &base.join("home"));
        assert!(
            profile.contains(&format!("(subpath \"{dir}\")")),
            "{profile}"
        );
        fs::write(&profile_file, &profile).unwrap();
        let cat = |path: &Path| {
            Command::new("/bin/bash")
                .arg("-c")
                .arg(crate::agents::sandbox::wrap(
                    &format!("cat '{}'", path.display()),
                    &profile_file,
                ))
                .output()
                .unwrap()
        };
        let refused = cat(&config.join("work/.claude.json"));
        assert!(!refused.status.success());
        assert!(!String::from_utf8_lossy(&refused.stdout).contains("tok-in-a-config"));
        let refused = cat(&store.join("logins.env"));
        assert!(!refused.status.success());
        assert!(!String::from_utf8_lossy(&refused.stdout).contains("tok-in-the-store"));
        for file in ["Chill/Chill_Backend.env", "Chill/client.env"] {
            let refused = cat(&store.join(file));
            assert!(!refused.status.success(), "{file}");
            let out = String::from_utf8_lossy(&refused.stdout);
            assert!(!out.contains("pw-in-a-repo") && !out.contains("tok-in-a-client"));
        }
        // Not even listing the client's folder.
        let ls = Command::new("/bin/bash")
            .arg("-c")
            .arg(crate::agents::sandbox::wrap(
                &format!("ls '{}'", store.join("Chill").display()),
                &profile_file,
            ))
            .output()
            .unwrap();
        assert!(!String::from_utf8_lossy(&ls.stdout).contains("Chill_Backend"));
        assert!(cat(&work.join("a.txt")).status.success());
    }
}
