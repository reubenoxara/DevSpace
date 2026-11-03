//! Long-running services from a manifest's `services`, such as code-review's
//! review UI. Unlike runs, they belong to the app: they're started on request,
//! kept in memory, and stopped when DevSpace quits.
//!
//! A service gets a free port from its default in `port.env`, runs in its own
//! process group (so Stop reaches its children), and counts as running once the
//! port answers. Its output is kept in memory with secrets masked, and its link
//! is the first match of `urlPattern` in that output, or `http://127.0.0.1:<port>/`.

use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use regex::Regex;
use serde::Serialize;
use specta::Type;

use crate::manifest::types::Service;
use crate::runs::redact::{self, Redactor};
use crate::runs::{process_alive, runner::signal_group};

/// Output kept per service.
const MAX_LOG: usize = 256 * 1024;
/// How long to wait for the port to answer before calling it failed.
const READY_TIMEOUT: Duration = Duration::from_secs(60);
/// Between SIGTERM and SIGKILL when stopping.
const STOP_GRACE: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ServiceStatus {
    /// Not started since DevSpace opened.
    Idle,
    /// Started; its port hasn't answered yet.
    Starting,
    Running,
    /// Stopped from DevSpace.
    Stopped,
    /// Ended by itself, or never answered on its port.
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ServiceInfo {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub status: ServiceStatus,
    pub port: Option<u16>,
    /// The page to show, once known.
    pub url: Option<String>,
    /// Seconds since 1970.
    pub started_at: Option<u32>,
    pub exit_code: Option<i32>,
    pub error: Option<String>,
    /// Whether the page lets DevSpace show it in a frame: `None` until checked.
    /// Pages that send `frame-ancestors 'none'` or `X-Frame-Options: DENY`
    /// only open in the browser.
    pub embeddable: Option<bool>,
}

struct Instance {
    pgid: i32,
    port: Option<u16>,
    started_at: u32,
    state: Mutex<State>,
}

struct State {
    status: ServiceStatus,
    url: Option<String>,
    log: Vec<u8>,
    exit_code: Option<i32>,
    error: Option<String>,
    stop_requested: bool,
    embeddable: Option<bool>,
    embed_checked: bool,
}

type OnChange = Arc<dyn Fn() + Send + Sync>;

/// The running (and recently ended) services, by `project_id/service_id`.
///
/// With a records folder, each running service also has a small file there
/// (its process group and start time), so a DevSpace that was killed or
/// crashed can stop what it left running the next time it starts.
#[derive(Default)]
pub struct Services {
    instances: Mutex<HashMap<String, Arc<Instance>>>,
    records: Option<PathBuf>,
}

fn key(project_id: &str, service_id: &str) -> String {
    format!("{project_id}/{service_id}")
}

/// What a service needs from its project to start.
pub struct Launch<'a> {
    pub project_id: &'a str,
    pub root: &'a Path,
    pub service: &'a Service,
    /// The user's login-shell environment.
    pub env: &'a BTreeMap<String, String>,
    /// Dotenv files whose secret values are masked in the output.
    pub secret_files: &'a [PathBuf],
}

impl Services {
    pub fn with_records(dir: PathBuf) -> Self {
        Self {
            instances: Mutex::default(),
            records: Some(dir),
        }
    }

