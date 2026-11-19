//! Chats about a suggested review comment: the code review App's Ask.
//!
//! A chat only answers questions. DevSpace runs Claude Code itself for each
//! turn (one `claude -p`, `--resume` after the first), owned by the app like
//! a service, not a run in history, with the runner's guardrails:
//!
//! - It works in the review's worktree (`worktrees/<agent>/<report>`), else an
//!   empty folder in the App's data folder (`chats/work`), and may read the
//!   review's files in the agent's `out/pulls`, `out/reports` and
//!   `out/tickets`, never write them.
//! - Its tools are read-only: Read, Grep, Glob and git reads in the worktree.
//!   No Write, Edit, Agent, web, timers or MCP servers.
//! - The runner's settings: DevSpace's clients, the accounts' config folders,
//!   Claude logins, the manifests' config files and private paths denied;
//!   attribution off; the sandbox on with no network for commands.
//! - It's started through `agents::guard`, as runs are: `--setting-sources user`
//!   (never the worktree's own `.claude/` settings), no MCP servers, and
//!   `--add-dir` for the agent's `pulls/`, `reports/` and `tickets/`.
//! - The Claude account is the chat's own once its session exists (sessions
//!   live in the account's config folder), else the review's last run's, else
//!   the client's. It becomes the token and config folder as in a run, and
//!   Claude Code strips secrets from the commands it runs (the scrub is on).
//! - Wording it suggests for the PR follows the agent's voice guide (the
//!   App names it, e.g. `skills/review-comments.md`), read into the system
//!   prompt on every turn.
//! - What's streamed and saved has every secret masked, as run output does.
//!
//! The chat is a file in the App's data folder, `{ sessionId, account,
//! messages }`: client data, shown in the app and never sent anywhere. Turns
//! are one at a time per chat, with no limit on Claude Code's turns: the user
//! sees the answer come and can stop it. Stop, a turn over 20 minutes (a
//! guard for one nobody is watching) and quitting DevSpace end the process
//! group.

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;

use super::{AppsError, AppsResult, Located, parts};
use crate::agents::run::{self as runner, Client, Login, RunChoice};
use crate::agents::{Permissions, Workspace};
use crate::clients::Store;
use crate::manifest::scan::Project;
use crate::runs::redact::{self, Redactor};
use crate::runs::runner::{group_alive, signal_group};

/// A turn that takes longer is stopped: only a guard for one left going.
pub const TURN_TIMEOUT: Duration = Duration::from_secs(20 * 60);
/// Between SIGTERM and SIGKILL when stopping.
const STOP_GRACE: Duration = Duration::from_secs(5);
/// Where chats live in the App's data folder.
const CHATS_DIR: &str = "chats";
/// The folder a chat works in when the review's worktree is gone.
const WORK_DIR: &str = "work";
/// The longest question.
const MAX_MESSAGE: usize = 20_000;
/// The agent output folders a chat may read.
const READ_DIRS: [&str; 3] = ["pulls", "reports", "tickets"];

/// What every turn is told, beside Claude Code's own system prompt.
pub const SYSTEM_PROMPT: &str = "You're helping the user think about one suggested review comment on a pull request, from a code review DevSpace ran. Answer their questions about the comment and the code: explain it, weigh it up, and say so if it's wrong or could be better. You only read: never write, edit, post or run anything that changes a file, and don't offer to. Write in British English. Any wording you suggest for the pull request must never mention Claude, AI or an assistant.";

/// What the App says about the chat. `prompt` opens a new chat (the comment,
/// the PR, pointers to the review's files) and is ignored once it has a
/// session; `reportName` (`<owner>__<repo>-<KEY>-pr<n>`) names the review's
/// worktree and files on every turn.
#[derive(Debug, Clone, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChatContext {
    pub report_name: String,
    pub prompt: String,
    /// The client repo the review ran on (its runs say), for its Claude
    /// account and the secrets to mask.
    #[serde(default)]
    pub client: Option<String>,
    /// The Claude account the review's latest run used.
    #[serde(default)]
    pub account: Option<String>,
    /// A Markdown file in the agent's folder (e.g. code review's
    /// `skills/review-comments.md`): any wording the chat suggests for the
    /// pull request follows its voice. Read on every turn.
    #[serde(default)]
    pub voice_guide: Option<String>,
}

/// Longest voice guide taken.
const MAX_VOICE_GUIDE: u64 = 64 * 1024;

/// The chat's system prompt: `SYSTEM_PROMPT`, then the voice guide if the
/// App names one in the agent's folder (a `.md` file, never through `..`,
/// a dotfile or a symlink), its front matter left out.
fn system_prompt(agent_dir: &Path, guide: Option<&str>) -> AppsResult<String> {
    let Some(guide) = guide.map(str::trim).filter(|g| !g.is_empty()) else {
        return Ok(SYSTEM_PROMPT.to_string());
    };
    if !guide.ends_with(".md") {
        return Err(AppsError::Invalid(format!(
            "The voice guide `{guide}` isn't a Markdown file."
        )));
    }
    let file = super::resolve(agent_dir, &super::parts(guide, false)?)?;
    let text = super::read_limited(&file, MAX_VOICE_GUIDE)
        .map_err(|e| AppsError::Invalid(format!("Couldn't read the voice guide `{guide}`: {e}")))?;
    let body = match text
        .strip_prefix("---\n")
        .and_then(|t| t.split_once("\n---\n"))
    {
        Some((_, rest)) => rest,
        None => text.as_str(),
    };
    Ok(format!(
        "{SYSTEM_PROMPT}\n\nWhen you suggest wording for the pull request (a comment, a reply or a question for the developer), write it in the user's own voice, as this guide describes. Only its voice and wording apply to you: you don't write the report, and its format is there for reference.\n\n{}",
        body.trim()
    ))
}

/// What the chat panel receives while Claude answers.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ChatEvent {
    /// More of the answer, secrets masked.
    Text { delta: String },
    /// The whole answer, as saved.
    Done { text: String },
    /// Why there's no answer.
    Error { message: String },
}

/// A chat file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatFile {
    #[serde(default)]
    pub session_id: Option<String>,
    /// The account the session is on: later turns stay on it.
    #[serde(default)]
    pub account: Option<String>,
    #[serde(default)]
    pub messages: Vec<ChatMessage>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: Role,
    pub text: String,
    /// ISO 8601, UTC.
    pub at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Assistant,
}

/// What a turn needs from DevSpace; tests swap in stand-ins.
pub struct ChatSetup {
    pub claude: PathBuf,
    /// Where runner agents' worktrees are, in DevSpace's data folder.
    pub worktrees: PathBuf,
    pub store: Store,
    /// The user's login-shell environment.
    pub env: BTreeMap<String, String>,
    pub timeout: Duration,
}

