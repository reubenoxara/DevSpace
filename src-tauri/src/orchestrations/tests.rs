use super::*;
use crate::agents::Orchestrates;
use crate::manifest::types::{Param, ToolKind};

fn param(name: &str) -> Param {
    serde_json::from_value(serde_json::json!({ "name": name, "type": "string" })).unwrap()
}

fn tool(id: &str, publishes: bool) -> Tool {
    Tool {
        id: id.into(),
        name: id.to_uppercase(),
        kind: ToolKind::Agent,
        description: None,
        command: vec![
            crate::manifest::types::CommandPart::Arg("run".into()),
            crate::manifest::types::CommandPart::Arg("{target}".into()),
        ],
        cwd: None,
        params: vec![param("target")],
        env: vec![],
        set_env: BTreeMap::new(),
        env_from_clients: Vec::new(),
        interactive: false,
        confirm: None,
        publishes,
        preview: None,
        concurrency: None,
    }
}

/// Stand-in runs, each with a folder, that stay running until ended.
struct Fake {
    dir: PathBuf,
    tools: BTreeMap<String, Tool>,
    runs: BTreeMap<String, Run>,
    started: Vec<(String, RunInputs)>,
    notified: Vec<String>,
}

impl Fake {
    fn new(dir: &Path) -> Self {
        let mut tools = BTreeMap::new();
        tools.insert("agents/boss".into(), tool("boss", false));
        tools.insert("agents/triage".into(), tool("triage", false));
        tools.insert("pickup/pickup".into(), tool("pickup", true));
        Fake {
            dir: dir.to_path_buf(),
            tools,
            runs: BTreeMap::new(),
            started: vec![],
            notified: vec![],
        }
    }

    fn folder(&self, run_id: &str) -> PathBuf {
        self.dir.join(run_id)
    }