    /// Stops services an earlier DevSpace started and didn't stop (it was
    /// killed or crashed). A recorded group is only signalled if its leader
    /// still has the recorded start time, so a reused pid is left alone.
    /// Returns how many were stopped.
    pub fn stop_leftovers(&self) -> usize {
        let Some(dir) = &self.records else {
            return 0;
        };
        let mut stopped = 0;
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "pid")
                && let Ok(text) = std::fs::read_to_string(&path)
                && let Some((pgid, started)) = text.split_once('\n')
                && let Ok(pgid) = pgid.trim().parse::<i32>()
                && pgid > 1
                && process_start(pgid).as_deref() == Some(started.trim())
            {
                let _ = signal_group(pgid, libc::SIGTERM);
                let deadline = Instant::now() + Duration::from_secs(3);
                while group_running(pgid) && Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(50));
                }
                if group_running(pgid) {
                    let _ = signal_group(pgid, libc::SIGKILL);
                }
                stopped += 1;
            }
            let _ = std::fs::remove_file(&path);
        }
        stopped
    }

    pub fn info(&self, project_id: &str, service: &Service) -> ServiceInfo {
        let instance = self.get(project_id, &service.id);
        let mut info = ServiceInfo {
            id: service.id.clone(),
            name: service.name.clone(),
            description: service.description.clone(),
            status: ServiceStatus::Idle,
            port: None,
            url: None,
            started_at: None,
            exit_code: None,
            error: None,
            embeddable: None,
        };
        if let Some(i) = instance {
            let s = lock(&i.state);
            info.status = s.status;
            info.port = i.port;
            info.url = s.url.clone();
            info.started_at = Some(i.started_at);
            info.exit_code = s.exit_code;
            info.error = s.error.clone();
            info.embeddable = s.embeddable;
        }
        info
    }

    /// The service's output so far, secrets masked and colour codes removed.
    pub fn log(&self, project_id: &str, service_id: &str) -> String {
        self.get(project_id, service_id)
            .map(|i| strip_ansi(&String::from_utf8_lossy(&lock(&i.state).log)))
            .unwrap_or_default()
    }

    fn get(&self, project_id: &str, service_id: &str) -> Option<Arc<Instance>> {
        lock(&self.instances)
            .get(&key(project_id, service_id))
            .cloned()
    }

    /// Starts the service unless it's already starting or running.
    pub fn start(&self, launch: Launch, on_change: OnChange) -> std::io::Result<()> {
        let k = key(launch.project_id, &launch.service.id);
        if let Some(i) = self.get(launch.project_id, &launch.service.id)
            && matches!(
                lock(&i.state).status,
                ServiceStatus::Starting | ServiceStatus::Running
            )
        {
            return Ok(());
        }
        let record = self
            .records
            .as_ref()
            .map(|dir| dir.join(format!("{}.pid", k.replace('/', "__"))));
        let instance = spawn(&launch, on_change, record)?;
        lock(&self.instances).insert(k, instance);
        Ok(())
    }

    /// SIGTERM to the service's process group, SIGKILL after a grace period.
    pub fn stop(&self, project_id: &str, service_id: &str) {
        if let Some(i) = self.get(project_id, service_id) {
            stop_instance(&i);
        }
    }

    /// Stops it and waits (up to the grace period and a bit) for it to end.
    pub fn stop_and_wait(&self, project_id: &str, service_id: &str) {
        if let Some(i) = self.get(project_id, service_id) {
            stop_instance(&i);
            wait_ended(&i, STOP_GRACE + Duration::from_secs(1));
        }
    }

    /// Stops every service, for when DevSpace quits: SIGTERM to all, a short
    /// wait, then SIGKILL to any left.
    pub fn stop_all(&self) {
        let all: Vec<_> = lock(&self.instances).values().cloned().collect();
        for i in &all {
            if is_active(i) {
                lock(&i.state).stop_requested = true;
                let _ = signal_group(i.pgid, libc::SIGTERM);
            }
        }
        let deadline = Instant::now() + Duration::from_secs(2);
        while all.iter().any(|i| group_running(i.pgid)) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        for i in &all {
            if group_running(i.pgid) {
                let _ = signal_group(i.pgid, libc::SIGKILL);
            }
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn is_active(i: &Instance) -> bool {
    matches!(
        lock(&i.state).status,
        ServiceStatus::Starting | ServiceStatus::Running
    )
}

fn group_running(pgid: i32) -> bool {
    // SAFETY: signal 0 to a process group only checks it exists.
    unsafe { libc::kill(-pgid, 0) == 0 }
}

fn stop_instance(i: &Arc<Instance>) {
    if !is_active(i) {
        return;
    }
    lock(&i.state).stop_requested = true;
    let _ = signal_group(i.pgid, libc::SIGTERM);
    let pgid = i.pgid;
    std::thread::spawn(move || {
        let deadline = Instant::now() + STOP_GRACE;
        while group_running(pgid) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(100));
        }
        if group_running(pgid) {
            let _ = signal_group(pgid, libc::SIGKILL);
        }
    });
}