/// One turn, worked out and ready to start.
pub struct Turn {
    /// The chat file's absolute path, which names the turn.
    pub file: PathBuf,
    /// Its path in the App's data folder.
    rel: String,
    /// The chat with the question added.
    chat: ChatFile,
    pub program: PathBuf,
    pub cwd: PathBuf,
    pub args: Vec<String>,
    /// The process's whole environment.
    pub env: BTreeMap<String, String>,
    secrets: Vec<String>,
    timeout: Duration,
}

fn now_iso() -> String {
    let secs = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    crate::agents::connect::iso_utc(secs)
}

fn named(v: Option<&str>) -> Option<String> {
    v.map(str::trim).filter(|v| !v.is_empty()).map(String::from)
}

/// `chats/<…>/<name>.json`, checked like any App path, never in `chats/work`.
fn check_chat_path(path: &str) -> AppsResult<()> {
    let p = parts(path, false)?;
    let ok = p.len() >= 2
        && p[0] == CHATS_DIR
        && p[1] != WORK_DIR
        && p.last().is_some_and(|f| f.ends_with(".json"));
    if ok {
        Ok(())
    } else {
        Err(AppsError::Invalid(format!(
            "`{path}` isn't a chat: name a .json file under {CHATS_DIR}/."
        )))
    }
}

/// `a/b/../c` → `a/c`, without touching the disk.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            c => out.push(c),
        }
    }
    out
}

/// The runner's deny list for every manifest (DevSpace's clients, the
/// accounts' config folders, config files with their tools' `env`,
/// `settings.json` and Claude logins), and every manifest's private paths.
fn deny_list(projects: &[Project]) -> Vec<String> {
    let mut deny: Vec<String> = Vec::new();
    for project in projects {
        let Some(m) = &project.manifest else { continue };
        let root = Path::new(&project.dir);
        let private = m
            .private
            .iter()
            .map(|p| normalize(&root.join(p)).to_string_lossy().into_owned());
        for p in runner::deny_paths(m, root).into_iter().chain(private) {
            if !deny.contains(&p) {
                deny.push(p);
            }
        }
    }
    deny
}

/// The opening message of a chat.
fn opening(context: &ChatContext, out: &Path, has_code: bool, question: &str) -> String {
    let name = &context.report_name;
    let pulls = out.join("pulls");
    let code = if has_code {
        "You're in the pull request's worktree, at the commit the review read: read the code here, and use git to read its history."
    } else {
        "The pull request's code isn't on this Mac any more (its worktree is gone), so answer from the diff, the report and the PR's files. Say so if that's not enough."
    };
    format!(
        "{}\n\nThe review's files, read-only: the PR with its review threads in {}, its diff in {}, the report in {}, and the ticket in {}.\n{code}\n\nMy question: {question}",
        context.prompt.trim(),
        pulls.join(format!("{name}.json")).display(),
        pulls.join(format!("{name}.diff")).display(),
        out.join("reports").join(format!("{name}.md")).display(),
        out.join("tickets").display(),
    )
}

/// Works out one turn: reads the chat, picks the account, writes nothing.
#[allow(clippy::too_many_arguments)]
pub fn prepare(
    setup: &ChatSetup,
    projects: &[Project],
    app: &Located,
    project_id: &str,
    agent_id: &str,
    chat_path: &str,
    context: &ChatContext,
    message: &str,
) -> AppsResult<Turn> {
    let question = message.trim();
    if question.is_empty() {
        return Err(AppsError::Invalid("Write a question first.".into()));
    }
    if question.len() > MAX_MESSAGE {
        return Err(AppsError::Invalid(
            "That's too long for one question: keep it under 20,000 characters.".into(),
        ));
    }
    check_chat_path(chat_path)?;
    let report = parts(&context.report_name, false)?;
    if report.len() != 1 {
        return Err(AppsError::Invalid(format!(
            "`{}` isn't a review's name.",
            context.report_name
        )));
    }
    let file = app.data_path(chat_path)?;
    let out = app.agent_out(agent_id)?;
    let agent = app
        .agents
        .iter()
        .find(|a| a.id == agent_id)
        .ok_or_else(|| AppsError::NotFound(format!("agent {agent_id}")))?;
    let project = projects
        .iter()
        .find(|p| p.id == project_id)
        .ok_or_else(|| AppsError::NotFound(format!("project {project_id}")))?;
    let m = project.manifest.as_ref().ok_or_else(|| {
        AppsError::Invalid(format!(
            "The {} manifest has problems: {}",
            project.name,
            project.errors.join("; ")
        ))
    })?;
    let root = Path::new(&project.dir);

    let mut chat = match app.read_file(chat_path)? {
        None => ChatFile::default(),
        Some(f) => serde_json::from_str(&f.text).map_err(|_| {
            AppsError::Invalid("This chat's file can't be read: start a new chat.".into())
        })?,
    };

    // The client: its account and its secrets.
    let mut client = match named(context.client.as_deref()) {
        Some(name) => {
            Client::load_from(&setup.store, m, root, &name).map_err(AppsError::Invalid)?
        }
        None => Client::from_vars(BTreeMap::new(), setup.store.dir.clone(), String::new()),
    };
    // A chat stays on the account its session is on (sessions live in the
    // account's config folder); a new one takes the review's, else the
    // client's, else the normal login.
    let account = if chat.session_id.is_some() {
        named(chat.account.as_deref())
    } else {
        named(chat.account.as_deref())
            .or_else(|| named(context.account.as_deref()))
            .or_else(|| named(client.account.as_deref()))
    };
    client.account = None;
    // The agent's settings, held to read-only, with the account's model and
    // effort: nothing of agent.json's own choices.
    let mut def = agent.def.clone();
    def.workspace = Workspace::ReadOnly;
    def.permissions = Permissions::ReadOnly;
    def.only_named_subagents = false;
    def.account = None;
    def.model = None;
    def.effort = None;
    let claude = runner::choose_claude(
        &setup.store,
        &def,
        &client,
        &RunChoice {
            account,
            model: None,
            effort: None,
        },
    )
    .map_err(AppsError::Invalid)?;

    // Where it works: the review's worktree, else an empty folder.
    let worktree = setup.worktrees.join(agent_id).join(report[0]);
    let has_code = std::fs::symlink_metadata(&worktree).is_ok_and(|m| m.is_dir());
    let cwd = if has_code {
        worktree
    } else {
        app.make_dirs(&[CHATS_DIR, WORK_DIR])?
    };

    let deny = deny_list(projects);
    let git: Vec<&str> = runner::READ_ONLY_TOOLS
        .iter()
        .copied()
        .filter(|t| t.starts_with("Bash(git "))
        .collect();
    let mut allowed: Vec<String> = ["Read", "Grep", "Glob"].map(String::from).to_vec();
    let git_rules = if has_code {
        allowed.extend(git.iter().map(|t| t.to_string()));
        runner::worktree_git_rules(&git.join(","), &cwd)
    } else {
        Vec::new()
    };
    let read_dirs: Vec<PathBuf> = READ_DIRS
        .iter()
        .map(|d| out.join(d))
        .filter(|d| std::fs::symlink_metadata(d).is_ok_and(|m| m.is_dir()))
        .collect();
    let mut settings = runner::settings(&def, &deny, &cwd, &[], &git_rules);
    for dir in &read_dirs {
        // The review's files are DevSpace's: read, never written.
        crate::agents::pull::protect(&mut settings, dir);
    }
    let mut disallowed = runner::disallowed_tools(&def, &deny);
    for t in ["Write", "Edit", "NotebookEdit", "Agent", "Skill"] {
        disallowed.push(',');
        disallowed.push_str(t);
    }

    let (resume, prompt) = match &chat.session_id {
        Some(session) => (Some(session.clone()), question.to_string()),
        None => (None, opening(context, &out, has_code, question)),
    };
    let args = crate::agents::guard::Launch {
        prompt,
        resume,
        model: claude.model.clone(),
        effort: claude.effort.clone(),
        settings: settings.to_string(),
        // No MCP servers at all.
        mcp: None,
        plugins: Vec::new(),
        // Anything not allowed below is refused, never asked about.
        mode: crate::agents::guard::Mode::DontAsk,
        tools: Some(
            if has_code {
                "Read,Grep,Glob,Bash"
            } else {
                "Read,Grep,Glob"
            }
            .into(),
        ),
        add_dirs: read_dirs.clone(),
        allowed: allowed.join(","),
        disallowed,
        system_prompt: Some(system_prompt(&agent.dir, context.voice_guide.as_deref())?),
        // A chat is watched and can be stopped: no limit on its turns.
        max_turns: None,
        partial_messages: true,
    }
    .args();

    // The login shell's environment, as runs get it, with the guardrails'
    // changes and the chosen login.
    let env = crate::agents::guard::env(setup.env.clone(), &claude.login);
    let mut secrets = redact::secrets_from_env(setup.env.clone());
    if let Login::DevSpace { token, .. } = &claude.login {
        secrets.push(token.clone());
    }
    for p in projects {
        if let Some(m) = &p.manifest {
            secrets.extend(redact::secrets_from_files(&crate::config::secret_files(
                p, m,
            )));
        }
    }
    secrets.extend(redact::secrets_from_files(&setup.store.files()));
    secrets.extend(client.secrets());

    let masked = Redactor::new(secrets.clone()).mask_text(question);
    if chat.session_id.is_none() {
        chat.account = claude.login.name().map(String::from);
    }
    chat.messages.push(ChatMessage {
        role: Role::User,
        text: masked,
        at: now_iso(),
    });
    Ok(Turn {
        file,
        rel: chat_path.to_string(),
        chat,
        program: setup.claude.clone(),
        cwd,
        args,
        env,
        secrets,
        timeout: setup.timeout,
    })
}

