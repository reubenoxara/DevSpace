# AGENTS.md

Guidance for coding agents working in this repository. Read this before changing anything, and read `plan.md` for what to build next.

## What DevSpace is

DevSpace is a macOS desktop app for running and managing the developer's own automation scripts and coding agents from one place. It does not replace those tools: it finds them, runs them, shows their live output, keeps a history of every run, schedules them, edits their config, and shows what the agents produce.

The tools it manages live in their own repos next to this one, for example:

| Tool                                            | Path                                      | Kind   | How it runs today                                                                              |
| ----------------------------------------------- | ----------------------------------------- | ------ | ---------------------------------------------------------------------------------------------- |
| Jira workflows (`chill-cms`, `fp-bau`, `fp-wf`) | `../Workflows`                            | script | `node <folder>/<script>.js`, tokens from `../Workflows/.env`                                   |
| jira-pickup                                     | `../Agents/jira-pickup`                   | agent  | `./agent-pickup.sh <client> [KEY…]`, `./agent-ticket.sh` (interactive)                         |
| code-review                                     | `../Agents/code-review`                   | agent  | `./agent-review.sh <client> <KEY>`, plus `./review-ui.sh` (local web UI, `PORT`, default 4780) |
| QA automation                                   | `../QA-Automation/cardfactory-playwright` | script | Playwright tests                                                                               |

DevSpace is a launcher and viewer for those tools. **Never change how a wrapped tool behaves from inside this repo.** If a tool needs a change, it happens in that tool's own repo, following that repo's own `CLAUDE.md`/`AGENTS.md`.