fn wait_ended(i: &Instance, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    while is_active(i) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The first port from `from` that nothing on 127.0.0.1 is listening on.
pub fn free_port(from: u16) -> Option<u16> {
    (from..=from.saturating_add(100)).find(|&p| TcpListener::bind((Ipv4Addr::LOCALHOST, p)).is_ok())
}

/// When the process with this pid started, as `ps` prints it.
fn process_start(pid: i32) -> Option<String> {
    let out = Command::new("/bin/ps")
        .args(["-o", "lstart=", "-p", &pid.to_string()])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && !text.is_empty()).then_some(text)
}

/// Writes the record that lets a later DevSpace stop this group.
fn write_record(path: &Path, pgid: i32) {
    if let Some(started) = process_start(pgid) {
        let _ = std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")));
        let _ = std::fs::write(path, format!("{pgid}\n{started}\n"));
    }
}

fn spawn(
    launch: &Launch,
    on_change: OnChange,
    record: Option<PathBuf>,
) -> std::io::Result<Arc<Instance>> {
    let service = launch.service;
    let cwd = launch.root.join(service.cwd.as_deref().unwrap_or("."));
    let mut env = launch.env.clone();
    env.extend(service.set_env.clone());
    let port = match &service.port {
        Some(p) => {
            let port = free_port(p.default).ok_or_else(|| {
                std::io::Error::other(format!(
                    "No free port from {} to {}",
                    p.default,
                    p.default + 100
                ))
            })?;
            env.insert(p.env.clone(), port.to_string());
            Some(port)
        }
        None => None,
    };
    // `./review-ui.sh` is relative to the service's folder, not DevSpace's.
    let program = match service.command.first() {
        Some(p) if p.contains('/') && !p.starts_with('/') => cwd.join(p),
        Some(p) => PathBuf::from(p),
        None => return Err(std::io::Error::other("The service has no command")),
    };

    let mut command = Command::new(&program);
    command
        .args(&service.command[1..])
        .current_dir(&cwd)
        .env_clear()
        .envs(&env)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // SAFETY: setsid is async-signal-safe; it makes the service lead its own
    // process group so Stop reaches everything it starts.
    unsafe {
        command.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let mut child = command.spawn()?;
    let pgid = child.id() as i32;
    if let Some(path) = &record {
        write_record(path, pgid);
    }

    let secrets = redact::secrets_from_env(env.clone())
        .into_iter()
        .chain(redact::secrets_from_files(launch.secret_files))
        .collect::<Vec<_>>();
    let pattern = service
        .url_pattern
        .as_deref()
        .and_then(|p| Regex::new(p).ok());
    let instance = Instance {
        pgid,
        port,
        started_at: SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_secs() as u32)
            .unwrap_or(0),
        state: Mutex::new(State {
            status: ServiceStatus::Starting,
            url: match (&pattern, port) {
                (None, Some(p)) => Some(format!("http://127.0.0.1:{p}/")),
                _ => None,
            },
            log: Vec::new(),
            exit_code: None,
            error: None,
            stop_requested: false,
            embeddable: None,
            embed_checked: false,
        }),
    };
    let instance = Arc::new(instance);

    for stream in [
        child
            .stdout
            .take()
            .map(|s| Box::new(s) as Box<dyn Read + Send>),
        child
            .stderr
            .take()
            .map(|s| Box::new(s) as Box<dyn Read + Send>),
    ]
    .into_iter()
    .flatten()
    {
        let i = instance.clone();
        let secrets = secrets.clone();
        let pattern = pattern.clone();
        let on_change = on_change.clone();
        std::thread::spawn(move || {
            read_output(stream, &i, Redactor::new(secrets), pattern, &on_change)
        });
    }

    // Running once the port answers; failed if it never does.
    if let Some(port) = port {
        let i = instance.clone();
        let on_change = on_change.clone();
        std::thread::spawn(move || {
            let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
            let deadline = Instant::now() + READY_TIMEOUT;
            while Instant::now() < deadline && lock(&i.state).status == ServiceStatus::Starting {
                if TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_ok() {
                    let mut s = lock(&i.state);
                    if s.status == ServiceStatus::Starting {
                        s.status = ServiceStatus::Running;
                    }
                    drop(s);
                    on_change();
                    check_embedding(&i, &on_change);
                    return;
                }
                std::thread::sleep(Duration::from_millis(200));
            }
            let mut s = lock(&i.state);
            if s.status == ServiceStatus::Starting {
                s.error = Some(format!("Nothing answered on port {port} within a minute."));
                drop(s);
                stop_instance(&i);
                on_change();
            }
        });
    } else {
        lock(&instance.state).status = ServiceStatus::Running;
        check_embedding(&instance, &on_change);
    }

    // Record how it ended.
    {
        let i = instance.clone();
        let on_change = on_change.clone();
        std::thread::spawn(move || {
            let code = child.wait().ok().and_then(|s| s.code());
            // Let the output readers finish what's in the pipes.
            std::thread::sleep(Duration::from_millis(100));
            let mut s = lock(&i.state);
            s.exit_code = code;
            s.status = if s.stop_requested && s.error.is_none() {
                ServiceStatus::Stopped
            } else {
                if s.error.is_none() {
                    s.error = Some(match code {
                        Some(c) => format!("It stopped by itself with exit code {c}."),
                        None => "It was stopped by a signal.".into(),
                    });
                }
                ServiceStatus::Failed
            };
            drop(s);
            // Anything it started in its group goes too.
            if process_alive(i.pgid) || group_running(i.pgid) {
                let _ = signal_group(i.pgid, libc::SIGTERM);
            }
            if let Some(path) = &record {
                let _ = std::fs::remove_file(path);
            }
            on_change();
        });
    }
    on_change();
    Ok(instance)
}

