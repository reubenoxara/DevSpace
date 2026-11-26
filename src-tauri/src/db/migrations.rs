//! Append-only list of schema migrations. Never edit one that has shipped;
//! add a new entry instead. Timestamps are ISO 8601 UTC text.
//!
//! The dev app applies a new migration as soon as it's compiled, so one counts
//! as shipped once `pnpm tauri dev` has run it.

pub const MIGRATIONS: &[&str] = &[
    // 1: initial schema
    r#"
    CREATE TABLE workspaces (
        id        INTEGER PRIMARY KEY,
        path      TEXT NOT NULL UNIQUE,
        added_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
    );

    -- Cache of the last scan. A tool with an invalid manifest keeps a row with
    -- `error` set so the UI can show what is wrong.
    CREATE TABLE tools (
        id             TEXT PRIMARY KEY,
        workspace_id   INTEGER NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
        manifest_path  TEXT NOT NULL UNIQUE,
        name           TEXT NOT NULL,
        kind           TEXT NOT NULL CHECK (kind IN ('script', 'agent')),
        manifest_json  TEXT,
        error          TEXT,
        scanned_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
    );

    -- No foreign key to tools: history outlives a tool being removed or renamed.
    CREATE TABLE runs (
        id           TEXT PRIMARY KEY,
        tool_id      TEXT NOT NULL,
        trigger      TEXT NOT NULL CHECK (trigger IN ('manual', 'schedule', 'tray')),
        schedule_id  TEXT,
        status       TEXT NOT NULL
                     CHECK (status IN ('queued', 'running', 'succeeded', 'failed', 'cancelled', 'lost')),
        inputs_json  TEXT NOT NULL,
        client       TEXT,
        pid          INTEGER,
        pgid         INTEGER,
        exit_code    INTEGER,
        log_path     TEXT NOT NULL,
        created_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
        started_at   TEXT,
        ended_at     TEXT
    );
    CREATE INDEX runs_by_tool ON runs (tool_id, created_at DESC);
    CREATE INDEX runs_by_status ON runs (status);

    CREATE TABLE schedules (
        id               TEXT PRIMARY KEY,
        tool_id          TEXT NOT NULL,
        name             TEXT,
        shape_json       TEXT NOT NULL,
        inputs_json      TEXT NOT NULL,
        enabled          INTEGER NOT NULL DEFAULT 1,
        skip_if_running  INTEGER NOT NULL DEFAULT 1,
        created_at       TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
        updated_at       TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
    );

    CREATE TABLE settings (
        key         TEXT PRIMARY KEY,
        value_json  TEXT NOT NULL
    );
    "#,
    // 2: scanned projects are kept in memory, not cached here
    r#"
    DROP TABLE tools;
    "#,
    // 3: what the runner needs to start a run, and how it was stopped
    r#"
    ALTER TABLE runs ADD COLUMN project_id TEXT NOT NULL DEFAULT '';
    ALTER TABLE runs ADD COLUMN tool_name TEXT NOT NULL DEFAULT '';
    ALTER TABLE runs ADD COLUMN argv_json TEXT NOT NULL DEFAULT '[]';
    -- Env inputs and setEnv only. The user's shell environment is never stored.
    ALTER TABLE runs ADD COLUMN env_json TEXT NOT NULL DEFAULT '{}';
    ALTER TABLE runs ADD COLUMN cwd TEXT NOT NULL DEFAULT '';
    ALTER TABLE runs ADD COLUMN redact_files_json TEXT NOT NULL DEFAULT '[]';
    ALTER TABLE runs ADD COLUMN interactive INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE runs ADD COLUMN runner_pid INTEGER;
    ALTER TABLE runs ADD COLUMN stop_requested_at TEXT;
    ALTER TABLE runs ADD COLUMN error TEXT;
    DROP INDEX runs_by_tool;
    CREATE INDEX runs_by_tool ON runs (project_id, tool_id, created_at DESC);
    "#,
    // 4: schedules belong to a project's tool, and remember when one was skipped
    r#"
    ALTER TABLE schedules ADD COLUMN project_id TEXT NOT NULL DEFAULT '';
    ALTER TABLE schedules ADD COLUMN last_skipped_at TEXT;
    CREATE INDEX runs_by_schedule ON runs (schedule_id, created_at DESC);
    "#,
    // 5: the user accepted the tool's `confirm` warning for every run of this schedule
    r#"
    ALTER TABLE schedules ADD COLUMN confirmed INTEGER NOT NULL DEFAULT 0;
    "#,
    // 6: Evaluate: comparisons of an agent and its variants over its test
    // tickets, the run of each pair, and the user's blind ratings
    r#"
    CREATE TABLE evaluations (
        id           TEXT PRIMARY KEY,
        project_id   TEXT NOT NULL,
        agent_id     TEXT NOT NULL,
        status       TEXT NOT NULL CHECK (status IN ('running', 'finished', 'stopped')),
        concurrency  INTEGER NOT NULL DEFAULT 2,
        runner_pid   INTEGER,
        estimated_cost REAL,
        created_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
    );
    CREATE INDEX evaluations_by_agent ON evaluations (project_id, agent_id, created_at DESC);
    CREATE TABLE evaluation_runs (
        evaluation_id TEXT NOT NULL,
        position      INTEGER NOT NULL,
        agent_id      TEXT NOT NULL,
        test_id       TEXT NOT NULL,
        -- The test as it was when the comparison started, expected answers included.
        test_json     TEXT NOT NULL,
        run_id        TEXT,
        error         TEXT,
        PRIMARY KEY (evaluation_id, position)
    );
    CREATE TABLE ratings (
        run_id        TEXT PRIMARY KEY,
        evaluation_id TEXT NOT NULL,
        score         INTEGER NOT NULL CHECK (score BETWEEN 1 AND 5),
        note          TEXT,
        rated_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
    );
    "#,
    // 7: pipelines: their definitions, each pipeline run (with the definition
    // it started with) and where each of its steps is
    r#"
    CREATE TABLE pipelines (
        id          TEXT PRIMARY KEY,
        definition  TEXT NOT NULL,
        created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
        updated_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
    );
    CREATE TABLE pipeline_runs (
        id          TEXT PRIMARY KEY,
        pipeline_id TEXT NOT NULL,
        definition  TEXT NOT NULL,
        inputs      TEXT NOT NULL,
        status      TEXT NOT NULL CHECK (status IN ('running', 'waiting', 'finished', 'failed', 'stopped')),
        created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
        ended_at    TEXT
    );
    CREATE INDEX pipeline_runs_by_pipeline ON pipeline_runs (pipeline_id, created_at DESC);
    CREATE TABLE pipeline_steps (
        pipeline_run_id TEXT NOT NULL,
        step_id         TEXT NOT NULL,
        position        INTEGER NOT NULL,
        status          TEXT NOT NULL,
        run_id          TEXT,
        reason          TEXT,
        waiting_since   TEXT,
        continued_at    TEXT,
        PRIMARY KEY (pipeline_run_id, step_id)
    );
    CREATE INDEX pipeline_steps_by_run ON pipeline_steps (run_id);
    "#,
    // 8: agent runs wait for a slot (the Claude account they use, or NULL
    // for runs that never wait), and pipeline runs started together as
    // lanes share a batch
    r#"
    ALTER TABLE runs ADD COLUMN slot TEXT;
    ALTER TABLE pipeline_runs ADD COLUMN batch_id TEXT;
    "#,
    // 9: orchestrations: an orchestrator agent, the tools it may ask for and
    // its caps, and each of its runs and requests, round by round
    r#"
    CREATE TABLE orchestrations (
        id          TEXT PRIMARY KEY,
        project_id  TEXT NOT NULL,
        agent_id    TEXT NOT NULL,
        inputs_json TEXT NOT NULL,
        tools_json  TEXT NOT NULL DEFAULT '[]',
        status      TEXT NOT NULL CHECK (status IN ('running', 'waiting', 'finished', 'failed', 'stopped')),
        reason      TEXT,
        session_id  TEXT,
        max_spawns  INTEGER NOT NULL,
        max_cost    REAL NOT NULL,
        created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
        ended_at    TEXT
    );
    CREATE TABLE orchestration_items (
        orchestration_id TEXT NOT NULL,
        position    INTEGER NOT NULL,
        round       INTEGER NOT NULL,
        kind        TEXT NOT NULL,
        tool        TEXT,
        inputs_json TEXT,
        why         TEXT,
        question    TEXT,
        status      TEXT NOT NULL,
        reason      TEXT,
        run_id      TEXT,
        answer      TEXT,
        approved    INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY (orchestration_id, position)
    );
    "#,
    // 10: Home: when a finished run was opened and its refused calls looked
    // at, and since when an orchestration's request has waited for the user.
    // Runs that ended before this are counted as seen, so Home doesn't open
    // on old history.
    r#"
    ALTER TABLE runs ADD COLUMN seen_at TEXT;
    ALTER TABLE runs ADD COLUMN refusals_seen_at TEXT;
    UPDATE runs SET seen_at = COALESCE(ended_at, created_at),
                    refusals_seen_at = COALESCE(ended_at, created_at)
     WHERE status NOT IN ('queued', 'running');
    CREATE INDEX runs_by_ended ON runs (ended_at);

    ALTER TABLE orchestration_items ADD COLUMN waiting_since TEXT;
    CREATE TRIGGER orchestration_item_waits AFTER INSERT ON orchestration_items
    WHEN NEW.status IN ('approval', 'question', 'cap')
    BEGIN
        UPDATE orchestration_items SET waiting_since = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         WHERE orchestration_id = NEW.orchestration_id AND position = NEW.position;
    END;
    CREATE TRIGGER orchestration_item_status AFTER UPDATE OF status ON orchestration_items
    WHEN NEW.status IS NOT OLD.status
    BEGIN
        UPDATE orchestration_items
           SET waiting_since = CASE WHEN NEW.status IN ('approval', 'question', 'cap')
                                    THEN strftime('%Y-%m-%dT%H:%M:%fZ', 'now') END
         WHERE orchestration_id = NEW.orchestration_id AND position = NEW.position;
    END;
    "#,
    // 11: a schedule can start a pipeline (its id, inputs and lanes as JSON,
    // with empty project and tool ids), and a pipeline run knows the schedule
    // that started it and why it couldn't start; a run holds its concurrency
    // keys, one per line, so runs sharing one never overlap
    r#"
    ALTER TABLE schedules ADD COLUMN pipeline_json TEXT;
    ALTER TABLE pipeline_runs ADD COLUMN schedule_id TEXT;
    ALTER TABLE pipeline_runs ADD COLUMN reason TEXT;
    CREATE INDEX pipeline_runs_by_schedule ON pipeline_runs (schedule_id, created_at DESC);
    ALTER TABLE runs ADD COLUMN concurrency_keys TEXT;
    "#,
    // 12: a step that asks for review: each Approve or Request changes, with
    // the feedback, the run it was about and how long it waited
    r#"
    CREATE TABLE pipeline_decisions (
        pipeline_run_id TEXT NOT NULL,
        step_id         TEXT NOT NULL,
        position        INTEGER NOT NULL,
        run_id          TEXT,
        decision        TEXT NOT NULL CHECK (decision IN ('approved', 'changes')),
        feedback        TEXT,
        waiting_since   TEXT,
        decided_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
        PRIMARY KEY (pipeline_run_id, step_id, position)
    );
    "#,
    // 13: orchestrators run as pipeline steps: an orchestration belongs to a
    // pipeline run's step, and the step knows its latest orchestration.
    // Orchestrations started on their own are stopped, since nothing drives
    // them any more.
    r#"
    ALTER TABLE orchestrations ADD COLUMN pipeline_run_id TEXT;
    ALTER TABLE orchestrations ADD COLUMN step_id TEXT;
    ALTER TABLE pipeline_steps ADD COLUMN orchestration_id TEXT;
    UPDATE orchestration_items SET status = 'declined', reason = 'Stopped.'
     WHERE status IN ('pending', 'approval', 'question', 'cap', 'running')
       AND orchestration_id IN (SELECT id FROM orchestrations WHERE status IN ('running', 'waiting'));
    UPDATE orchestrations
       SET status = 'stopped', reason = 'Orchestrations now run as pipeline steps.',
           ended_at = COALESCE(ended_at, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
     WHERE status IN ('running', 'waiting');
    "#,
    // 14: orchestrations are removed: their tables (and migration 10's
    // triggers on them) go, and a step left asking for the user fails.
    r#"
    UPDATE pipeline_steps
       SET status = 'failed', reason = 'Orchestrator steps were removed.', waiting_since = NULL
     WHERE status = 'asking';
    UPDATE pipeline_runs
       SET status = 'failed', reason = 'Orchestrator steps were removed.',
           ended_at = COALESCE(ended_at, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
     WHERE status IN ('running', 'waiting')
       AND id IN (SELECT pipeline_run_id FROM pipeline_steps
                   WHERE reason = 'Orchestrator steps were removed.')
       AND id NOT IN (SELECT pipeline_run_id FROM pipeline_steps
                       WHERE status IN ('running', 'waiting', 'review'));
    ALTER TABLE pipeline_steps DROP COLUMN orchestration_id;
    DROP TABLE orchestration_items;
    DROP TABLE orchestrations;
    "#,
    // 15: schedules are listed in the order the user drags them into; existing
    // ones keep their creation order
    r#"
    ALTER TABLE schedules ADD COLUMN position INTEGER NOT NULL DEFAULT 0;
    UPDATE schedules SET position = (
        SELECT COUNT(*) FROM schedules AS earlier
         WHERE earlier.created_at < schedules.created_at
            OR (earlier.created_at = schedules.created_at AND earlier.id < schedules.id));
    "#,
];
