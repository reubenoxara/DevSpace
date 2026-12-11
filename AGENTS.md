# AGENTS.md

Guidance for coding agents working in this repository. Read this before changing anything. What to build next is the open tickets in `.scratch/` (see Agent skills below); the domain's terms are in `GLOSSARY.md`, and why the big decisions went the way they did is in `docs/adr/`. `docs/plan-history.md` is the archived build plan: don't read it for current work.

This file holds the rules and the map. The detail of each area is in its module's doc comment (`//!` in Rust, a top-of-file comment in the frontend): read it before changing that area, and keep it current when you change the code.

## What DevSpace is

DevSpace is a macOS desktop app for running and managing the developer's own automation scripts and coding agents from one place: it finds them, runs them, shows their live output, keeps a history of every run, schedules them, chains them into pipelines, edits their config, and shows what the agents produce.

The scripts it wraps live in their own repos in a workspace folder of their own, `DevSpaceWorkspace`, which can be anywhere: its `manifests/` describes them, with paths relative to that folder, and the user adds it in Settings → Workspace folders beside this repo's `manifests/`. It's one git repo; manifests for one Mac only (a tool inside a client repo's clone) go in its git-ignored `manifests/local/`. This repo's `manifests/` holds only DevSpace's own agents (`agents.devspace.json`), and nothing here points outside the repo: a pipeline names another project's files with `{folder.<project>}`.

| Tool                                            | Path in `DevSpaceWorkspace`                | How it runs                                                        |
| ----------------------------------------------- | ------------------------------------------ | ------------------------------------------------------------------ |
| Jira workflows (`chill-cms`, `fp-bau`, `fp-wf`) | `Workflows`                                | `node <folder>/<script>.js`                                        |
| Pipeline tools (lists for pipelines)            | `Workflows/pipeline-tools`                 | `node <script>.js`                                                 |
| jira-pickup, code-review (hand-written agents)  | `Agents/jira-pickup`, `Agents/code-review` | Their own shell scripts; being retired. Their publish scripts stay |

**Never change how a wrapped tool behaves from inside this repo.** A tool that needs a change gets it in its own repo, under that repo's `CLAUDE.md`/`AGENTS.md` (ADR-0006).

DevSpace also has agents of its own:

- **Runner agents**: a folder in `agents/` (`agent.json`, `SKILL.md`, sub-agents), run by `DevSpace __agent` with every guardrail. DevSpace creates, edits and deletes them. Claude Code is always started through `agents::guard`, which App chats use too, so **a new guardrail goes there once**. A run keeps `report.md`, `refusals.json`, `reads.json` and `fields.json` in its run folder. Every agent gets the shared skills in `agents/skills/` (an agent's own skill of the same name wins); `tone` is the user's voice, which every agent drafting text that goes out under their name loads. A `pullRequest` agent reviews a PR from files the runner fetched with `gh`; one with `edit` permissions (`pr-fix`) fixes it, committing on its own branch at the PR's head for jira-pickup's `publish-pr.sh --pr` to push after Continue (the **Fix a PR** pipeline). Details: `agents` (mod.rs), `agents::run`, `agents::guard`, `agents::pull`, `agents::allow`.
- **Apps**: agents with pages of their own, built into DevSpace: `apps/<id>/app.json` and React pages in `apps/<id>/ui/`, registered in `src/apps/registry.ts`, using the App kit (`src/apps/kit/`, `src-tauri/src/apps/`). An App's runs are ordinary runs; its data folder `apps/<id>/out/` is client data, reached only by safe relative paths. The first App is **Code review** (`apps/code-review`): it publishes only through code-review's own `post-review.ts` and `submit-review.ts`, and its Ask chat only reads (`apps::chat`). Details: `apps`, `apps::github`, `apps::chat`, `apps/code-review/ui/index.tsx`.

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
pnpm tauri build        # build DevSpace.app and the .dmg (ad-hoc signed as com.oxara.devspace)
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

Each folder's detail is in its module doc or main file.

```
src/                      React app
  app/                    routes and the app shell (sidebar, top bar)
  apps/                   the App kit (kit/) and registry.ts, which imports each App's pages
  components/ui/          design-system primitives (shared ones only here)
  features/<area>/        one folder per area: home, tools, runs, schedules, config, outputs,
                          agents (sessions), agent-editor (Agents page, Agent tab), plugins,
                          pipelines, client-scope (`for`), settings (clients, connectors, accounts)
  lib/                    ipc.ts (the only place `invoke` is called), bindings.ts (generated), queries.ts
  test/                   Vitest setup, renderApp(), ipc-mock.ts, fixtures.ts, mocks
  styles/globals.css      design tokens (the only place colours are defined)
src-tauri/src/
  lib.rs                  app setup, the main window, the menu bar; everything managed before either
  commands/               #[tauri::command] handlers, thin: they call into the modules below
  manifest/               manifests: types (the source of truth), scan, watch, validate, argv building
  runs/                   runs, the runner, launch and streaming, the input pipe, masking, history,
                          slots and the queue, concurrency keys
  agents/                 runner agents: agent mode, the guard, PR reviews, connectors, plugins,
                          library tools, Allow, pi and its sandbox, versions, Evaluate, the Agent tab
  agentlogs/              Claude Code's stream-json session logs, read-only
  apps/                   Apps: finding them, their data folder, waiting PRs, Ask chats
  pipelines/              pipelines: definitions, runs, for-each boxes, files, starting, ticket
                          queries, the `__pipeline` coordinator
  schedule/               schedules, LaunchAgents, `__schedule` firing a run
  clients/                DevSpace's clients store, connections, Claude accounts, import
  team/                   team locks (ADR-0014): the lock logic over a bucket, S3 through curl
  config/, envfile/       the Config tab's files; reading and writing dotenv files safely
  outputs/                the Outputs tab: output globs, files and worktrees, read-only
  home.rs, tray.rs        Home's summary and needs-you count; the menu bar
  notify/, login.rs       notifications when runs end; Open at login
  shell_env.rs            the user's login-shell PATH and env
  db/                     SQLite schema and migrations
schemas/                  JSON Schemas for manifests and pipeline files (generated, don't edit)
manifests/                agents.devspace.json, DevSpace's own agents (the wrapped tools' are in DevSpaceWorkspace)
agents/                   runner agents, one folder each (out/ is client data, git-ignored),
                          the tools/ library, shared skills/ (tone.md: the user's voice) and
                          plugins.json
apps/                     Apps: app.json, ui/, out/ (client data, git-ignored)
pipelines/                one <id>.json per pipeline (serde's layout, so Prettier skips them);
                          each file's `description` says what it does
infra/team-locks/         Terraform for the team locks' bucket, applied by the user, never by DevSpace
docs/adr/, GLOSSARY.md    decisions and terms; .scratch/ holds the tickets
```

## How it works

Each area in a few lines: what you must know before touching it. The rest is in the modules named.

- **Manifests.** A manifest (`manifests/<id>.devspace.json`, with `root` naming the tool's folder) describes one project of scripts. The Rust types in `manifest/types.rs` are the source of truth: `pnpm bindings` regenerates the schema, and a test checks every committed manifest, and the tools' too where `DevSpaceWorkspace/manifests` (or `DEVSPACE_TOOLS_MANIFESTS`) is on the machine. Projects are found by scanning the workspace folders in Settings and kept in memory, not SQLite. **Never put a manifest in a client repo.** Details: `manifest`.
- **Runs.** Every run, from the window, the menu bar or a schedule, is executed by a detached runner (`DevSpace __run <id>`, ADR-0002) that outlives the app, owns a PTY, masks secrets in `output.log` and records how the run ended. **Commands are argv arrays, never `sh -c` with user input.** Agent runs queue for a Claude account slot; runs sharing a concurrency key never overlap. Tools with `confirm` can't start without `confirmed: true`. Runs use the user's login-shell environment (`shell_env`), never written to disk. Details: `runs`, `runs::runner`, `runs::launch`, `runs::slots`.
- **Notifications, menu bar and Home.** The runner notifies when a run ends, so notifications arrive with DevSpace closed. Closing the window keeps DevSpace in the menu bar. Home is built from what DevSpace already records; it answers nothing itself, and each row opens the page where it's answered. The menu bar's count is Home's `needs_you`. Details: `notify`, `tray`, `home`, `lib.rs`.
- **Schedules** are LaunchAgents that run `DevSpace __schedule <id>`, so they fire with DevSpace closed (ADR-0003). Only launchd's own shapes: **don't add a cron parser.** A plist carries only `HOME`, `PATH` and `SHELL`: **never put secrets in it.** A schedule that can't run records a failed run with the reason. Tests use `FakeLaunchctl`, never the real LaunchAgents. Details: `schedule`.
- **Pipelines** chain scripts and agents, each step a whole run. Definitions are files in `pipelines/` (ADR-0007), runs are in SQLite, and each pipeline run is driven by a detached `DevSpace __pipeline`. A script that `publishes` always waits for Continue, which is only on the pipeline run's page, never in a notification or the menu bar. For-each boxes run their steps once per item (ADR-0008). Details: `pipelines`, `pipelines::coordinator`.
- **Clients and secrets.** Clients' settings live in DevSpace's data folder `clients/` (logins, then client, then repo; ADR-0009), written only through `envfile`. A run reads only the services its repo is connected to. Claude accounts hold `setup-token` tokens, each with its own config folder (ADR-0010). The Config tab edits only a manifest's `configFiles`, named by id and checked again on every command. Details: `clients`, `clients::accounts`, `config`, `envfile`.
- **Outputs** only read: output globs are walked without following symlinks or entering hidden, `node_modules` or `private` folders, and worktrees are read with git's optional locks off. Details: `outputs`.
- **No services or frames.** DevSpace runs no long-running services, and the window loads no frames (`frame-src 'none'`); a tool that needs a page is an App (ADR-0011).

## Agent skills

### Issue tracker

Local markdown: features and their tickets under `.scratch/<feature>/`. See `docs/agents/issue-tracker.md`.

### Triage labels

The five defaults (`needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`) as each ticket's `Status:` line, plus `done`. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: `GLOSSARY.md` and `docs/adr/` at the repo root. See `docs/agents/domain.md`.

## Rules

These are the user's requirements. Keep them intact.

- **Secrets never reach the frontend.** Values of secret-looking keys (`*TOKEN*`, `*KEY*`, `*SECRET*`, `*PASSWORD*`, `*PASSWD*`, `*DATABASE_URL*`, `*_DSN*`, or marked `secret` in a manifest) reach the UI masked, the last 4 characters at most. The UI can replace a secret but never read it back. Never log them, store them in SQLite or put them in a plist; the runner masks them in run output. Clients' secrets live in DevSpace's `clients/`, which no agent can read, and in the tools' own `.env` files.
- **Env files are written safely**, only through `envfile`: comments, order and unknown lines kept; values single-quoted; a temp file and a rename; mode `600`.
- **Never read `private` paths.** `accounts/`, `claude-config/` and anything a manifest lists as `private` are never opened, listed or indexed. Every agent's deny list holds DevSpace's `clients/`, `claude-config/` and the home folder's logins (`.ssh`, `.aws`, gh's config, `.claude` and the rest of `run::HOME_SECRETS`).
- **Client data stays on this Mac.** Run logs, `tickets/`, `reports/`, `prs/`, `pulls/`, `drafts/` and Apps' `out/` hold client data: show them in the app, never send them anywhere.
- **Nothing is added to client repos.** DevSpace only reads the wrapped tools' worktrees. The one exception: the runner makes worktrees of client repos for runner agents, in DevSpace's data folder, and an agent working on a ticket may commit locally on its own branch there. DevSpace never pushes.
- **Agents never hold a token** (ADR-0004). The runner and its connector process read for runner agents (Jira, GitHub in the client's repository, Figma, Confluence, Slack, a client's staging Postgres read-only, Sigrid `GET` only, Google Sheets and Docs only for files the ticket links or the client lists), with the token read for one request and never logged, stored, shown or passed on. The connector offers agents read calls only. Every run scrubs secret-looking variables from the commands the agent runs, and loads only the user's Claude Code settings (`--setting-sources user`), never a worktree's own `.claude/`.
- **DevSpace doesn't push, open PRs or write to Jira or GitHub.** The wrapped tools' scripts do, marked `publishes`, after Continue with a preview, keeping their own attribution filters and confirmations. Interactive tools run in the PTY so the user answers their prompts. ADR-0005 moves writes into connectors, carried out only after Continue; until a connector write lands, this rule stands as written.
- **Your own Claude Code changes only when you flip a switch** (ADR-0012). A plugin's **In Claude Code** switch installs it at user scope from DevSpace's marketplace folder, through `claude plugin` only; off uninstalls it. DevSpace never writes to `~/.claude` (or a `CLAUDE_CONFIG_DIR`) itself, never runs anything in a plugin, and leaves its hooks and MCP and LSP servers out unless the user lets them in for that commit; it adds only one `SessionStart` hook of its own, printing `<name> (<commit>) loaded from DevSpace`. Runner agents' copies never get hooks or servers.
- **No network calls from the app** beyond: what a wrapped tool does itself; the runner's and connector's reads above, for runner agents (never from the window), Sigrid at `sigrid-says.com` (`GET` only), and Google's token exchange at `oauth2.googleapis.com` then `GET` only on `sheets.googleapis.com` and `docs.googleapis.com`; the Code review App's read-only `gh` list of PRs waiting on the user; a pipeline schedule's ticket query (Jira and `gh`, read only); and git downloading a plugin when the user adds or updates one (DevSpace runs nothing in it; a run loads only its skills, sub-agents and commands, and the scripts its agent ticks, which run inside the agent's sandbox). No telemetry, no remote fonts or CDNs: Geist ships with the app via `@fontsource-variable/geist` and `@fontsource-variable/geist-mono` (the `geist` package is a Next.js loader and doesn't work with Vite).
- **Tauri capabilities stay minimal.** Expose only the commands in `src-tauri/capabilities/`; no general `shell:allow-execute` or broad `fs` scope for the webview. All process and file access goes through Rust commands that check paths against the scanned tool folders.
- **UI copy is in British English** ("colour", "organise", "cancelled").
- **Don't read or implement anything in `TODO.md`**: it's for human notes only.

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
- **Layout:** left sidebar (Home with the needs-you count, Apps with each App beneath it, Scripts, Agents, Plugins, Pipelines, Runs, Schedules, Settings); DevSpace opens on Home; a top bar with breadcrumbs (`Workflows / fp-bau`); page content max 1200px wide. Tables are full width with 13px rows, mono for IDs and durations ("2m 14s"), relative times with the exact time on hover.
- **Icons:** `lucide-react`, 16px, stroke width 1.5.
- **Motion:** 150ms ease for hover and focus; no page transitions. Respect `prefers-reduced-motion`.

When in doubt, match what vercel.com's dashboard does and the components on vercel.com/geist.

## Testing

- **Rust:** unit tests next to the code; fixtures in `src-tauri/tests/fixtures/`. `runs::runner` tests run fixture scripts in a real PTY. Tests never touch the real LaunchAgents (`FakeLaunchctl`), Claude Code (a stand-in `claude`) or the user's data.
- **Ignored tests against the real tools**, printing counts and names only:
  - `runs::launch::e2e`: `cargo build && DEVSPACE_E2E_WORKSPACE=~/Workspace/oxara cargo test --manifest-path src-tauri/Cargo.toml e2e -- --ignored --nocapture`
  - outputs and worktrees: `cargo test --manifest-path src-tauri/Cargo.toml real_ -- --ignored --nocapture`
  - launchd: `cargo build --manifest-path src-tauri/Cargo.toml && cargo test --manifest-path src-tauri/Cargo.toml real_launchd -- --ignored --nocapture`
  - config files never exposing secrets: `cargo test --manifest-path src-tauri/Cargo.toml real_config_files -- --ignored --nocapture`
- **Migrations:** the dev app applies a new migration as soon as it's compiled, so treat one as shipped once `pnpm tauri dev` has run it; change the schema in a new migration.
- **Frontend:** Vitest + Testing Library. Mock IPC with `vi.mock("@/lib/ipc", () => import("@/test/ipc-mock"))` and `beforeEach(resetIpc)`, and build data with `src/test/fixtures.ts`. Mock the terminal with `vi.mock("@/features/runs/Terminal", () => import("@/test/terminal-mock"))` (jsdom can't render xterm) and push output or status with `emitRunEvent`; mock CodeMirror with `vi.mock("@/features/config/CodeEditor", () => import("@/test/code-editor-mock"))`.
- To try changes against the real tools without touching Jira, GitHub or client repos, use the tools' own `DRY_RUN=1`, or the fixture manifests in `src-tauri/tests/fixtures/`.

## Conventions

- Rust: `thiserror` for module errors, converted to a serialisable `AppError` at the command boundary. No `unwrap()` outside tests.
- TypeScript: strict mode, no `any`. Components are function components; one feature folder per area; shared primitives only in `components/ui/`.
- Docs: a module's doc comment says what it is and the rules it keeps; update it with the code. Keep this file to rules and the map.
- Keep the tickets current: set a ticket's `**Status:**` as it moves (`done` when it lands), record a decision that's hard to reverse as an ADR in `docs/adr/`, and note any decision that changes the design here.