/// Appends output to the log, masked, and looks for the service's link in it.
fn read_output(
    mut stream: Box<dyn Read + Send>,
    instance: &Arc<Instance>,
    mut redactor: Redactor,
    pattern: Option<Regex>,
    on_change: &OnChange,
) {
    let mut buf = [0u8; 8192];
    // The current unfinished line, for finding the link in raw output.
    let mut line = String::new();
    loop {
        let n = match stream.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        let masked = redactor.feed(&buf[..n]);
        let mut found = None;
        if let Some(re) = &pattern {
            line.push_str(&String::from_utf8_lossy(&buf[..n]));
            while let Some(end) = line.find('\n') {
                let text: String = line.drain(..=end).collect();
                if found.is_none() {
                    found = re.find(&strip_ansi(&text)).map(|m| m.as_str().to_string());
                }
            }
            // A link longer than this would be odd; don't hold on to endless output.
            if line.len() > 8192 {
                line.clear();
            }
        }
        let mut s = lock(&instance.state);
        append(&mut s.log, &masked);
        let new_url = found.is_some() && s.url.is_none();
        if new_url {
            s.url = found;
        }
        drop(s);
        if new_url {
            on_change();
            check_embedding(instance, on_change);
        }
    }
    let rest = redactor.finish();
    append(&mut lock(&instance.state).log, &rest);
}

/// Once the service is running and its link is known, asks the page once
/// whether it may be shown in a frame. A check that fails counts as allowed,
/// so the frame is tried.
fn check_embedding(instance: &Arc<Instance>, on_change: &OnChange) {
    let mut s = lock(&instance.state);
    let url = match (&s.url, s.status, s.embed_checked) {
        (Some(url), ServiceStatus::Running, false) => url.clone(),
        _ => return,
    };
    s.embed_checked = true;
    drop(s);
    let i = instance.clone();
    let on_change = on_change.clone();
    std::thread::spawn(move || {
        let allowed = page_headers(&url).is_none_or(|h| frame_allowed(&h));
        lock(&i.state).embeddable = Some(allowed);
        on_change();
    });
}

/// The response headers of a GET for a page on this Mac (`127.0.0.1` or
/// `localhost` only), lowercased.
fn page_headers(url: &str) -> Option<String> {
    use std::io::Write;
    let rest = url.strip_prefix("http://")?;
    let (host, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let (name, port) = host.rsplit_once(':')?;
    if name != "127.0.0.1" && name != "localhost" {
        return None;
    }
    let port: u16 = port.parse().ok()?;
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"
    )
    .ok()?;
    let mut head = Vec::new();
    let mut buf = [0u8; 4096];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") && head.len() < 64 * 1024 {
        match stream.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => head.extend_from_slice(&buf[..n]),
        }
    }
    let text = String::from_utf8_lossy(&head).to_ascii_lowercase();
    Some(
        text.split("\r\n\r\n")
            .next()
            .unwrap_or_default()
            .to_string(),
    )
}