Since Phase 10 DevSpace also runs agents of its own, **runner agents**: an agent is a folder in `agents/` here (`agent.json`, `SKILL.md`, sub-agents), run by DevSpace's runner (`src-tauri/src/agents/`), which carries the guardrails the hand-written agents carry in Bash. Runner agents are DevSpace's own, so DevSpace creates, edits and deletes them (deleting moves the folder to the Trash and removes its schedules); jira-pickup and code-review stay hand-written in their repo. What the user gives a runner agent before a run (its `inputs`: notes, a choice, a file) reaches it as `inputs.json` in its `out/inputs/`, with files that look like logins or keys refused. A runner agent's run keeps a copy of its report in its run folder (`runs/<id>/report.md`, from `DEVSPACE_RUN_DIR`), shown in the run page's Report tab, and the calls it was refused (`runs/<id>/refusals.json`, every refusal in its session log, its sub-agents' too, with which sub-agent made each, so the tab's count matches the session's), shown in its Refused tab grouped by command with Allow (`agents/allow.rs`), which adds a rule to the agent's extra tools but never lifts the padlocked guardrails. A run loads a plugin's skills, sub-agents and commands, and the scripts in its skills' folders that the agent ticks (`plugins[].tools`), each allowed by that run's exact path with its interpreter (`Bash(node <path>:*)`) and run inside the agent's sandbox; DevSpace itself still runs nothing in a plugin. git reads that name the worktree (`git -C <worktree> log`) are allowed by that run's exact worktree path. A report whose `status` starts with `incomplete` shows as "report incomplete" beside the run's status (`Run.reportStatus`). With `onlyNamedSubagents`, a runner agent hands work only to its own named sub-agents and its plugins': Claude Code's built-in ones are denied by name (`run::BUILTIN_AGENTS`), since an allow list can't narrow the Agent tool. A runner agent's `harness` is Claude Code (the default) or pi (`agents/pi.rs`); pi has no sandbox of its own, so DevSpace's `sandbox-exec` profile (`agents/sandbox.rs`) and a pi extension written for the run hold its tools to the same deny list and writable folders, with no network for its commands.

## Stack

- **Shell:** Tauri 2 (Rust backend in `src-tauri/`), macOS only. No Windows/Linux code paths.
- **UI:** React 19 + TypeScript + Vite, Tailwind CSS v4, Radix primitives styled shadcn-style in `src/components/ui/`.
- **Routing and data:** React Router for pages, TanStack Query for everything that comes over IPC, Zustand for small UI-only state.
- **Terminal output:** xterm.js (`@xterm/xterm` + fit addon), fed from the run log.
- **Markdown:** `react-markdown` + `remark-gfm` for agent reports.
- **Storage:** SQLite (`rusqlite`, WAL mode) at `~/Library/Application Support/DevSpace/devspace.db`; run logs as files under `~/Library/Application Support/DevSpace/runs/<run-id>/`.
- **IPC types:** Tauri commands are exported to TypeScript with `tauri-specta` into `src/lib/bindings.ts`. The file is regenerated on every debug start and by `pnpm bindings`, and is committed. Never hand-write IPC types, and never call `invoke` with a string command name outside `src/lib/ipc.ts`.
- **Package manager:** pnpm. Do not add `package-lock.json`, `yarn.lock` or `bun.lockb`.

## Commands

```bash
pnpm install
pnpm tauri dev          # run the app with hot reload
pnpm tauri build        # build DevSpace.app and the .dmg (ad-hoc signed as com.oxara.devspace; the executable is DevSpace via mainBinaryName)
pnpm test               # Vitest (frontend)
pnpm typecheck          # tsc --noEmit
pnpm lint               # ESLint
cargo test --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings
cargo fmt --manifest-path src-tauri/Cargo.toml
pnpm bindings           # regenerate src/lib/bindings.ts and schemas/devspace.schema.json
pnpm format             # Prettier
```

Before calling a change done, run `pnpm typecheck`, `pnpm lint`, `pnpm test`, `cargo clippy` and `cargo test`, and fix what fails.

## Layout

```
src/                      React app
  app/                    routes and the app shell (sidebar, header, ⌘ shortcuts)
  components/ui/          design-system primitives (Button, Badge, Table, Dialog, Tabs, Input…)
  features/
    home/                 Home, the start page: what needs the user (each row opens the page where it's answered), running and queued runs, Claude accounts, today's schedules and this week; and the sidebar's count
    tools/                tool list and tool detail pages
    runs/                 run form, live terminal, run history
    schedules/            schedule editor
    config/               .env and settings.json editors
    outputs/              agent output browser (reports, PR drafts, diffs)
    services/             the service page (code-review's review UI) and its status hooks
    agents/               agent sessions: the Runs page's Agent sessions view, a run's sessions, and the session page (graph, timeline, inspector, playhead)
    pipelines/            the Pipelines page, a pipeline's editor (canvas and step inspector) and a pipeline run's page
    agent-editor/         the Agents page (runner agents, under `/agents/<project>/<id>`, the ones with problems, the tool library, under `/agents/<project>/tools/<file>`, and the plugin library, under `/agents/<project>/plugins/<name>`), their Agent tab (the canvas, settings form, skill, sub-agents, extra skills, guardrails, diff before saving) and New agent
    settings/             workspace folders and app details; `clients/`: Settings › Clients (clients with their repos, a client's page under `/settings/clients/<client>`, a repo's under `/settings/clients/<client>/<repo>`, grouping Phase 16's flat files under `/settings/clients/group`, and Import from tools under `/settings/import-clients`), Settings › Connectors (`/settings/connectors/<service>`: each service's login and which repos are set up) and Settings › Claude accounts (`/settings/claude-accounts`)
  lib/                    ipc.ts, bindings.ts (generated), queries.ts (shared TanStack Query hooks), utils.ts (cn)
  test/                   Vitest setup, renderApp(), ipc-mock.ts (stand-in for lib/ipc) and fixtures.ts
  styles/globals.css      design tokens (the only place colours are defined)
src-tauri/
  src/lib.rs              app setup, plugin registration, the main window (close hides it to the menu bar)
  src/tray.rs             the menu-bar icon and menu: how many things need the user (opens Home), running jobs, favourites, Open/Quit
  src/home.rs             Home's summary (`home_summary`): what needs the user, oldest first (paused accounts, then failed scheduled runs, then the rest), the seen marks on runs, running and queued runs, accounts, today's firings and this week; the menu bar counts the same `needs_you`
  src/trash.rs            moving a folder or file to the Trash (deleting a runner agent or a client)
  src/notify/             notifications when runs end (mod.rs), macOS UserNotifications and click handling (un.rs)
  src/login.rs            Open at login, as a macOS login item (SMAppService)
  src/commands/           #[tauri::command] handlers, thin: they call into the modules below
  src/manifest/           devspace.json types, validation, folder scanning, the in-memory registry and the file watcher
  src/workspaces.rs       workspace folders (SQLite)
  src/events.rs           typed events sent to the frontend
  src/runs/               run records and filtered listing (mod.rs), the runner (runner.rs), starting/stopping/streaming from the app (launch.rs), the input pipe (pipe.rs), secret masking (redact.rs) and deleting/retention (history.rs) and how many agent runs go at once: slots per Claude account, the queue and rate-limit pauses (slots.rs)
  src/settings.rs         app settings as JSON values in the `settings` table
  src/schedule/           schedules (mod.rs), LaunchAgent plists and launchctl (launchd.rs), and `__schedule` firing a run (fire.rs)
  src/envfile/            reading and writing dotenv files without losing comments or order
  src/clients/            DevSpace's clients: the store in the data folder (`clients/logins.env`, `clients/<Client>/client.env`, `clients/<Client>/<REPO>.env`, and Phase 16's flat files until grouped), masked views, saving, new/rename/move/delete, the values a run takes (mod.rs), grouping flat files into clients (grouping.rs), Claude accounts and their config folders (accounts.rs), and importing from the tools' own files with conflicts picked by side (import.rs)
  src/config/             the Config tab's files: listing configFiles, masked dotenv views, saving, new clients, JSON
  src/outputs/            the Outputs tab: listing output globs safely, reading files, worktrees and their diffs (read-only git)
  src/agents/             runner agents: agent.json and finding agents (mod.rs), agent mode, `DevSpace __agent`, which runs one with every guardrail (run.rs), connector mode, `DevSpace __connector`, the read-only Jira, GitHub, Figma, Confluence, Slack and database reads Claude Code gets as its only MCP server, and the same reads fetched before a run from what the ticket links (connect.rs), the connector library: each service's reads, the logins it uses and where each repo's values come from (shown in Settings › Connectors), and a test read (connectors.rs), the plugin library: pinning, downloading, listing the scripts in each skill's folder (with their interpreter and what the skill says of them) and building each run's copy without hooks or MCP servers, with the scripts the agent ticks allowed by their exact path (plugins.rs), the custom tool library beside the agents: reading, saving and installing the ticked tools into a run, each allowed by its exact path (tools.rs), what Allow offers for refused calls (allow.rs), the pi harness: its command line, the extension that holds pi's tools to the guardrails and the translation of its events into `stream-json` (pi.rs), DevSpace's own `sandbox-exec` profile for harnesses without a sandbox (sandbox.rs), versions of an agent (versions.rs), test sets and comparisons, run by `DevSpace __evaluate` (evaluate.rs), what an agent's latest session used, part by part, for its canvas (lastrun.rs), and the Agent tab's reading, saving and creating of their own files (edit.rs)
  src/agentlogs/          Claude Code's stream-json agent logs: parsing and the context estimate (mod.rs), listing, caching and matching sessions to runs (sessions.rs), one session for the Agent view with its text masked (view.rs)
  src/orchestrations/     orchestrations: an orchestrator agent's requests checked against its list and caps, run, and the agent resumed with the results; `DevSpace __orchestrate` drives one (mod.rs)
  src/pipelines/          pipelines: definitions, validation, placeholders and pipeline runs (mod.rs), the pipeline files in the repo (files.rs), and `DevSpace __pipeline`, which drives one pipeline run: starting ready steps, gates, Continue, Retry, Skip and Stop (coordinator.rs)
  src/services/           manifest services: free port, process group, ready check, link from output, stop on quit
  src/shell_env.rs        resolving the user's login-shell PATH and env
  src/db/                 SQLite schema and migrations
schemas/devspace.schema.json   JSON Schema for tool manifests (generated, don't edit)
schemas/pipeline.schema.json   JSON Schema for pipeline files (generated, don't edit)
scripts/make-icon.py           draws the app icon from the sidebar logo (see the file for regenerating src-tauri/icons)
manifests/                     the manifests for the user's tools, one <id>.devspace.json each (agents.devspace.json is DevSpace's own runner agents)
agents/                        runner agents, one folder each: agent.json, SKILL.md, subagents/<name>.md (named sub-agents), skills/<name>.md (extra skills) (out/ holds their client data and is git-ignored); `tools/` beside them is the custom tool library (scripts agents tick in `agent.json`'s `tools`), and `plugins.json` the plugin library: each plugin's GitHub repository, folder and pinned commit
pipelines/                     pipelines, one <id>.json each (named by `agents.devspace.json`'s `pipelines`), written by the Pipelines page in serde's JSON layout, so Prettier skips them
```

## How it works

### Tool manifests

A manifest describes one **project**: a folder of related tools that share clients, config files and outputs (for example jira-pickup's `agent-pickup.sh`, `agent-ticket.sh`, `login.sh` and `install.sh`).

The user's manifests live together in this repo's `manifests/` folder as `<id>.devspace.json`, each with a `root` pointing at its tool folder (e.g. `"root": "../../Agents/jira-pickup"`); every other path in the manifest is relative to that root. A `devspace.json` placed inside a tool folder (no `root` needed) also works, for tools that should carry their own manifest.

DevSpace scans the workspace folders the user adds in Settings (for example `~/Workspace/oxara`, which reaches `DevSpace/manifests`) for both names, up to four folders deep, without following symlinks, skipping hidden folders, `node_modules`, `worktrees`, `target`, `dist`, `build` and any `private` path. It walks one level at a time and reads every manifest on a level before listing the next, so a `private` folder is never listed as long as its manifest is shallower than it. The results live in memory (`manifest::Registry`), not SQLite; a file watcher rescans when a manifest or `.env` changes and sends `ProjectsChanged` to the frontend.

A manifest has `id` (unique across workspaces), `name`, `description`, `root` and:

- `tools`: each with `id`, `name`, `kind` (`script` or `agent`), `description`, `command`, `cwd`, `params`, `env`, `setEnv` (fixed variables), `envFromClients` (variables taken from DevSpace's clients when the run starts, see Config and secrets), `interactive` (needs the terminal), `confirm` (a warning DevSpace shows and asks about before every run, for destructive tools), `publishes` (waits for Continue in a pipeline) and `preview` (the file listing what it would publish, see Pipelines).
- `command` is an argv array run without a shell. `{name}` is replaced by a param's value; a plain argument whose placeholder is empty is dropped. A nested array is a group, e.g. `["--only", "{only}"]`, dropped when empty and repeated for each value of a `multiple` param. Booleans insert their `flag` when on.
- `params` and `env` are typed inputs: `string`, `number`, `boolean`, `enum` (with `options`), `client` (names from the project's `clients` globs, matched case-insensitively) or `file` (with a suggestion `glob`), each optionally `required`, `multiple` and with a `default`. Env inputs set the variable; a boolean sets it to `1`.
- `agents` (a glob of runner agents' `agent.json`, e.g. `*/agent.json`; each becomes a tool run by `DevSpace __agent`, with `CLAUDE_ACCOUNT`, `CLAUDE_MODEL` and `CLAUDE_EFFORT` env inputs for the run's Claude account, model and effort), `clients`, `configFiles`, `outputs`, `services` (long-running processes; `port.env` gets a free port, `urlPattern` finds a tokenised link in their output), `worktrees` (the agent's git worktree folders, e.g. `worktrees/*`), `agentLogs` (Claude Code's `stream-json` session logs, e.g. `logs/*.jsonl`), `pipelines` (a folder of pipeline files, e.g. `../pipelines`; new ones go in the first project's by id) and `private`.

Validation reports every problem as `field.path: message` (e.g. `tools[0].params[1].flag: …`), including placeholders that aren't declared, params that aren't used, and programs given as paths (`./run.sh`) that are missing or not executable. A project with any error is listed with its errors and none of its tools can be opened.

The Rust types in `src-tauri/src/manifest/types.rs` are the source of truth: `pnpm bindings` regenerates `schemas/devspace.schema.json` from them (doc comments become descriptions), and a test checks every file in `manifests/` is valid, and that its scripts exist where the tool folders are on this machine.

Manifests are committed here in `manifests/`, so the tool repos stay untouched. Never put one in a client repo.

### Runs

Every run, whether started from the UI, the tray or a schedule, is executed by a **runner**: the DevSpace binary itself started as `DevSpace __run <run-id> --db <path>` (`runs::runner`, entered from `main.rs`). There is no separate sidecar binary, so launchd plists can point at the app's own executable.

1. `start_run` checks the inputs with `manifest::command::build` (the same function the Run form's live preview uses), records the run in SQLite and starts the runner detached in its own session (`setsid`), so quitting DevSpace never kills a job. The user's login-shell environment is handed to the runner as its process environment, never written to disk.
2. The runner starts the command in a PTY (`portable-pty`; the tool leads its own session, so its pid is its process group), adds the env inputs and `setEnv`, and writes output to `runs/<run-id>/output.log` with secret values masked as `••••`: values of secret-looking keys (`*TOKEN*`, `*KEY*`, `*SECRET*`, `*PASSWORD*`) from its environment and from the tool's dotenv `configFiles`. The masking holds back only the tail of a chunk that could be the start of a secret, so prompts appear at once.
   An agent run (`kind: agent`) has a slot, the Claude account it uses; its runner waits as `queued` until it fits Settings' limits on agent runs at once and per account, in start order, and its account isn't paused after a rate-limit rejection (`runs::slots`). Scripts never wait.
3. Keystrokes and terminal resizes reach the runner through `runs/<run-id>/input.fifo` as small frames (`runs::pipe`). A named pipe, not a socket, because socket paths are capped at 104 bytes.
4. The runner records the pid, start, exit code and end in SQLite. A run the user stopped is `cancelled` whatever its exit code; a run whose runner disappeared is marked `lost` (`runs::reconcile`, on start-up and whenever runs are listed).
5. The run view streams `output.log` and status changes over a Tauri channel (`stream_run`, base64 chunks) into xterm.js, and cancels the stream when it closes. Reopening the app reattaches to any run that is still going.
6. Stop sends `SIGTERM` to the process group (the runner forwards one it receives too), then `SIGKILL` after 10 seconds. Tools with `confirm` can't start unless `start_run` gets `confirmed: true`.
7. History: the Runs page and each tool's Runs tab share `RunHistory`, whose filters live in the URL. `list_runs` takes a `RunFilter` and pages with a `(created_at, id)` cursor. `runs::history` deletes finished runs with their `runs/<id>/` folders, on request or by the retention setting (default 90 days, 500 runs per tool) at start-up; it never deletes a queued or running run, and only removes folders named like run ids.

Commands are always run as an argv array, never through `sh -c` with interpolated user input.

### Login-shell environment

GUI apps and launchd jobs on macOS do not get the user's shell `PATH`, so `gh`, `jq`, `claude`, `node` (nvm/Homebrew) would not be found. `shell_env.rs` runs `$SHELL -l -i -c 'env -0'` once at start-up (5 s timeout), keeps the result in memory, and every run uses it. If it fails, runs fall back to DevSpace's own environment and Settings shows why. Launchd plists get the same `PATH` written into `EnvironmentVariables`.

### Notifications and the menu bar

- The runner sends a notification after recording how a run ended (`notify::after_run`), so they arrive with DevSpace closed. Failed and lost runs notify unless turned off in Settings; successful ones only for tools whose bell is on (`notifications` setting, tools as `project/tool`). Cancelled runs never notify.
- From a bundled DevSpace.app they go through UserNotifications as DevSpace, with the run's id as the request id. The app's `UNUserNotificationCenterDelegate` (`notify::un::listen_for_clicks`, set in setup) turns a click into `Navigate { path: "/runs/<id>" }`, and keeps it for `take_navigation` in case the click launched the app before the page loaded. The dev build isn't a bundle, so it falls back to `osascript` (Script Editor; a click doesn't open the run). `DevSpace __notify <run id> --db <path>` sends a run's notification to try it out.
- The menu-bar icon (`tray.rs`) is a template image drawn in code, with a dot while runs are going. Its menu's header says how many things need the user beside what runs ("3 need you · 2 running · 1 queued"; with anything waiting it opens Home), from the same `home::needs_you` as the sidebar's count. Its menu lists running runs (Open, Stop), favourite tools (the star on a tool's page; runs them with their last inputs as trigger `tray`, or opens their Run tab when they ask first, ask questions or their last inputs don't fit), Open DevSpace and Quit. A thread rebuilds it from the database when runs or favourites change.
- Closing the window hides it and the Dock icon (activation policy `Accessory`); the Dock icon, Open DevSpace and a notification click show it again. Quit (menu bar or ⌘Q) exits and stops services.
- Open at login is a macOS login item through `SMAppService.mainAppService` (`login.rs`), listed under System Settings → Login Items → Open at Login with DevSpace's icon. Only an installed DevSpace.app can have one (the dev build reports `unavailable`); macOS may ask for approval (`needsApproval`). DevSpace opens with its window at login; closing it keeps DevSpace in the menu bar.
- In setup, everything is `manage`d before the window and the menu bar are created: both read state straight away.

### Home

Home (`/`, the first sidebar item and where DevSpace opens) is built by one command, `home_summary` (`src/home.rs`), from what DevSpace already records; it approves, continues or answers nothing itself. **Needs you** lists accounts paused after a rate limit (with Resume now, as on the Runs page), pipeline steps waiting for Continue (`pipeline_steps`), orchestration requests waiting for Approve, an answer or Allow more (`orchestration_items`, whose `waiting_since` a trigger keeps), failed and lost runs not yet opened, runner agent runs with refused calls not yet looked at (counted from `refusals.json`, cached by size and time) and succeeded runner agent runs whose report says `incomplete`. Each row's button opens the page where it's answered. The only state Home adds is two seen marks on `runs` (migration 10): `seen_at`, set when a finished run's page shows (`mark_run_seen`), and `refusals_seen_at`, set when its Refused tab opens (`mark_refusals_seen`; Home's link opens it with `?tab=refused`). Runs that had ended before migration 10 count as seen, and a run counts for 7 days after it ended (`home::RECENT_DAYS`). The rest: running and queued runs with why they wait (`runs::slots`), each Claude account's runs going and paused-until time, enabled schedules firing later today (local time, worked out with `localtime_r`/`mktime`), and this week since Monday 00:00 local (runs, the share that succeeded out of those that finished, cancelled aside, agent spend from the session logs Spend reads, and ticket keys named in runs' inputs). Runs, pipelines and orchestrations change in their own processes and send no event, so Home and the sidebar's count re-read it every 5 s, and on `ServicesChanged` and `ProjectsChanged`.

### Schedules

Schedules are stored in SQLite and written as LaunchAgents at `~/Library/LaunchAgents/com.oxara.devspace.schedule.<id>.plist`, loaded with `launchctl bootstrap gui/$UID` and removed with `launchctl bootout`. Supported shapes: every N minutes (`StartInterval`), hourly at :MM, daily at HH:MM, weekdays at HH:MM, and specific weekdays (`StartCalendarInterval`). Do not add a cron parser.

- The plist runs the DevSpace binary as `DevSpace __schedule <id> --db <path>` (`schedule::fire`, entered from `main.rs`) and carries only `HOME`, `PATH` and `SHELL`; never put secrets in it. When it fires it reads the schedule, rescans the workspace folders for the tool, reads the login-shell environment and calls `runs::launch::start` with the `schedule` trigger and the schedule's id, so the run is a normal detached run in history. It logs one line per firing to `schedules/<id>.log` in the data folder.
- If the schedule can't run (tool gone, inputs no longer valid, manifest errors, the tool became interactive or gained a `confirm` the schedule didn't accept), it records a failed run with the reason instead, so nothing fails silently. With `skip_if_running`, a firing while the schedule's last run is unfinished is skipped and `last_skipped_at` is set.
- `schedule::launchd::Agents` writes, loads, removes and repairs agents through the `Launchctl` trait; tests use `FakeLaunchctl`, so they never touch the real LaunchAgents. On start-up DevSpace repairs every agent (missing, not loaded, or naming another binary or `PATH`) and removes agents for deleted schedules.
- Interactive tools can't be scheduled; tools with `confirm` need the warning accepted in the editor (`confirmed`).
- Schedule plists carry `AssociatedBundleIdentifiers: com.oxara.devspace`. macOS ignores it while DevSpace is ad-hoc signed (no Team ID), so System Settings shows each schedule as a plain "DevSpace" background item from an unidentified developer; with Developer ID signing it shows DevSpace's name and icon.
- Which binary a schedule runs (`Agents::exe_for`): an installed DevSpace.app (in `/Applications` or `~/Applications`) always takes its schedules; any other binary (the dev build) keeps the one the plist names while that file exists. Updating the app keeps its path, and start-up repair rewrites any plist that differs, so updates need no extra step.

### Pipelines

A pipeline chains tools: each step is a whole run of a tool. Definitions are files in the repo, `<id>.json` in the folder a manifest's `pipelines` names (`pipelines::files`): only real files with slug names, saved with the version the editor opened (a changed file is a conflict), new ones named after the pipeline, deleted to the Trash. Pipeline runs and their steps are in SQLite (`pipeline_runs`, `pipeline_steps`) with the definition they ran; the `pipelines` table from migration 7 is no longer used. A test checks every committed pipeline against the manifests; each pipeline run is driven by `DevSpace __pipeline <id> --db <path>` (`pipelines::coordinator`), detached, which starts every step whose earlier steps are done and exits when nothing is running. A step's inputs are text with `{inputs.<name>}` and `{<step>.<field>}` placeholders; a finished step offers `status`, `exitCode` and its report's fields. A tool whose manifest says `"publishes": true` always waits for Continue, which is only on the pipeline run's page: never in a notification or the menu bar. While it waits, the page shows **Before you continue** under the canvas: the earlier steps' reports, and, when the tool's manifest names a `preview` (a JSON file in its folder, written by its own dry run in an earlier step), what it would publish, item by item, with its text as Markdown and its images (`outputs::preview`; read like outputs, never through `..`, symlinks or `private` folders, images only when an item names them). A preview older than the pipeline run is flagged.

### Orchestrations

A runner agent with `orchestrates` (tools as `project/tool`, `maxSpawns`, `maxCostUsd`) can be started as an orchestration from the Pipelines page. It never calls out of its sandbox: it writes request files beside its report and ends its session; `DevSpace __orchestrate` (`orchestrations`) checks each against its list and the Run form's rules, runs it through the queue (a tool that publishes waits for Approve, a question for an answer, anything past the caps for Allow more), then resumes the agent with `claude --resume` and the results. Runs it starts can't orchestrate.

### Config and secrets

Clients' settings have one home, owned by DevSpace, in the data folder's `clients/` (`src-tauri/src/clients/`, Settings › Clients), folder `700`, files `600`, written by `envfile`. A **client** (`Chill`) is a folder with `client.env`, for what its repos share (Jira site, Confluence, its default `CLAUDE_ACCOUNT`); each **repo** under it (`Chill_Backend`) is `<REPO>.env` (Jira project, `REPO_DIR`, `GIT_SSH_KEY`, sandbox extras, `DATABASE_URL`). `logins.env` holds the user's own logins, shared by every client (`JIRA_EMAIL`, `JIRA_API_TOKEN`, `FIGMA_TOKEN`, `SLACK_TOKEN`), edited in Settings › Connectors. A repo's values are worked out as logins, then client, then repo; a later non-empty value wins and an empty one never hides an earlier one. A repo's name is what runs, schedules, pipelines and test sets store as their `client`, so params keep that name. Names are unique ignoring case (repos across all clients), letters, digits, `_` and `-`, and `shared`, `logins`, `claude-accounts` and `client` are reserved. Known keys are grouped per level; anything else is kept and shown as Other. `GIT_SSH_KEY` is shown while it holds a path; every other secret-looking key is masked.

- Phase 16's flat layout (`<NAME>.env` and `shared.env`) keeps working until the user groups it (Settings › Clients › Group): a flat file is a repo with no client and `shared.env` sits under `logins.env`. Grouping checks every name first, writes the clients, logins and repo files, checks every repo's values are unchanged, and only then moves the flat files to the Trash.
- **Claude accounts** (Settings › Claude accounts, `clients/accounts.rs`): `clients/claude-accounts/<name>.env` holds a `claude setup-token` token (`CLAUDE_CODE_OAUTH_TOKEN`, shown as a hint at most and never read back), the account's default `MODEL` and `EFFORT`, when it was `ADDED` (tokens last a year; Home warns 30 days before) and `FAILOVER`. The user runs `claude setup-token` in their own terminal and pastes the token, so it's never in a run's output. Each account has a Claude Code config folder, `claude-config/<name>/` in the data folder, which holds no credentials and is private like `accounts/`. A runner agent's account is its run's `CLAUDE_ACCOUNT` input, else `agent.json`'s `account`, else its repo's `CLAUDE_ACCOUNT`; its model and effort are the `CLAUDE_MODEL`/`CLAUDE_EFFORT` inputs, else `agent.json`, else the account's defaults. Models are picked from one list, `accounts::MODELS` (the `fable`/`opus`/`sonnet`/`haiku` aliases, then pinned versions), in the Run form, the account dialog and the agent editor; a model saved before the list is kept and shown as it is. A DevSpace account reaches Claude Code as `CLAUDE_CODE_OAUTH_TOKEN` with `CLAUDE_CONFIG_DIR`, and pi as the same token with `PI_CLAUDE_CODE_CONFIG_DIR`; an account found only in login.sh's `accounts/` still works, with a line saying to add it. Every runner-agent run sets `CLAUDE_CODE_SUBPROCESS_ENV_SCRUB=1`, so Claude Code strips the token and every secret-looking variable from the commands the agent runs, and DevSpace's pi extension does the same with `env -u`. With **Fail-over** on (`claudeFailover`, off by default), a queued runner-agent run whose DevSpace account is paused after a rate limit moves to another DevSpace account that has room and `FAILOVER=1`, and says so in its output; `Run.account` is the account a run used.
- Runner agents read it first: `agents::run::Client::load` takes the repo's values from the store, and only when the repo isn't there falls back to the manifest's `clients` globs (jira-pickup's `clients/<name>.env` after its `env`), saying which in the run's output. Their client pickers list both, each name once ignoring case, with each repo's client as its group (`Project.clientOptions`). The folder (and `claude-config/`) is on every agent's deny list (Claude Code's settings deny rules and sandbox, pi's extension and `sandbox-exec` profile; not `--disallowedTools`, which would split its path at the space in "Application Support"), and every runner masks every secret in it.
- A manifest tool's `envFromClients` names variables a script takes from it at run time (the Workflows tools take `JIRA_EMAIL`, `JIRA_API_TOKEN`, `FIGMA_TOKEN`): `launch` records only the names (as `DEVSPACE_ENV_FROM_CLIENTS` in the run's env), and the runner reads the logins, then, when the tool has a `client` param and that repo is in the store, its client's and its own values, and sets those with a value before env inputs and `setEnv`. Node's `process.loadEnvFile` keeps a variable already set, so these win over `Workflows/.env`. Values never reach SQLite, the window or a plist; the Run form says which keys will come from there.
- Import (Settings › Clients › Import from tools) reads every dotenv file the manifests' `configFiles` name, once each: per-client patterns merge by name ignoring case into repos (a new repo goes into the client its name suggests, `Chill_Backend` into `Chill`), and plain files' login keys become the logins (their other keys go to clients the import creates). It's refused until Phase 16's flat files are grouped. Where files (or DevSpace's own copy) disagree, it shows each side as a hint (secrets) or value (the rest) with its files, and the user picks a side by its id, never a value. A client already in the store is left alone unless ticked, and its own value is the default side. Everything is checked before anything is written, and the tools' files are never changed.
- jira-pickup and code-review still read their own files until they move onto the runner.

The tools' own secrets stay in the `.env` files they already read (`../Workflows/.env`, `clients/*.env`, `env`). The Config tab edits only files listed in the manifest's `configFiles` (`src-tauri/src/config/`): the frontend names a file by its id from `list_config_files`, and every command checks it against the manifest again.

- `envfile` parses dotenv files into lines, rewrites only the entries that change (`KEY='value'`), and writes through a temp file and a rename with mode `600`. It refuses symlinks and values with `'` or line breaks.
- `read_dotenv` sends secret values as a hint at most (`••••9f2c`, for values of 12+ characters). `save_dotenv` takes a list of `set`/`remove` changes and the version the editor opened; a changed file is a `conflict` error.
- JSON files with a secret-looking key are never sent (`text: null`).
- New client files are made from `*.env.example` in the pattern's folder, else another client's file, with values emptied.

### Services

Services are listed on the Scripts page under their project and open their own page (`/tools/<project>/services/<id>`). A manifest `service` (such as code-review's `review-ui.sh`) is started by DevSpace with `PORT` set to a free port from its default, and shown in an `<iframe>` once the port answers. The CSP allows `frame-src http://127.0.0.1:* http://localhost:*` only.

Unlike runs, services belong to the app (`services::Services`, in memory): each runs in its own process group with the login-shell environment, its output is kept in memory (last 256 KB) with secrets masked, and its link is the first `urlPattern` match in its raw output (colour codes stripped), else `http://127.0.0.1:<port>/`. Stop sends `SIGTERM` to the group and `SIGKILL` after 5 seconds; `RunEvent::Exit` stops them all, and records in `services/` in the data folder (pgid and start time) let the next start-up stop any a killed or crashed DevSpace left behind. Status changes send `ServicesChanged`. Once running, DevSpace reads the page's `X-Frame-Options` and `frame-ancestors` once; a page that refuses framing is offered in the browser instead of a blank frame. code-review's review UI allows DevSpace's origins only because the manifest sets `REVIEW_FRAME_ANCESTORS`. Links that try to open a new window (from the app or an embedded service) open in the default browser; the main window is created in `lib.rs` (`create_main_window`, `create: false` in `tauri.conf.json`) to install that handler, so window settings still live in `tauri.conf.json`.

### Outputs

The Outputs tab lists files matching the manifest's `outputs` globs by walking only the folders a pattern can reach (never following symlinks, never entering hidden, `node_modules` or `private` folders), groups them by the ticket key in the name (`DE-3215`, `NOTICKET-154`), and folds `name.roundN.ext` under `name.ext` as earlier rounds. Text is read up to 2 MB, images become `data:` URLs, PDFs and other files open in their default app. Markdown links open in the browser through `open_url` (http/https only); the window never navigates.

Worktrees (from the manifest's `worktrees`) are read with `git --no-optional-locks` and `GIT_OPTIONAL_LOCKS=0`, so nothing in them is written, not even the index: branch or detached commit, commits ahead of `origin/HEAD` (else `origin/main`, `master`, `develop`), uncommitted files, and the diff from the merge base to the working tree.

## Rules

These are the user's requirements. Keep them intact.

- **Secrets never reach the frontend.** Values of keys that look secret (`*TOKEN*`, `*KEY*`, `*SECRET*`, `*PASSWORD*`, `*DATABASE_URL*`, `*_DSN*`, or marked `secret` in the manifest) are sent to the UI masked (last 4 characters at most). The UI can replace a secret but never read it back. Don't log them, don't put them in SQLite, and redact them from run output. Clients' secrets live in DevSpace's clients (`clients/` in the data folder, edited in Settings › Clients), which no agent can read, and the tools' own `.env` files.
- **Env files are written safely.** Preserve comments, order and unknown lines; single-quote values; write to a temp file and rename; `chmod 600` the result.
- **Never read `private` paths.** `accounts/` and `claude-config/` (Claude logins and their config) and anything a manifest lists as `private` is never opened, listed or indexed. Run logs, `tickets/`, `reports/`, `prs/`, `pulls/` and `drafts/` hold client data: show them in the app, but never send them anywhere.
- **Nothing is added to client repos.** DevSpace only reads the wrapped tools' worktrees (diffs, files). The one exception is the runner: it creates worktrees of client repos for runner agents (in DevSpace's data folder), and an agent that works on a ticket may commit locally on its own branch there. Nothing is ever pushed.
- **DevSpace doesn't push, open PRs or write to Jira or GitHub.** The wrapped tools do that, and keep their own attribution filters and confirmations. Interactive tools like `agent-ticket.sh` run in the PTY so the user answers their prompts. The runner only **reads** from them for runner agents: the ticket, its images, and a PR with its threads, plus the reads an agent chooses in `connectors`, fetched before the run from what the ticket links or called by the agent during it (Jira issues, searches and attachments; GitHub pull requests, issues, files and code search, only in the client's repository; Figma files, frames and frame images; Confluence pages and searches; Slack threads and channels' messages; a client's staging Postgres schema and single read-only queries through `psql`), served by DevSpace's connector process, which has no write call to make, so the agent gets the context without ever holding a token. It reads the Jira token (and, for Figma reads, `FIGMA_TOKEN`) from the client's `.env` for the request alone and never logs, stores, shows or passes it on; GitHub reads use the user's own `gh` login.
- **No network calls from the app** beyond what a wrapped tool does itself, and the runner's reads from Jira, GitHub, Figma, Confluence and Slack, and read-only queries to a client's staging database, for runner agents (made by the runner and its connector process, never the window), and git downloading a plugin from GitHub when the user adds, updates or downloads one (nothing in a plugin is run by DevSpace; a run loads only its skills, sub-agents and commands, and the scripts its agent ticks, which the agent runs inside its sandbox). No telemetry, no remote fonts or CDNs: Geist ships with the app via `@fontsource-variable/geist` and `@fontsource-variable/geist-mono` (the `geist` package is a Next.js loader and doesn't work with Vite).
- **Tauri capabilities stay minimal.** Expose only the commands in `src-tauri/capabilities/`; no general `shell:allow-execute` or broad `fs` scope for the webview. All process and file access goes through Rust commands that check paths against the scanned tool folders.
- **UI copy is in British English** ("colour", "organise", "cancelled").
- **Do not read or implement anything in `TODO.md` this is just for human notes only

## Design system (Vercel / Geist, dark only)

There is one theme: Vercel's dark dashboard. There is no light mode and no theme toggle.

- **Fonts:** Geist Sans for UI, Geist Mono for code, logs, IDs, paths, ticket keys and timestamps. Base size 14px; tables and dense lists 13px; terminal 12px mono.
- **Tokens:** defined once as CSS variables in `src/styles/globals.css` and mapped into Tailwind's theme. Components use tokens only; no raw hex values or Tailwind palette colours (`bg-zinc-900`, `text-blue-500`) anywhere else.

| Token             | Value     | Use                                        |
| ----------------- | --------- | ------------------------------------------ |
| `--bg`            | `#000000` | app background                             |
| `--bg-subtle`     | `#0a0a0a` | cards, sidebar, table rows                 |
| `--bg-hover`      | `#1a1a1a` | hovered rows and ghost buttons             |
| `--border`        | `#2e2e2e` | 1px borders and dividers                   |
| `--border-strong` | `#454545` | hovered or focused inputs                  |
| `--fg`            | `#ededed` | primary text                               |
| `--fg-muted`      | `#a1a1a1` | secondary text, labels                     |
| `--fg-subtle`     | `#707070` | placeholders, disabled                     |
| `--accent`        | `#0070f3` | focus rings, links, selected tab underline |
| `--success`       | `#00ac3a` | succeeded runs, "Ready"                    |
| `--warning`       | `#f5a623` | queued, scheduled, needs attention         |
| `--error`         | `#e5484d` | failed runs, destructive actions           |

- **Primary button:** white background, black text (`--fg` on `--bg` inverted), 32px high, 6px radius. Secondary: transparent with a 1px `--border`. Destructive: `--error` text, filled only in confirm dialogs.
- **Shape:** 6px radius for buttons and inputs, 8px for cards, 12px for dialogs. Separation comes from 1px borders, not shadows; only popovers, menus and dialogs get a soft shadow.
- **Status:** a small coloured dot plus a label (`● Running`, `● Succeeded`, `● Failed`, `● Cancelled`, `● Scheduled`), like Vercel's deployment status.
- **Layout:** left sidebar (Home, with the needs-you count beside it, then Scripts, Agents, Pipelines, Runs, Schedules, Settings); DevSpace opens on Home, a top bar with breadcrumbs (`Workflows / fp-bau`), page content max 1200px wide. Tables are full width with 13px rows, mono for IDs and durations ("2m 14s"), relative times with the exact time on hover.
- **Icons:** `lucide-react`, 16px, stroke width 1.5.
- **Motion:** 150ms ease for hover and focus; no page transitions. Respect `prefers-reduced-motion`.

When in doubt, match what vercel.com's dashboard does and the components on vercel.com/geist.

## Testing

- **Rust:** unit tests for manifest parsing and validation, placeholder expansion into argv, env-file round-trips (comments and order kept, `600` mode), secret redaction, and plist generation for each schedule shape. Put fixtures in `src-tauri/tests/fixtures/`.
- **Runner:** `runs::runner` tests run fixture scripts in a real PTY: output and exit code, masked secrets, a program that can't start, input through the pipe, and a stop that kills a background child too. `runs::launch::e2e` (ignored by default) runs a real tool through the built binary's runner mode: `cargo build && DEVSPACE_E2E_WORKSPACE=~/Workspace/oxara cargo test --manifest-path src-tauri/Cargo.toml e2e -- --ignored --nocapture`.
- **Outputs and services:** `outputs::tests::real_outputs` and `services::tests::real_review_ui` (both ignored) list the real tools' outputs and worktrees and start/stop the real review UI, printing counts and statuses only: `cargo test --manifest-path src-tauri/Cargo.toml real_ -- --ignored --nocapture`. Service tests use `python3 -m http.server` as a stand-in server.
- **Schedules:** `schedule::fire::tests::real_launchd` (ignored) loads a temporary agent into launchd (plist in a temp folder, not `~/Library/LaunchAgents`), kickstarts it, checks the run succeeds with the `schedule` trigger, and unloads it: `cargo build --manifest-path src-tauri/Cargo.toml && cargo test --manifest-path src-tauri/Cargo.toml real_launchd -- --ignored --nocapture`.
- **Migrations:** the dev app applies a new migration as soon as it's compiled, so treat one as shipped once `pnpm tauri dev` has run it; change the schema in a new migration.
- **Config:** `config` tests check the serialized views never contain a secret. `config::tests::real_config_files_never_expose_secrets` (ignored) does the same for the real tools' files and prints names and counts only: `cargo test --manifest-path src-tauri/Cargo.toml real_config_files -- --ignored --nocapture`. Frontend config tests mock CodeMirror with `vi.mock("@/features/config/CodeEditor", () => import("@/test/code-editor-mock"))`.
- **Frontend run screens:** mock the terminal with `vi.mock("@/features/runs/Terminal", () => import("@/test/terminal-mock"))` (jsdom can't render xterm) and push output or status with `emitRunEvent` from `ipc-mock`.
- **Frontend:** Vitest + Testing Library for the run form (params from a manifest), the secret field (never shows the value), and status badges. Mock IPC with `vi.mock("@/lib/ipc", () => import("@/test/ipc-mock"))` and `beforeEach(resetIpc)`, and build data with `src/test/fixtures.ts`.
- To try changes against the real tools without touching Jira, GitHub or client repos, use the tools' own `DRY_RUN=1`, or the fixture manifests in `src-tauri/tests/fixtures/`.

## Conventions

- Rust: `thiserror` for module errors, converted to a serialisable `AppError` at the command boundary. No `unwrap()` outside tests.
- TypeScript: strict mode, no `any`. Components are function components; one feature folder per area; shared primitives only in `components/ui/`.
- Keep `plan.md` current: tick tasks as they land and note any decision that changes the design here.