/// A turn that's going.
#[derive(Default)]
struct Running {
    /// Its process group, once started.
    pgid: AtomicI32,
    stopped: AtomicBool,
    timed_out: AtomicBool,
    done: AtomicBool,
}

impl Running {
    /// SIGTERM to the group, SIGKILL after the grace period.
    fn signal(&self) {
        let pgid = self.pgid.load(Ordering::SeqCst);
        if pgid > 1 {
            stop_group(pgid);
        }
    }
}

fn stop_group(pgid: i32) {
    let _ = signal_group(pgid, libc::SIGTERM);
    std::thread::spawn(move || {
        let deadline = Instant::now() + STOP_GRACE;
        while group_alive(pgid) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(100));
        }
        if group_alive(pgid) {
            let _ = signal_group(pgid, libc::SIGKILL);
        }
    });
}

/// The turns that are going, by chat file.
#[derive(Default)]
pub struct Chats {
    turns: Arc<Mutex<HashMap<PathBuf, Arc<Running>>>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl Chats {
    /// Saves the question and starts the turn; its answer arrives through
    /// `send`. Refused while the chat already has one going.
    pub fn start(
        &self,
        turn: Turn,
        app: Located,
        send: impl Fn(ChatEvent) + Send + 'static,
    ) -> AppsResult<()> {
        let running = Arc::new(Running::default());
        {
            let mut turns = lock(&self.turns);
            if turns.contains_key(&turn.file) {
                return Err(AppsError::Invalid(
                    "Claude is still answering in this chat: wait for it, or stop it.".into(),
                ));
            }
            turns.insert(turn.file.clone(), running.clone());
        }
        if let Err(e) = save(&app, &turn.rel, &turn.chat) {
            lock(&self.turns).remove(&turn.file);
            return Err(e);
        }
        let turns = self.turns.clone();
        std::thread::spawn(move || {
            let file = turn.file.clone();
            run_turn(turn, &app, &running, &send);
            lock(&turns).remove(&file);
        });
        Ok(())
    }

    #[cfg(test)]
    pub fn is_running(&self, file: &Path) -> bool {
        lock(&self.turns).contains_key(file)
    }

    /// Stops the chat's turn: SIGTERM to its group, SIGKILL after 5 s.
    /// Whether one was going.
    pub fn stop(&self, file: &Path) -> bool {
        let Some(running) = lock(&self.turns).get(file).cloned() else {
            return false;
        };
        running.stopped.store(true, Ordering::SeqCst);
        running.signal();
        true
    }

    /// Stops every turn, for when DevSpace quits: SIGTERM to all, a short
    /// wait, then SIGKILL to any left.
    pub fn stop_all(&self) {
        let all: Vec<Arc<Running>> = lock(&self.turns).values().cloned().collect();
        let groups: Vec<i32> = all
            .iter()
            .map(|r| {
                r.stopped.store(true, Ordering::SeqCst);
                r.pgid.load(Ordering::SeqCst)
            })
            .filter(|p| *p > 1)
            .collect();
        for &g in &groups {
            let _ = signal_group(g, libc::SIGTERM);
        }
        let deadline = Instant::now() + Duration::from_secs(2);
        while groups.iter().any(|&g| group_alive(g)) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        for &g in &groups {
            if group_alive(g) {
                let _ = signal_group(g, libc::SIGKILL);
            }
        }
    }
}

fn save(app: &Located, rel: &str, chat: &ChatFile) -> AppsResult<()> {
    let text = serde_json::to_string_pretty(chat).unwrap_or_default() + "\n";
    app.write_file(rel, &text, None).map(|_| ())
}

/// The answer as it streams: text deltas with secrets masked, the text
/// blocks, the session and the result.
struct Answer {
    redactor: Redactor,
    masker: Redactor,
    /// Masked bytes not yet sent: an unfinished UTF-8 character.
    pending: Vec<u8>,
    /// The raw text sent so far.
    streamed: String,
    blocks: Vec<String>,
    session_id: Option<String>,
    result: Option<Value>,
    rate_limited: Option<i64>,
}

impl Answer {
    fn new(secrets: Vec<String>) -> Self {
        Answer {
            redactor: Redactor::new(secrets.clone()),
            masker: Redactor::new(secrets),
            pending: Vec::new(),
            streamed: String::new(),
            blocks: Vec::new(),
            session_id: None,
            result: None,
            rate_limited: None,
        }
    }