    /// Ends a run, leaving files in its folder.
    fn end(&mut self, run_id: &str, ok: bool, files: &[(&str, &str)]) {
        for (name, text) in files {
            let path = self.folder(run_id).join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        self.runs.get_mut(run_id).unwrap().status = if ok {
            RunStatus::Succeeded
        } else {
            RunStatus::Failed
        };
    }
}

impl Ops for Fake {
    fn tool(&mut self, key: &str) -> Option<(Tool, Vec<String>)> {
        self.tools.get(key).cloned().map(|t| (t, vec![]))
    }
    fn start(&mut self, key: &str, inputs: RunInputs) -> Result<String, String> {
        let id = format!("run-{}", self.started.len());
        fs::create_dir_all(self.folder(&id)).unwrap();
        self.started.push((key.to_string(), inputs));
        self.runs.insert(
            id.clone(),
            Run {
                id: id.clone(),
                project_id: "p".into(),
                tool_id: key.into(),
                tool_name: key.into(),
                trigger: crate::runs::Trigger::Manual,
                status: RunStatus::Running,
                inputs: RunInputs::default(),
                client: None,
                argv: vec![],
                cwd: "/".into(),
                exit_code: None,
                error: None,
                interactive: false,
                log_path: self
                    .folder(&id)
                    .join("output.log")
                    .to_string_lossy()
                    .into_owned(),
                created_at: "x".into(),
                started_at: None,
                ended_at: None,
                schedule_id: None,
                report_status: None,
                account: None,
            },
        );
        Ok(id)
    }
    fn run(&mut self, run_id: &str) -> Option<Run> {
        self.runs.get(run_id).cloned()
    }
    fn message_file(&mut self, id: &str, round: u32) -> PathBuf {
        self.dir.join(format!("{id}-round-{round}.md"))
    }
    fn notify_waiting(&mut self, _: &Orchestration, what: &str) {
        self.notified.push(what.to_string());
    }
}

fn setup(max_spawns: u32) -> (tempfile::TempDir, Connection, Fake, String) {
    let tmp = tempfile::tempdir().unwrap();
    let conn = crate::db::open(&tmp.path().join("db")).unwrap();
    let fake = Fake::new(tmp.path());
    let mut inputs = RunInputs::default();
    inputs
        .params
        .insert("target".into(), InputValue::Text("DE-1".into()));
    let id = create(
        &conn,
        "agents",
        "boss",
        &inputs,
        &Orchestrates {
            tools: vec!["agents/triage".into(), "pickup/pickup".into()],
            max_spawns,
            max_cost_usd: 5.0,
        },
        Some(("pr1", "conduct")),
    )
    .unwrap();
    (tmp, conn, fake, id)
}

fn status(conn: &Connection, id: &str) -> OrchestrationStatus {
    get(conn, id).unwrap().unwrap().status
}

#[test]
fn runs_what_the_orchestrator_asks_for_and_resumes_it_with_the_results() {
    let (_tmp, conn, mut fake, id) = setup(5);

    // Round 0: the orchestrator itself, told it's an orchestration.
    assert!(!tick(&conn, &id, &mut fake).unwrap());
    let (key, inputs) = &fake.started[0];
    assert_eq!(key, "agents/boss");
    assert_eq!(
        inputs.env.get(ORCHESTRATION_ENV),
        Some(&InputValue::Text(id.clone()))
    );
    assert!(!inputs.env.contains_key(RESUME_SESSION_ENV));
    fake.end(
        "run-0",
        true,
        &[
            ("session.json", r#"{"sessionId":"s-1","costUsd":0.4}"#),
            (
                "requests/01.json",
                r#"{"kind":"run","tool":"agents/triage","inputs":{"target":"DE-1"},"why":"size it"}"#,
            ),
            (
                "requests/02.json",
                r#"{"kind":"run","tool":"pickup/pickup","inputs":{"target":"DE-1"}}"#,
            ),
            ("requests/03.json", r#"{"kind":"ask","question":"Is this in scope?"}"#),
            ("requests/04.json", r#"{"kind":"run","tool":"other/rm","inputs":{}}"#),
            (
                "requests/05.json",
                r#"{"kind":"run","tool":"agents/triage","inputs":{"DEVSPACE_ORCHESTRATION":"x"}}"#,
            ),
        ],
    );

    // Triage runs; pickup publishes so it waits; the question waits; the rest are refused.
    assert!(!tick(&conn, &id, &mut fake).unwrap());
    let o = get(&conn, &id).unwrap().unwrap();
    assert_eq!(o.session_id.as_deref(), Some("s-1"));
    let st: Vec<ItemStatus> = o.items.iter().map(|i| i.status).collect();
    assert_eq!(
        st,
        [
            ItemStatus::Done,
            ItemStatus::Running,
            ItemStatus::Approval,
            ItemStatus::Question,
            ItemStatus::Refused,
            ItemStatus::Refused,
        ]
    );
    assert_eq!(
        o.items[4].reason.as_deref(),
        Some("other/rm isn't on its list of tools.")
    );
    assert!(
        o.items[5]
            .reason
            .as_deref()
            .unwrap()
            .contains("has no input DEVSPACE_ORCHESTRATION")
    );
    assert!(
        !fake.started[1].1.env.contains_key(ORCHESTRATION_ENV),
        "depth one"
    );

    fake.end(
        "run-1",
        true,
        &[("report.md", "size: S\n\nA rounding error.")],
    );
    assert!(
        tick(&conn, &id, &mut fake).unwrap(),
        "only the user can move it on"
    );
    assert_eq!(status(&conn, &id), OrchestrationStatus::Waiting);
    assert_eq!(fake.notified.len(), 1);

    assert!(decide(&conn, &id, 2, true, None).unwrap());
    assert!(!decide(&conn, &id, 2, true, None).unwrap(), "only once");
    assert!(
        !decide(&conn, &id, 3, true, Some("  ")).unwrap(),
        "an answer is needed"
    );
    assert!(decide(&conn, &id, 3, true, Some("Yes, in scope")).unwrap());
    assert!(!tick(&conn, &id, &mut fake).unwrap());
    assert_eq!(fake.started[2].0, "pickup/pickup");
    fake.end("run-2", false, &[]);

    // Everything settled: round 1 resumes the session with the results.
    assert!(!tick(&conn, &id, &mut fake).unwrap());
    let (key, inputs) = &fake.started[3];
    assert_eq!(key, "agents/boss");
    assert_eq!(
        inputs.env.get(RESUME_SESSION_ENV),
        Some(&InputValue::Text("s-1".into()))
    );
    let Some(InputValue::Text(file)) = inputs.env.get(RESUME_MESSAGE_ENV) else {
        panic!("no message");
    };
    let message = fs::read_to_string(file).unwrap();
    assert!(
        message.contains("## Run agents/triage\nIt succeeded."),
        "{message}"
    );
    assert!(message.contains("A rounding error."));
    assert!(message.contains("## Run pickup/pickup\nIt failed"));
    assert!(message.contains("The user answered: Yes, in scope"));
    assert!(message.contains("DevSpace refused it: other/rm isn't on its list"));

    // Asks for nothing more: done.
    fake.end(
        "run-3",
        true,
        &[("session.json", r#"{"sessionId":"s-1","costUsd":0.2}"#)],
    );
    assert!(tick(&conn, &id, &mut fake).unwrap());
    assert_eq!(status(&conn, &id), OrchestrationStatus::Finished);
}

#[test]
fn waits_at_its_caps_until_allowed_more() {
    let (_tmp, conn, mut fake, id) = setup(1);
    tick(&conn, &id, &mut fake).unwrap();
    let ask = r#"{"kind":"run","tool":"agents/triage","inputs":{"target":"DE-1"}}"#;
    fake.end(
        "run-0",
        true,
        &[
            ("session.json", r#"{"sessionId":"s","costUsd":0.1}"#),
            ("requests/01.json", ask),
            ("requests/02.json", ask),
        ],
    );
    assert!(!tick(&conn, &id, &mut fake).unwrap());
    let o = get(&conn, &id).unwrap().unwrap();
    assert_eq!(o.items[1].status, ItemStatus::Running);
    assert_eq!(o.items[2].status, ItemStatus::Cap);
    fake.end("run-1", true, &[]);
    assert!(tick(&conn, &id, &mut fake).unwrap());
    assert_eq!(status(&conn, &id), OrchestrationStatus::Waiting);
    allow_more(&conn, &id, 1, 0.0).unwrap();
    assert!(!tick(&conn, &id, &mut fake).unwrap());
    assert_eq!(fake.started.len(), 3);
}

#[test]
fn a_failed_orchestrator_run_ends_it() {
    let (_tmp, conn, mut fake, id) = setup(5);
    tick(&conn, &id, &mut fake).unwrap();
    fake.end("run-0", false, &[]);
    assert!(tick(&conn, &id, &mut fake).unwrap());
    assert_eq!(status(&conn, &id), OrchestrationStatus::Failed);
}