/// Whether headers (lowercased) let DevSpace's window frame the page:
/// `X-Frame-Options` must be absent, and `frame-ancestors`, if set, must name
/// `*` or the app's origin (`tauri://localhost`, or the dev server on localhost).
fn frame_allowed(headers: &str) -> bool {
    for line in headers.lines() {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match name.trim() {
            "x-frame-options" => return false,
            "content-security-policy" => {
                for directive in value.split(';') {
                    let mut parts = directive.split_whitespace();
                    if parts.next() == Some("frame-ancestors") {
                        let ok = parts.any(|src| {
                            src == "*"
                                || src == "tauri://localhost"
                                || src == "http://tauri.localhost"
                                || src.starts_with("http://localhost")
                        });
                        if !ok {
                            return false;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    true
}

fn append(log: &mut Vec<u8>, data: &[u8]) {
    log.extend_from_slice(data);
    if log.len() > MAX_LOG {
        let cut = log.len() - MAX_LOG;
        log.drain(..cut);
    }
}

fn strip_ansi(text: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"\x1b\[[0-9;?]*[A-Za-z]|\x1b\][^\x07]*\x07").expect("valid regex")
    })
    .replace_all(text, "")
    .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::types::ServicePort;

    /// Each test starts from its own port, so tests running at once don't race for one.
    fn service(script: &str, url_pattern: Option<&str>, port: u16) -> Service {
        Service {
            id: "ui".into(),
            name: "UI".into(),
            description: None,
            command: vec!["/bin/sh".into(), "-c".into(), script.into()],
            cwd: None,
            port: Some(ServicePort {
                env: "PORT".into(),
                default: port,
            }),
            set_env: BTreeMap::from([("GREETING".to_string(), "hi".to_string())]),
            url_pattern: url_pattern.map(String::from),
        }
    }

    fn wait_for(services: &Services, svc: &Service, status: ServiceStatus) -> ServiceInfo {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let info = services.info("p", svc);
            if info.status == status || Instant::now() > deadline {
                return info;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    #[test]
    fn reads_framing_headers() {
        assert!(frame_allowed("http/1.1 200 ok\r\ncontent-type: text/html"));
        assert!(!frame_allowed(
            "content-security-policy: default-src 'self'; frame-ancestors 'none'"
        ));
        assert!(!frame_allowed(
            "content-security-policy: frame-ancestors 'self'"
        ));
        assert!(!frame_allowed("x-frame-options: sameorigin"));
        assert!(frame_allowed(
            "content-security-policy: frame-ancestors 'self' tauri://localhost http://localhost:1420"
        ));
        assert!(frame_allowed("content-security-policy: frame-ancestors *"));
        assert!(frame_allowed("content-security-policy: default-src 'self'"));
    }

    #[test]
    fn finds_a_page_that_refuses_frames() {
        let dir = tempfile::tempdir().unwrap();
        let server = r#"
import http.server, os
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Security-Policy", "default-src 'self'; frame-ancestors 'none'")
        self.end_headers()
        self.wfile.write(b"hi")
    def log_message(self, *a): pass
http.server.HTTPServer(("127.0.0.1", int(os.environ["PORT"])), H).serve_forever()
"#;
        std::fs::write(dir.path().join("server.py"), server).unwrap();
        let svc = service("exec python3 server.py", None, 8080);
        let services = Services::default();
        let env: BTreeMap<String, String> = std::env::vars().collect();
        services
            .start(
                Launch {
                    project_id: "p",
                    root: dir.path(),
                    service: &svc,
                    env: &env,
                    secret_files: &[],
                },
                Arc::new(|| {}),
            )
            .unwrap();
        wait_for(&services, &svc, ServiceStatus::Running);
        let deadline = Instant::now() + Duration::from_secs(5);
        while services.info("p", &svc).embeddable.is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(services.info("p", &svc).embeddable, Some(false));
        services.stop_and_wait("p", &svc.id);
    }

    #[test]
    fn stops_services_a_killed_devspace_left_behind() {
        let dir = tempfile::tempdir().unwrap();
        let records = dir.path().join("records");
        let svc = service(
            r#"exec python3 -m http.server "$PORT" --bind 127.0.0.1"#,
            None,
            8180,
        );
        let env: BTreeMap<String, String> = std::env::vars().collect();
        let first = Services::with_records(records.clone());
        first
            .start(
                Launch {
                    project_id: "p",
                    root: dir.path(),
                    service: &svc,
                    env: &env,
                    secret_files: &[],
                },
                Arc::new(|| {}),
            )
            .unwrap();
        let info = wait_for(&first, &svc, ServiceStatus::Running);
        let pgid = first.get("p", "ui").unwrap().pgid;
        assert!(records.join("p__ui.pid").exists());
        // A record for a pid that has since been reused by another process.
        std::fs::write(
            records.join("other.pid"),
            format!("{}\nMon Jan  1 00:00:00 2001\n", std::process::id()),
        )
        .unwrap();

        // DevSpace is killed without stopping it; the next one starts.
        std::mem::forget(first);
        let next = Services::with_records(records.clone());
        assert_eq!(next.stop_leftovers(), 1);
        assert!(!group_running(pgid));
        assert!(TcpStream::connect(("127.0.0.1", info.port.unwrap())).is_err());
        assert_eq!(std::fs::read_dir(&records).unwrap().count(), 0);
        // This test process (the reused pid) is still here.
        assert!(process_alive(std::process::id() as i32));
    }

    #[test]
    fn removes_the_record_when_a_service_ends() {
        let dir = tempfile::tempdir().unwrap();
        let records = dir.path().join("records");
        let svc = service("sleep 0.2", None, 8280);
        let env: BTreeMap<String, String> = std::env::vars().collect();
        let services = Services::with_records(records.clone());
        services
            .start(
                Launch {
                    project_id: "p",
                    root: dir.path(),
                    service: &svc,
                    env: &env,
                    secret_files: &[],
                },
                Arc::new(|| {}),
            )
            .unwrap();
        wait_for(&services, &svc, ServiceStatus::Failed);
        std::thread::sleep(Duration::from_millis(100));
        assert!(!records.join("p__ui.pid").exists());
    }

    #[test]
    fn finds_a_free_port() {
        let taken = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = taken.local_addr().unwrap().port();
        assert_ne!(free_port(port), Some(port));
    }

    #[test]
    fn starts_finds_its_link_masks_secrets_and_stops() {
        let dir = tempfile::tempdir().unwrap();
        // A server on $PORT that prints its tokenised link, as review-ui.sh does.
        let svc = service(
            r#"echo "$GREETING, secret $API_TOKEN"; printf '\033[1mReview UI: http://127.0.0.1:%s/c/FP?t=abc123\033[0m\n' "$PORT"; exec python3 -m http.server "$PORT" --bind 127.0.0.1"#,
            Some(r"http://127\.0\.0\.1:\d+/\S*"),
            7780,
        );
        let mut env: BTreeMap<String, String> = std::env::vars().collect();
        env.insert("API_TOKEN".into(), "tok-very-secret-123".into());
        let services = Services::default();
        let changes = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = changes.clone();
        services
            .start(
                Launch {
                    project_id: "p",
                    root: dir.path(),
                    service: &svc,
                    env: &env,
                    secret_files: &[],
                },
                Arc::new(move || {
                    counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                }),
            )
            .unwrap();

        let info = wait_for(&services, &svc, ServiceStatus::Running);
        assert_eq!(
            info.status,
            ServiceStatus::Running,
            "{}",
            services.log("p", &svc.id)
        );
        let port = info.port.unwrap();
        assert!(port >= 7780);
        assert_eq!(
            info.url,
            Some(format!("http://127.0.0.1:{port}/c/FP?t=abc123"))
        );
        let log = services.log("p", &svc.id);
        assert!(log.contains("hi, secret ••••"), "{log}");
        assert!(!log.contains("tok-very-secret-123"));
        assert!(!log.contains('\x1b'));
        assert!(changes.load(std::sync::atomic::Ordering::SeqCst) >= 2);
        // python3's server sends no framing headers, so it can be shown in the app.
        let deadline = Instant::now() + Duration::from_secs(5);
        while services.info("p", &svc).embeddable.is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(services.info("p", &svc).embeddable, Some(true));

        services.stop_and_wait("p", &svc.id);
        let info = services.info("p", &svc);
        assert_eq!(info.status, ServiceStatus::Stopped);
        assert!(
            TcpStream::connect(("127.0.0.1", port)).is_err(),
            "port still answers"
        );
    }

    #[test]
    fn reports_a_service_that_exits() {
        let dir = tempfile::tempdir().unwrap();
        let svc = service("echo broken >&2; exit 3", None, 7880);
        let services = Services::default();
        let env: BTreeMap<String, String> = std::env::vars().collect();
        services
            .start(
                Launch {
                    project_id: "p",
                    root: dir.path(),
                    service: &svc,
                    env: &env,
                    secret_files: &[],
                },
                Arc::new(|| {}),
            )
            .unwrap();
        let info = wait_for(&services, &svc, ServiceStatus::Failed);
        assert_eq!(info.status, ServiceStatus::Failed);
        assert_eq!(info.exit_code, Some(3));
        assert!(info.error.unwrap().contains("exit code 3"));
        assert!(services.log("p", &svc.id).contains("broken"));
    }

    #[test]
    fn stop_all_stops_every_service() {
        let dir = tempfile::tempdir().unwrap();
        let svc = service(
            r#"exec python3 -m http.server "$PORT" --bind 127.0.0.1"#,
            None,
            7980,
        );
        let services = Services::default();
        let env: BTreeMap<String, String> = std::env::vars().collect();
        services
            .start(
                Launch {
                    project_id: "p",
                    root: dir.path(),
                    service: &svc,
                    env: &env,
                    secret_files: &[],
                },
                Arc::new(|| {}),
            )
            .unwrap();
        let info = wait_for(&services, &svc, ServiceStatus::Running);
        let pgid = services.get("p", "ui").unwrap().pgid;
        services.stop_all();
        assert!(!group_running(pgid));
        assert!(TcpStream::connect(("127.0.0.1", info.port.unwrap())).is_err());
    }

    /// Starts code-review's real review UI, waits for it to answer and stops it.
    /// It opens no page, so it calls nothing. Prints nothing from its output.
    /// `cargo test real_review_ui -- --ignored --nocapture`
    #[test]
    #[ignore = "starts the real review UI"]
    fn real_review_ui() {
        let manifest =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../manifests/code-review.devspace.json");
        let p = crate::manifest::scan::load_project(&manifest, 1);
        let m = p.manifest.clone().unwrap();
        let svc = m
            .services
            .iter()
            .find(|s| s.id == "review-ui")
            .unwrap()
            .clone();
        let env = crate::shell_env::ShellEnv::default().get();
        let secret_files = crate::config::secret_files(&p, &m);
        let services = Services::default();
        let started = Instant::now();
        services
            .start(
                Launch {
                    project_id: &p.id,
                    root: Path::new(&p.dir),
                    service: &svc,
                    env: &env,
                    secret_files: &secret_files,
                },
                Arc::new(|| {}),
            )
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut info = services.info(&p.id, &svc);
        while info.status == ServiceStatus::Starting && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(100));
            info = services.info(&p.id, &svc);
        }
        let port = info.port.unwrap();
        println!(
            "status {:?} on port {port} after {:?}; link found: {}; link has a token: {}",
            info.status,
            started.elapsed(),
            info.url.is_some(),
            info.url.as_deref().is_some_and(|u| u.contains("?t="))
        );
        assert_eq!(
            info.status,
            ServiceStatus::Running,
            "error: {:?}",
            info.error
        );
        assert!(
            info.url
                .as_deref()
                .is_some_and(|u| u.starts_with(&format!("http://127.0.0.1:{port}/")))
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        while services.info(&p.id, &svc).embeddable.is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        let embeddable = services.info(&p.id, &svc).embeddable;
        println!("can be shown in DevSpace: {embeddable:?}");
        assert_eq!(
            embeddable,
            Some(true),
            "the manifest's REVIEW_FRAME_ANCESTORS lets DevSpace frame the review UI"
        );

        services.stop_and_wait(&p.id, &svc.id);
        let info = services.info(&p.id, &svc);
        println!("after Stop: {:?}", info.status);
        assert_eq!(info.status, ServiceStatus::Stopped);
        assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
    }
}