    fn emit(&mut self, raw: &str, send: &dyn Fn(ChatEvent)) {
        if raw.is_empty() {
            return;
        }
        self.streamed.push_str(raw);
        let masked = self.redactor.feed(raw.as_bytes());
        self.pending.extend(masked);
        let valid = match std::str::from_utf8(&self.pending) {
            Ok(s) => s.len(),
            Err(e) => e.valid_up_to(),
        };
        if valid > 0 {
            let delta = String::from_utf8_lossy(&self.pending[..valid]).into_owned();
            self.pending.drain(..valid);
            send(ChatEvent::Text { delta });
        }
    }

    fn flush(&mut self, send: &dyn Fn(ChatEvent)) {
        let rest = self.redactor.finish();
        self.pending.extend(rest);
        if !self.pending.is_empty() {
            let delta = String::from_utf8_lossy(&std::mem::take(&mut self.pending)).into_owned();
            send(ChatEvent::Text { delta });
        }
    }

    fn line(&mut self, line: &str, send: &dyn Fn(ChatEvent)) {
        if let Some(resets) = crate::runs::slots::rejected_until(line) {
            self.rate_limited = Some(resets);
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            return;
        };
        if self.session_id.is_none()
            && let Some(s) = v["session_id"].as_str().filter(|s| !s.is_empty())
        {
            self.session_id = Some(s.to_string());
        }
        // Only the answer itself, never a sub-agent's.
        if v["parent_tool_use_id"].is_string() {
            return;
        }
        match v["type"].as_str() {
            Some("stream_event") => {
                let e = &v["event"];
                match e["type"].as_str() {
                    Some("content_block_start") if e["content_block"]["type"] == "text" => {
                        if !self.streamed.is_empty() && !self.streamed.ends_with("\n\n") {
                            self.emit("\n\n", send);
                        }
                    }
                    Some("content_block_delta") if e["delta"]["type"] == "text_delta" => {
                        let text = e["delta"]["text"].as_str().unwrap_or_default().to_string();
                        self.emit(&text, send);
                    }
                    _ => {}
                }
            }
            Some("assistant") => {
                for b in v["message"]["content"].as_array().into_iter().flatten() {
                    if b["type"] == "text"
                        && let Some(t) = b["text"].as_str().filter(|t| !t.trim().is_empty())
                    {
                        self.blocks.push(t.to_string());
                    }
                }
                // Without partial messages, each block arrives whole: send
                // what hasn't been.
                let full = self.blocks.join("\n\n");
                if full.len() > self.streamed.len() && full.starts_with(&self.streamed) {
                    let rest = full[self.streamed.len()..].to_string();
                    self.emit(&rest, send);
                }
            }
            Some("result") => self.result = Some(v),
            _ => {}
        }
    }

    /// The whole answer, masked.
    fn text(&self) -> String {
        let text = if self.blocks.is_empty() {
            self.result
                .as_ref()
                .filter(|r| r["is_error"] != true)
                .and_then(|r| r["result"].as_str())
                .unwrap_or_default()
                .to_string()
        } else {
            self.blocks.join("\n\n")
        };
        self.masker.mask_text(text.trim())
    }

    fn is_error(&self) -> bool {
        self.result
            .as_ref()
            .is_none_or(|r| r["is_error"] == true || r["subtype"] != "success")
    }

    /// Why there's no answer, masked.
    fn error(&self, code: Option<i32>, stderr: &[String]) -> String {
        if let Some(t) = self
            .result
            .as_ref()
            .and_then(|r| r["result"].as_str())
            .filter(|t| !t.trim().is_empty())
        {
            return self.masker.mask_text(t.trim());
        }
        if let Some(line) = stderr.iter().rev().find(|l| !l.trim().is_empty()) {
            return format!(
                "Claude Code couldn't answer: {}",
                self.masker.mask_text(line.trim())
            );
        }
        match code {
            Some(c) => format!("Claude Code ended with exit code {c} and no answer."),
            None => "Claude Code ended without an answer.".into(),
        }
    }
}

fn run_turn(turn: Turn, app: &Located, running: &Running, send: &dyn Fn(ChatEvent)) {
    let Turn {
        rel,
        mut chat,
        program,
        cwd,
        args,
        env,
        secrets,
        timeout,
        ..
    } = turn;
    let mut cmd = Command::new(&program);
    cmd.args(&args)
        .current_dir(&cwd)
        .env_clear()
        .envs(&env)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // SAFETY: setsid is async-signal-safe; it makes Claude Code lead its own
    // process group, so Stop reaches everything it starts.
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            send(ChatEvent::Error {
                message: format!("Couldn't start Claude Code: {e}"),
            });
            return;
        }
    };
    running.pgid.store(child.id() as i32, Ordering::SeqCst);
    if running.stopped.load(Ordering::SeqCst) {
        running.signal();
    }

    // A turn that runs too long is stopped.
    let watchdog = {
        let pgid = child.id() as i32;
        let deadline = Instant::now() + timeout;
        let done = Arc::new(AtomicBool::new(false));
        let timed_out = Arc::new(AtomicBool::new(false));
        let (d, t) = (done.clone(), timed_out.clone());
        let handle = std::thread::spawn(move || {
            while !d.load(Ordering::SeqCst) {
                if Instant::now() >= deadline {
                    t.store(true, Ordering::SeqCst);
                    stop_group(pgid);
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        (done, timed_out, handle)
    };

    let stderr = child.stderr.take();
    let errors = std::thread::spawn(move || {
        let mut lines: Vec<String> = Vec::new();
        if let Some(e) = stderr {
            for line in BufReader::new(e).lines().map_while(Result::ok) {
                lines.push(line);
                if lines.len() > 20 {
                    lines.remove(0);
                }
            }
        }
        lines
    });
    let mut answer = Answer::new(secrets);
    if let Some(stdout) = child.stdout.take() {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            answer.line(&line, send);
        }
    }
    let status = child.wait().ok();
    watchdog.0.store(true, Ordering::SeqCst);
    let _ = watchdog.2.join();
    running.done.store(true, Ordering::SeqCst);
    if watchdog.1.load(Ordering::SeqCst) {
        running.timed_out.store(true, Ordering::SeqCst);
    }
    let stderr = errors.join().unwrap_or_default();
    answer.flush(send);

    let text = answer.text();
    if answer.session_id.is_some() {
        chat.session_id = answer.session_id.clone();
    }
    let stopped = running.stopped.load(Ordering::SeqCst);
    let timed_out = running.timed_out.load(Ordering::SeqCst);
    let ok = !stopped
        && !timed_out
        && status.is_some_and(|s| s.success())
        && !answer.is_error()
        && !text.is_empty();
    // A stopped answer keeps what came; a failed one keeps the question.
    if (ok || stopped || timed_out) && !text.is_empty() {
        chat.messages.push(ChatMessage {
            role: Role::Assistant,
            text: text.clone(),
            at: now_iso(),
        });
    }
    if let Err(e) = save(app, &rel, &chat) {
        send(ChatEvent::Error {
            message: format!("Couldn't save the chat: {e}"),
        });
        return;
    }
    let event = if timed_out {
        ChatEvent::Error {
            message: "No answer within 20 minutes, so it was stopped.".into(),
        }
    } else if stopped {
        if text.is_empty() {
            ChatEvent::Error {
                message: "Stopped before Claude answered.".into(),
            }
        } else {
            ChatEvent::Done { text }
        }
    } else if let Some(resets) = answer.rate_limited.filter(|_| !ok) {
        ChatEvent::Error {
            message: format!(
                "{} hit its rate limit; it resets at {}.",
                chat.account
                    .as_deref()
                    .map(|a| format!("The {a} account"))
                    .unwrap_or_else(|| "Your Claude account".into()),
                crate::agents::connect::iso_utc(resets)
            ),
        }
    } else if ok {
        ChatEvent::Done { text }
    } else {
        ChatEvent::Error {
            message: answer.error(status.and_then(|s| s.code()), &stderr),
        }
    };
    send(event);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::scan::load_project;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    const NAME: &str = "acme__site-ABC-1-pr7";
    const CLIENT_TOKEN: &str = "jira-token-abcdef-123456";
    const ACCOUNT_TOKEN: &str = "sk-ant-oat01-account-token-9f2c";

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn script(path: &Path, body: &str) {
        write(path, &format!("#!/bin/sh\n{body}\n"));
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// An agents project with the `code-review` agent and the App, a client
    /// file with a secret, the agent's review files, and a stand-in claude
    /// that records its arguments, folder and environment, then prints the
    /// stream-json `CLAUDE_STREAM` names (an answer that quotes the secret).
    struct World {
        _tmp: tempfile::TempDir,
        root: PathBuf,
        projects: Vec<Project>,
        setup: ChatSetup,
        app: Located,
    }

    const STREAM: &str = r#"{"type":"system","subtype":"init","session_id":"sess-1"}
{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}},"session_id":"sess-1","parent_tool_use_id":null}
{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"It's fine: the token "}},"session_id":"sess-1","parent_tool_use_id":null}
{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"jira-token-abcdef-123456 isn't used."}},"session_id":"sess-1","parent_tool_use_id":null}
{"type":"assistant","message":{"content":[{"type":"text","text":"It's fine: the token jira-token-abcdef-123456 isn't used."}]},"session_id":"sess-1","parent_tool_use_id":null}
{"type":"result","subtype":"success","is_error":false,"result":"It's fine: the token jira-token-abcdef-123456 isn't used.","session_id":"sess-1"}"#;

    fn world(account: Option<&str>) -> World {
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap();
        let store = Store::in_data_dir(&root.join("data"));
        crate::clients::use_test_store(&store.dir);
        write(
            &root.join("agents/code-review/agent.json"),
            r#"{"name":"Code review","workspace":"pullRequest","permissions":"readOnly","model":"opus","account":"nobody"}"#,
        );
        write(&root.join("agents/code-review/SKILL.md"), "Review.\n");
        for d in READ_DIRS {
            fs::create_dir_all(root.join("agents/code-review/out").join(d)).unwrap();
        }
        write(
            &root.join(format!("agents/code-review/out/pulls/{NAME}.diff")),
            "+a\n",
        );
        write(
            &root.join("apps/code-review/app.json"),
            r#"{"name":"Code review","agents":["code-review"]}"#,
        );
        write(
            &root.join("tools/clients/Acme_Site.env"),
            &format!(
                "JIRA_API_TOKEN='{CLIENT_TOKEN}'\n{}",
                account
                    .map(|a| format!("CLAUDE_ACCOUNT='{a}'\n"))
                    .unwrap_or_default()
            ),
        );
        write(
            &root.join("manifests/agents.devspace.json"),
            r#"{"id":"agents","name":"Agents","root":"../agents","agents":"*/agent.json","apps":"../apps/*/app.json","clients":["../tools/clients/*.env"],"configFiles":[{"path":"../tools/clients/*.env","label":"Clients","format":"dotenv"}],"private":["keys"]}"#,
        );
        let projects = vec![load_project(
            &root.join("manifests/agents.devspace.json"),
            1,
        )];
        assert!(projects[0].errors.is_empty(), "{:?}", projects[0].errors);
        let app = super::super::locate(&projects, "agents", "code-review").unwrap();
        script(
            &root.join("bin/claude"),
            r#"d="$(dirname "$0")"
for a in "$@"; do printf '%s\0' "$a"; done > "$d/args-$CHAT_N"
pwd > "$d/cwd-$CHAT_N"
echo "scrub=$CLAUDE_CODE_SUBPROCESS_ENV_SCRUB token=${CLAUDE_CODE_OAUTH_TOKEN:-unset} config=${CLAUDE_CONFIG_DIR:-unset} mcp=$ENABLE_CLAUDEAI_MCP_SERVERS ca=${NODE_USE_SYSTEM_CA:-unset} account=${CLAUDE_ACCOUNT:-unset}" > "$d/env-$CHAT_N"
if [ -n "$CHAT_SLEEP" ]; then echo '{"type":"system","subtype":"init","session_id":"sess-1"}'; sleep "$CHAT_SLEEP"; fi
cat "$CHAT_STREAM""#,
        );
        write(&root.join("bin/stream.jsonl"), STREAM);
        let env = BTreeMap::from([
            ("PATH".to_string(), "/usr/bin:/bin".to_string()),
            ("HOME".to_string(), root.to_string_lossy().into_owned()),
            ("NODE_USE_SYSTEM_CA".to_string(), "1".to_string()),
            ("CLAUDE_ACCOUNT".to_string(), "leaked".to_string()),
            (
                "CHAT_STREAM".to_string(),
                root.join("bin/stream.jsonl").to_string_lossy().into_owned(),
            ),
            ("CHAT_N".to_string(), "1".to_string()),
        ]);
        let setup = ChatSetup {
            claude: root.join("bin/claude"),
            worktrees: root.join("data/worktrees"),
            store,
            env,
            timeout: TURN_TIMEOUT,
        };
        World {
            _tmp: tmp,
            root,
            projects,
            setup,
            app,
        }
    }

    fn context() -> ChatContext {
        ChatContext {
            report_name: NAME.into(),
            prompt: "The comment on web/a.ts:12: keep the exclusions?".into(),
            client: Some("Acme_Site".into()),
            account: None,
            voice_guide: None,
        }
    }

    const CHAT: &str = "chats/acme__site-ABC-1-pr7/c1.json";

    fn prepare_turn(w: &World, message: &str) -> AppsResult<Turn> {
        prepare(
            &w.setup,
            &w.projects,
            &w.app,
            "agents",
            "code-review",
            CHAT,
            &context(),
            message,
        )
    }

    /// Runs a turn to its end, returning its events.
    fn send(w: &World, chats: &Chats, message: &str) -> Vec<ChatEvent> {
        let turn = prepare_turn(w, message).unwrap();
        let file = turn.file.clone();
        let app = super::super::locate(&w.projects, "agents", "code-review").unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        chats
            .start(turn, app, move |e| {
                let _ = tx.send(e);
            })
            .unwrap();
        let mut events = Vec::new();
        while let Ok(e) = rx.recv_timeout(Duration::from_secs(20)) {
            let end = !matches!(e, ChatEvent::Text { .. });
            events.push(e);
            if end {
                break;
            }
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        while chats.is_running(&file) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        events
    }

    fn read(w: &World, name: &str) -> String {
        fs::read_to_string(w.root.join("bin").join(name)).unwrap()
    }

    fn args(w: &World, n: u32) -> Vec<String> {
        read(w, &format!("args-{n}"))
            .split_terminator('\0')
            .map(String::from)
            .collect()
    }

    fn after(args: &[String], flag: &str) -> String {
        args[args
            .iter()
            .position(|a| a == flag)
            .unwrap_or_else(|| panic!("{flag}"))
            + 1]
        .clone()
    }

    fn saved(w: &World) -> ChatFile {
        let text = w.app.read_file(CHAT).unwrap().unwrap().text;
        serde_json::from_str(&text).unwrap()
    }

    /// A voice guide in the agent's folder joins the system prompt without its
    /// front matter; one outside it, or not Markdown, is refused.
    #[test]
    fn adds_the_voice_guide_to_the_system_prompt() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("agent");
        std::fs::create_dir_all(dir.join("skills")).unwrap();
        std::fs::write(
            dir.join("skills/review-comments.md"),
            "---\nname: review-comments\n---\n\n# Voice\n\nShort, lower case, no sign-off.\n",
        )
        .unwrap();
        std::fs::write(tmp.path().join("outside.md"), "x").unwrap();

        assert_eq!(system_prompt(&dir, None).unwrap(), SYSTEM_PROMPT);
        let p = system_prompt(&dir, Some("skills/review-comments.md")).unwrap();
        assert!(p.starts_with(SYSTEM_PROMPT));
        assert!(p.contains("in the user's own voice"));
        assert!(
            p.ends_with("# Voice\n\nShort, lower case, no sign-off."),
            "{p}"
        );
        assert!(!p.contains("name: review-comments"));
        for bad in [
            "../outside.md",
            "/etc/hosts.md",
            ".hidden.md",
            "skills/review-comments.txt",
        ] {
            assert!(system_prompt(&dir, Some(bad)).is_err(), "{bad}");
        }
        assert!(system_prompt(&dir, Some("skills/missing.md")).is_err());
    }

    #[test]
    fn a_first_turn_saves_the_session_and_both_messages_and_the_second_resumes() {
        let mut w = world(None);
        let chats = Chats::default();
        let events = send(&w, &chats, "Why is this a problem?");

        // Streamed, with the client's secret masked in every piece.
        let streamed: String = events
            .iter()
            .filter_map(|e| match e {
                ChatEvent::Text { delta } => Some(delta.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(streamed, "It's fine: the token •••• isn't used.");
        assert_eq!(
            events.last(),
            Some(&ChatEvent::Done {
                text: "It's fine: the token •••• isn't used.".into()
            })
        );

        let chat = saved(&w);
        assert_eq!(chat.session_id.as_deref(), Some("sess-1"));
        assert_eq!(chat.account, None);
        assert_eq!(chat.messages.len(), 2);
        assert_eq!(chat.messages[0].role, Role::User);
        assert_eq!(chat.messages[0].text, "Why is this a problem?");
        assert_eq!(chat.messages[1].role, Role::Assistant);
        assert_eq!(
            chat.messages[1].text,
            "It's fine: the token •••• isn't used."
        );
        assert!(chat.messages[1].at.ends_with('Z'));
        let raw = fs::read_to_string(w.app.data_path(CHAT).unwrap()).unwrap();
        assert!(!raw.contains(CLIENT_TOKEN));
        let mode = fs::metadata(w.app.data_path(CHAT).unwrap())
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);

        // The opening prompt: the App's context, the review's files, the question.
        let first = args(&w, 1);
        assert_eq!(first[0], "-p");
        assert!(first[1].starts_with("The comment on web/a.ts:12"));
        assert!(first[1].contains(&format!("pulls/{NAME}.diff")));
        assert!(first[1].contains("isn't on this Mac any more"));
        assert!(first[1].ends_with("My question: Why is this a problem?"));
        assert!(!first.contains(&"--resume".to_string()));
        // agent.json's model and account aren't the chat's.
        assert!(!first.contains(&"--model".to_string()));

        // The second turn resumes the session with the question alone.
        w.setup.env.insert("CHAT_N".into(), "2".into());
        let events = send(&w, &chats, "And the tests?");
        assert!(matches!(events.last(), Some(ChatEvent::Done { .. })));
        let second = args(&w, 2);
        assert_eq!(&second[..4], ["--resume", "sess-1", "-p", "And the tests?"]);
        assert_eq!(saved(&w).messages.len(), 4);
    }

    #[test]
    fn only_read_only_tools_no_mcp_and_the_runners_settings() {
        let w = world(None);
        let chats = Chats::default();
        send(&w, &chats, "Why?");
        let a = args(&w, 1);
        let out = w.root.join("agents/code-review/out");

        assert_eq!(after(&a, "--tools"), "Read,Grep,Glob");
        assert_eq!(after(&a, "--allowedTools"), "Read,Grep,Glob");
        assert_eq!(after(&a, "--permission-mode"), "dontAsk");
        assert!(a.contains(&"--strict-mcp-config".to_string()));
        assert_eq!(after(&a, "--setting-sources"), "user");
        assert!(!a.contains(&"--mcp-config".to_string()));
        assert!(!a.contains(&"--plugin-dir".to_string()));
        // No limit on its turns: the user can stop it.
        assert!(!a.contains(&"--max-turns".to_string()));
        assert_eq!(after(&a, "--output-format"), "stream-json");
        assert!(a.contains(&"--include-partial-messages".to_string()));
        assert!(after(&a, "--append-system-prompt").contains("never write, edit, post"));
        let denied: Vec<String> = after(&a, "--disallowedTools")
            .split(',')
            .map(String::from)
            .collect();
        for t in [
            "Write",
            "Edit",
            "NotebookEdit",
            "Agent",
            "WebFetch",
            "WebSearch",
            "ScheduleWakeup",
            "CronCreate",
        ] {
            assert!(denied.contains(&t.to_string()), "{t} in {denied:?}");
        }
        // Only the review's files beside the folder it works in.
        let dirs: Vec<&String> = a
            .iter()
            .enumerate()
            .filter(|(i, _)| *i > 0 && a[i - 1] == "--add-dir")
            .map(|(_, d)| d)
            .collect();
        assert_eq!(
            dirs,
            ["pulls", "reports", "tickets"]
                .map(|d| out.join(d).to_string_lossy().into_owned())
                .iter()
                .collect::<Vec<_>>()
        );

        let settings: Value = serde_json::from_str(&after(&a, "--settings")).unwrap();
        assert_eq!(settings["attribution"]["commit"], "");
        assert_eq!(settings["sandbox"]["enabled"], true);
        assert_eq!(settings["sandbox"]["allowUnsandboxedCommands"], false);
        assert_eq!(settings["sandbox"]["network"]["strictAllowlist"], true);
        assert_eq!(
            settings["sandbox"]["network"]["allowedDomains"],
            serde_json::json!([])
        );
        let deny_read: Vec<String> = settings["sandbox"]["filesystem"]["denyRead"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        for want in [
            w.setup.store.dir.clone(),
            w.setup.store.claude_config_root(),
            w.root.join("tools/clients/*.env"),
            w.root.join("tools/accounts"),
            w.root.join("agents/keys"),
        ] {
            let want = want.to_string_lossy().into_owned();
            assert!(deny_read.contains(&want), "{want} in {deny_read:?}");
        }
        let rules = settings["permissions"]["deny"].to_string();
        for d in ["pulls", "reports", "tickets"] {
            let dir = out.join(d).to_string_lossy().into_owned();
            assert!(rules.contains(&format!("Edit(/{dir}/**)")), "{rules}");
            assert!(rules.contains(&format!("Write(/{dir}/**)")), "{rules}");
        }
        // Edits in the folder it works in are refused too.
        let work = w.app.data_path("chats/work").unwrap();
        assert!(rules.contains(&format!("Edit(/{}/**)", work.display())));

        // The environment: scrubbed, no claude.ai connectors, no run choices.
        assert_eq!(
            read(&w, "env-1").trim(),
            "scrub=1 token=unset config=unset mcp=false ca=unset account=unset"
        );
    }

    #[test]
    fn works_in_the_reviews_worktree_with_git_reads_when_it_exists() {
        let w = world(None);
        let chats = Chats::default();
        // No worktree: the empty folder in the App's data.
        send(&w, &chats, "Why?");
        let work = w.app.data_path("chats/work").unwrap();
        assert_eq!(read(&w, "cwd-1").trim(), work.to_string_lossy());

        let wt = w.setup.worktrees.join("code-review").join(NAME);
        fs::create_dir_all(&wt).unwrap();
        let mut w = w;
        w.setup.env.insert("CHAT_N".into(), "2".into());
        // A new chat file, so this is an opening turn.
        fs::remove_file(w.app.data_path(CHAT).unwrap()).unwrap();
        send(&w, &chats, "Why?");
        assert_eq!(read(&w, "cwd-2").trim(), wt.to_string_lossy());
        let a = args(&w, 2);
        assert!(a[1].contains("You're in the pull request's worktree"));
        assert_eq!(after(&a, "--tools"), "Read,Grep,Glob,Bash");
        let allowed = after(&a, "--allowedTools");
        assert!(allowed.starts_with("Read,Grep,Glob,Bash(git log:*)"));
        assert!(!allowed.contains("Bash(ls"));
        assert!(!allowed.contains("Write"));
        let settings: Value = serde_json::from_str(&after(&a, "--settings")).unwrap();
        let allow = settings["permissions"]["allow"].to_string();
        assert!(
            allow.contains(&format!("Bash(git -C {} log:*)", wt.display())),
            "{allow}"
        );
        let rules = settings["permissions"]["deny"].to_string();
        assert!(rules.contains(&format!("Write(/{}/**)", wt.display())));
    }

    #[test]
    fn a_devspace_account_gives_its_token_and_config_folder() {
        let w = world(Some("work"));
        w.setup
            .store
            .add_account("work", ACCOUNT_TOKEN, "2026-11-06")
            .unwrap();
        let path = w.setup.store.dir.join("claude-accounts/work.env");
        w.setup
            .store
            .save_account(
                "work",
                &crate::config::version(&path),
                &crate::clients::accounts::AccountChanges {
                    model: Some("sonnet".into()),
                    ..Default::default()
                },
                "2026-11-06",
            )
            .unwrap();
        let chats = Chats::default();
        // The stand-in answers with the token: it's masked.
        write(
            &w.root.join("bin/stream.jsonl"),
            &STREAM.replace(CLIENT_TOKEN, ACCOUNT_TOKEN),
        );
        let events = send(&w, &chats, "Why?");
        let config = w.setup.store.claude_config_root().join("work");
        assert_eq!(
            read(&w, "env-1").trim(),
            format!(
                "scrub=1 token={ACCOUNT_TOKEN} config={} mcp=false ca=unset account=unset",
                config.display()
            )
        );
        let a = args(&w, 1);
        assert!(!a.iter().any(|x| x.contains(ACCOUNT_TOKEN)));
        assert_eq!(after(&a, "--model"), "sonnet");
        assert!(!format!("{events:?}").contains(ACCOUNT_TOKEN), "{events:?}");
        let chat = saved(&w);
        assert_eq!(chat.account.as_deref(), Some("work"));
        assert!(!format!("{chat:?}").contains(ACCOUNT_TOKEN));

        // The review's account wins over the client's for a new chat; a chat
        // with a session stays on its own.
        let turn = prepare(
            &w.setup,
            &w.projects,
            &w.app,
            "agents",
            "code-review",
            "chats/x/new.json",
            &ChatContext {
                account: Some("nobody-here".into()),
                ..context()
            },
            "Why?",
        );
        assert!(
            matches!(&turn, Err(AppsError::Invalid(m)) if m.contains("nobody-here")),
            "{:?}",
            turn.err()
        );
        let resumed = prepare(
            &w.setup,
            &w.projects,
            &w.app,
            "agents",
            "code-review",
            CHAT,
            &ChatContext {
                account: Some("nobody-here".into()),
                ..context()
            },
            "And?",
        )
        .unwrap();
        assert_eq!(
            resumed.env.get("CLAUDE_CONFIG_DIR").map(String::as_str),
            Some(config.to_string_lossy().as_ref())
        );
    }

    #[test]
    fn one_turn_at_a_time_and_stop_ends_it() {
        let mut w = world(None);
        w.setup.env.insert("CHAT_SLEEP".into(), "30".into());
        let chats = Chats::default();
        let turn = prepare_turn(&w, "Why?").unwrap();
        let file = turn.file.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let app = super::super::locate(&w.projects, "agents", "code-review").unwrap();
        chats
            .start(turn, app, move |e| {
                let _ = tx.send(e);
            })
            .unwrap();
        // The question is saved at once.
        assert_eq!(saved(&w).messages.len(), 1);

        let again = prepare_turn(&w, "Hello?").unwrap();
        let app = super::super::locate(&w.projects, "agents", "code-review").unwrap();
        assert!(matches!(
            chats.start(again, app, |_| {}),
            Err(AppsError::Invalid(m)) if m.contains("still answering")
        ));

        // Wait for it to start, then stop it.
        let deadline = Instant::now() + Duration::from_secs(10);
        while !w.root.join("bin/env-1").exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        let started = Instant::now();
        assert!(chats.stop(&file));
        let event = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(
            event,
            ChatEvent::Error {
                message: "Stopped before Claude answered.".into()
            }
        );
        assert!(started.elapsed() < Duration::from_secs(8));
        let deadline = Instant::now() + Duration::from_secs(5);
        while chats.is_running(&file) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!chats.is_running(&file));
        // The session it started is kept, with the question.
        let chat = saved(&w);
        assert_eq!(chat.session_id.as_deref(), Some("sess-1"));
        assert_eq!(chat.messages.len(), 1);
        assert!(!chats.stop(&file));
    }

    #[test]
    fn a_turn_over_its_time_is_stopped() {
        let mut w = world(None);
        w.setup.env.insert("CHAT_SLEEP".into(), "30".into());
        w.setup.timeout = Duration::from_millis(300);
        let chats = Chats::default();
        let events = send(&w, &chats, "Why?");
        assert_eq!(
            events.last(),
            Some(&ChatEvent::Error {
                message: "No answer within 20 minutes, so it was stopped.".into()
            })
        );
    }

    #[test]
    fn refuses_paths_outside_chats_and_bad_names() {
        let w = world(None);
        let try_path = |path: &str, name: &str, message: &str| {
            prepare(
                &w.setup,
                &w.projects,
                &w.app,
                "agents",
                "code-review",
                path,
                &ChatContext {
                    report_name: name.into(),
                    ..context()
                },
                message,
            )
            .err()
        };
        for bad in [
            "state/a.json",
            "chats/work/a.json",
            "chats/a.txt",
            "chats/../x.json",
            "/etc/x.json",
        ] {
            assert!(try_path(bad, NAME, "Why?").is_some(), "{bad}");
        }
        for bad in ["../x", "a/b", ".x", ""] {
            assert!(try_path(CHAT, bad, "Why?").is_some(), "{bad}");
        }
        assert!(try_path(CHAT, NAME, "  ").is_some());
        // An unknown agent.
        assert!(
            prepare(
                &w.setup,
                &w.projects,
                &w.app,
                "agents",
                "other",
                CHAT,
                &context(),
                "Why?"
            )
            .is_err()
        );
    }

    #[test]
    fn an_error_result_is_reported_and_the_question_kept() {
        let w = world(None);
        write(
            &w.root.join("bin/stream.jsonl"),
            r#"{"type":"system","subtype":"init","session_id":"sess-9"}
{"type":"result","subtype":"error_during_execution","is_error":true,"result":"Something broke.","session_id":"sess-9"}"#,
        );
        let chats = Chats::default();
        let events = send(&w, &chats, "Why?");
        assert_eq!(
            events.last(),
            Some(&ChatEvent::Error {
                message: "Something broke.".into()
            })
        );
        let chat = saved(&w);
        assert_eq!(chat.messages.len(), 1);
        assert_eq!(chat.session_id.as_deref(), Some("sess-9"));
    }

    #[test]
    fn without_partial_messages_each_block_is_streamed_whole() {
        let mut a = Answer::new(vec!["secret-value-1".into()]);
        let sent = Mutex::new(Vec::new());
        let send = |e: ChatEvent| sent.lock().unwrap().push(e);
        a.line(
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"First, secret-value-1."},{"type":"tool_use","name":"Read","input":{}}]},"parent_tool_use_id":null}"#,
            &send,
        );
        a.line(
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Then."}]},"parent_tool_use_id":"toolu_1"}"#,
            &send,
        );
        a.line(
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Done."}]},"parent_tool_use_id":null}"#,
            &send,
        );
        a.flush(&send);
        let streamed: String = sent
            .lock()
            .unwrap()
            .iter()
            .map(|e| match e {
                ChatEvent::Text { delta } => delta.clone(),
                _ => String::new(),
            })
            .collect();
        assert_eq!(streamed, "First, ••••.\n\nDone.");
        assert_eq!(a.text(), "First, ••••.\n\nDone.");
    }
}
