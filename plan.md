# DevSpace plan

DevSpace is a macOS desktop app, styled like Vercel's dark dashboard, for running and managing automation scripts (`../Workflows`, `../QA-Automation`) and coding agents (`../Agents/jira-pickup`, `../Agents/code-review`). See `AGENTS.md` for the stack, architecture and rules.

Phases 0–8 built it as a launcher and viewer. From Phase 9 (Phases 9–12 agreed; 13–15 are still a draft) the goal is wider: **a workbench for building, combining and watching agents, safely, for client work.** New agents should take an afternoon, not a few hundred lines of Bash; agents should be assembled from parts (tools, connectors, skills, plugins, sub-agents) and proven against each other before they're used for clients; agents should hand work to each other and run side by side; and what an agent does, spends and is refused should be visible live and afterwards. The core of `AGENTS.md`'s rules doesn't change: secrets never reach the UI, client data stays on this laptop, and nothing is pushed or published without the user. Phase 10 relaxes three rules for runner agents only (see its choices).

## Decisions

| Topic           | Decision                                                                                                                                                                                                  |
| --------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Framework       | Tauri 2 (Rust) + React 19 + TypeScript + Vite                                                                                                                                                             |
| Platform        | macOS only                                                                                                                                                                                                |
| Theme           | Vercel / Geist, dark only, no toggle                                                                                                                                                                      |
| Package manager | pnpm                                                                                                                                                                                                      |
| Finding tools   | A `devspace.json` manifest in each tool's folder, scanned from workspace folders added in Settings                                                                                                        |
| Agents          | Wrap the existing agent scripts as they are, and browse what they produce (reports, PR drafts, worktree diffs). No in-app agent builder in v1 (one came after v1, in Phase 10)                            |
| Secrets         | Stay in the tools' existing `.env` files; DevSpace edits them, masked, `chmod 600`                                                                                                                        |
| Background      | Runs are detached (`devspace-run`), schedules are launchd LaunchAgents, so nothing stops when the app quits                                                                                               |
| code-review UI  | Started by DevSpace and embedded in an iframe tab                                                                                                                                                         |
| Extras in v1    | macOS notifications, menu-bar icon                                                                                                                                                                        |
| Not in v1       | Windows/Linux, light theme, in-app agent builder (Phase 10), command palette, Keychain, editing tool source code                                                                                          |
| After v1        | Agreed: an agent run view (Phase 9, done), building agents from parts (Phase 10), evaluating versions (Phase 11), choosing the harness (Phase 12). Draft: pipelines, parallel runs, orchestrators (13–15) |

## Screens

- **Scripts** (called Tools until 2026-11-04): grid or list of every tool found, grouped by workspace folder, with kind (Script / Agent), last run status and a Run button.
- **Tool detail:** tabs for Overview (description, command, last runs), Run (form built from the manifest's params and env), Runs (this tool's history), Schedules, Config, Outputs (agents) and Services (when the manifest has one).
- **Run view:** header with status, duration, inputs and Stop / Run again; full-height terminal below.
- **Runs:** all runs across tools, filterable by tool, client, status and trigger (manual, schedule, tray).
- **Schedules:** every schedule, next run time, enabled toggle.
- **Settings:** workspace folders, log retention, notification preferences, launch at login, the resolved shell `PATH` (read-only, with a Refresh button).
- **Menu bar:** running jobs with elapsed time and Stop, favourite tools to run with their last inputs, Open DevSpace, Quit.

## Phases

Each phase ends with the app usable for what it covers. Tick tasks as they land.

### Phase 0: Scaffold and design system

- [x] `git init`, `.gitignore` (node_modules, target, dist, `.DS_Store`)
- [x] Create the Tauri 2 + React + TS + Vite app with pnpm; set the bundle id `com.oxara.devspace`, app name DevSpace, minimum macOS 13
- [x] Tailwind v4 and the tokens in `src/styles/globals.css` from `AGENTS.md`; Geist Sans and Mono from Fontsource (`@fontsource-variable/geist`, `-mono`), bundled locally
- [x] UI primitives in `src/components/ui/`: Button (primary, secondary, ghost, destructive), Input, Select, Switch, Badge / StatusDot, Table, Tabs, Dialog, DropdownMenu, Tooltip, Toast, EmptyState, Skeleton (plus Card and Page)
- [x] App shell: sidebar, breadcrumbs top bar, routes for Tools, Runs, Schedules, Settings; window with transparent title bar and traffic lights inset
- [x] ESLint, Prettier, Vitest, `cargo clippy` / `fmt`; `tauri-specta` wired up so `src/lib/bindings.ts` is generated on `pnpm tauri dev`
- [x] SQLite with migrations (`workspaces`, `tools`, `runs`, `schedules`, `settings`), WAL mode

Also done: Rust installed with rustup; `AppInfo` command and Settings › About show the data folder and schema version; Tauri capabilities trimmed to `core:default` and window dragging (opener plugin removed); CSP set.

**Done when:** the app opens to an empty Tools page that looks like a Vercel dashboard page, and all checks pass.

### Phase 1: Manifests and discovery

- [x] Write `schemas/devspace.schema.json` (see `AGENTS.md` for fields) and the matching Rust types with validation errors that name the file and field
- [x] Scanner: walk workspace folders for `devspace.json`, skip `node_modules`, `.git`, `worktrees` and `private` paths; watch for changes with `notify` and rescan
- [x] Settings page: add and remove workspace folders with the native folder picker
- [x] Tools page and tool Overview tab; tools with invalid manifests are listed with their error instead of being hidden
- [x] Manifests in `manifests/` for: `Workflows` (`chill-cms`, `fp-bau`, `fp-wf`, `scripts/jira-lookup.js`), `jira-pickup` (`agent-pickup.sh`, `agent-ticket.sh`), `code-review` (`agent-review.sh`, `review-ui.sh` as a service, `PORT` from 4780), `cardfactory-playwright`. Check each tool's README for its real arguments
- [x] ~~Copy those manifests into the tool repos~~ Kept in `DevSpace/manifests/` instead, each with a `root`, so there's one place to edit and the tool repos stay clean

Decisions made while building it:

- One manifest describes a **project** with a `tools` list, since jira-pickup and code-review each have several entry points sharing clients and config.
- Commands support optional groups (`["--only", "{only}"]`) so flag-style CLIs like chill-cms fit; `confirm` makes destructive tools ask first (`scripts/jira-lookup.js` deletes Jira tickets).
- Scanned projects are kept in memory, not SQLite (migration 2 drops the `tools` table). Runs keep their own copy of the tool id and inputs.
- The schema is generated from the Rust types rather than hand-written.
- Manifests live in `DevSpace/manifests/<id>.devspace.json` with a `root` per tool, not in the tool repos. A `devspace.json` inside a tool folder still works. The scanner walks level by level so central manifests' `private` folders are never listed.
- code-review's `review-ui.sh` needs a token in its URL, so its service sets `NO_OPEN=1` and declares a `urlPattern` to read the link from its output (used in Phase 5).
- The Card Factory manifest has no Allure report tool: only the reporter is installed, not the CLI.

**Done when:** pointing DevSpace at `~/Workspace/oxara` lists every tool above with its params.

### Phase 2: Running with live logs

- [x] `shell_env.rs`: resolve the login-shell env once, with a 5 s timeout and a clear error in Settings if it fails
- [x] Runner: detach (`setsid`), PTY via `portable-pty`, write `output.log`, record the run in SQLite, redact secret values, handle `SIGTERM`
- [x] ~~Bundle `devspace-run` as a Tauri sidecar~~ The runner is a mode of the DevSpace binary (`DevSpace __run <id>`), so nothing extra ships
- [x] Run form generated from the manifest: client picker from `clients`, enums as selects, booleans as switches, `multiple` as a tag input, env inputs under "Environment"; remember the last inputs per tool
- [x] Run view: xterm.js fed by a Tauri channel tailing the log, with follow / pause scroll, search, copy and "open log in Finder"
- [x] Interactive input: keystrokes from the terminal go to the PTY, so `agent-ticket.sh` and other prompting tools work
- [x] Stop (`SIGTERM` to the group, `SIGKILL` after 10 s) and Run again with the same inputs
- [x] Reattach on launch: mark runs whose process is gone as `lost` if they have no exit code

Decisions made while building it:

- No sidecar: the app binary doubles as the runner, which keeps one executable for the app, its runs and (in Phase 6) launchd.
- Keystrokes and resizes go through a named pipe in the run's folder; a Unix socket path there would pass macOS's 104-byte limit.
- The shell environment is passed to runners in memory only; the run row stores just the env inputs and `setEnv`.
- The command shown in the Run form is built by the same Rust function as the real run, so they can't disagree.
- Checked in the app (2026-11-03): fp-bau Sprint sync and fp-wf Wireframe sync runs, the `DRY_RUN=1` jira-pickup run (all exit 0), and Stop (the run ended `cancelled` within a second, with no processes left behind).
- Not verified by hand (skipped): quitting and reopening DevSpace during a run. The runner tests and an end-to-end run of chill-cms's tests through the real binary cover a runner outliving the app.

**Done when:** `DRY_RUN=1 agent-pickup.sh fp` runs from the app with live output, survives quitting and reopening DevSpace, and can be stopped.

### Phase 3: Run history

- [x] Runs page: table with tool, client, trigger, status, started, duration; filters and search by ticket key in the inputs
- [x] Open any past run to replay its log in the terminal (read-only)
- [x] Per-tool Runs tab
- [x] Retention setting (default: keep 90 days or 500 runs per tool) with a cleanup on start-up; deleting a run removes its log folder

**Done when:** a week of runs can be filtered down to "failed fp-bau runs" in two clicks.

Decisions made while building it:

- Filters live in the URL (`/runs?status=failed&tool=fp-bau&q=PXM-1817`), so going back from a run returns to the same list. The two clicks are the **Failed** status toggle and the project name under any fp-bau run; the Tool menu does the same in more clicks.
- **Failed** includes `lost` runs, and **Running** includes `queued` ones.
- The Tool and Client menus list what has runs (`run_facets`), not what the manifests list, so runs of a removed tool can still be found.
- Search matches the inputs, command, client and tool name (SQL `LIKE`, wildcards escaped). Pages of 50, newest first, with a cursor of the last run's `(created_at, id)`.
- Retention is stored in the `settings` table. Cleanup runs at start-up and on save; it never touches queued or running runs, and also removes run folders more than a day old that have no row. Only folders named like run ids are ever removed.
- Deleting one run is on the run page, for finished runs only, after a confirmation.
- The run page's terminal ignores typing once a run has ended.

### Phase 4: Config and secrets

- [x] `envfile` module: parse and write dotenv files keeping comments, blank lines and order; single-quoted values; temp file + rename; `chmod 600`
- [x] Config tab listing the manifest's `configFiles` (expanding globs like `clients/*.env` into one entry per client)
- [x] Editor: plain values editable, secret values masked with Replace; add and remove keys; warn when a file is not `600` and offer to fix it
- [x] JSON editor for `settings.json`-type files (CodeMirror, JSON mode, validated before save)
- [x] "New client" action that copies `env.example` / an existing client file with the values blanked
- [x] Tests proving secret values never cross IPC

**Done when:** a Jira token in `clients/fp.env` can be replaced from the app, and the old value is never visible.

Decisions made while building it:

- The Config tab belongs to the project, so every tool of a project shows the same files. Files are named by an id (their path relative to `root`, e.g. `clients/FP_BAU.env`) and every command checks it against the manifest's `configFiles` again; `private` folders are never listed.
- A `configFiles` wildcard may only be one `*` in the file name (`clients/*.env`), so only one known folder is ever listed. Validation reports anything else.
- A secret crosses IPC as `••••` plus its last four characters, and only when it's at least 12 characters long; shorter ones show just `••••`. Replacing one sends only the new value, typed into a password field. `GIT_SSH_KEY` counts as a secret because of its name.
- Only entries that change are rewritten (`KEY='value'`, keeping `export`); every other line is written back byte for byte. Values with a single quote or a line break are refused, since the shell and dotenv can't both read them.
- Saves are checked against the file's version (modification time and size, nothing from the content) and refused with a "changed on disk" banner if it moved on; there's no merge.
- A JSON file with any secret-looking key is never sent; the tab says which keys and to edit it elsewhere. JSON saves keep the file's permissions and are validated in the editor and again in Rust.
- New client files come from the folder's `*.env.example`, else another client's file, with every value emptied. Client pickers pick the new client up straight away.
- An ignored test reads the real tools' config files through the same code and checks no secret value is in any view: `cargo test --manifest-path src-tauri/Cargo.toml real_config_files -- --ignored --nocapture`. It passed against all 14 files.
- Found while building it: `Workflows/.env` and jira-pickup's `CHILL_FE_CMS.env` and `CHILL_WP_CMS.env` are `644`; the tab offers Make private.

### Phase 5: Agent outputs and services

- [x] Outputs tab: files matching the manifest's `outputs` globs, grouped by ticket key (`PXM-1817`, `NOTICKET-123`) and newest first, with round files (`.roundN.md`) shown as history
- [x] Markdown viewer styled with the design tokens (headings, tables, code in Geist Mono)
- [x] Worktree view: list `worktrees/*`, show branch, commits ahead of base and a read-only diff
- [x] "Reveal in Finder" and "Open in editor" for any output
- [x] Services: start `review-ui.sh` with a free `PORT`, wait for the port, show it in an iframe tab; Stop and Restart; stop services when DevSpace quits (unlike runs)

**Done when:** after an `agent-review.sh` run, its report is readable in DevSpace and the review UI opens in a tab without a terminal.

Decisions made while building it:

- Outputs is a tab on the tool page, like Config, and belongs to the project. Services are listed on the Tools page beside the project's tools (with a live status) and each opens its own page, `/tools/<project>/services/<id>`, so the review UI gets the whole page and doesn't sit under one tool's name.
- Output globs are matched by DevSpace's own walk, not by `glob::glob`, so `**/*` can't list a `private` folder. Each entry stops at 2,000 files.
- Rounds group by the name without `.roundN`; the newest file without a round is "Latest". Files with no ticket key go under "No ticket", last.
- "Open in editor" became **Open** (the file's default app, via `open`), alongside **Show in Finder**. Markdown links open in the browser; other links do nothing.
- Worktrees are a new manifest field, `worktrees: "worktrees/*"` (code-review and jira-pickup), rather than a fixed folder name. A folder without its own `.git` shows "Not a git worktree" instead of the parent repo's state. The 18 code-review worktrees are read side by side in about 0.7 s.
- The diff runs from the merge base with `origin/HEAD` to the working tree, so uncommitted changes show; untracked files don't.
- Services aren't detached like runs: they stop when DevSpace quits. A service counts as running when its port answers, and failed if it exits or doesn't answer within a minute. The page is shown in an iframe, with **Open in browser** beside it.
- A page can refuse to be framed, and the review UI does (`frame-ancestors 'none'`, deliberately, against clickjacking), which showed as a blank frame. Once a service is running DevSpace asks its page once (a local GET to 127.0.0.1) and reads `X-Frame-Options` and `frame-ancestors`; a page that refuses gets an "It opens in your browser" panel with **Open in browser** instead of the frame. To show the review UI in the app, code-review now reads `REVIEW_FRAME_ANCESTORS` (default still `'none'`, plain origins only, in its `ui/http.ts`), and the code-review manifest sets it to DevSpace's window origins, `tauri://localhost http://localhost:1420`. That change lives in the `Agents` repo.
- Links that open a new window (`target="_blank"`, `window.open`), such as "open on GitHub" in the embedded review UI, open in the default browser: the main window is built in `lib.rs` from its `tauri.conf.json` entry (`create: false`) with an `on_new_window` handler that never opens a second webview.
- Each running service has a record in `~/Library/Application Support/DevSpace/services/` (process group and start time). A DevSpace that was killed or crashed (including the dev build's restarts) skips the quit handler, so on start-up DevSpace stops the groups those records name, but only when the leader's start time still matches, so a reused pid is never signalled.
- Checked against the real tools (ignored tests): 44 code-review and 29 jira-pickup outputs listed, 26 worktrees read, and `review-ui.sh` started on a free port, its tokenised link found, then stopped with the port freed.
- Still to check at packaging (Phase 8): that the built app (served from `tauri://`) can frame `http://127.0.0.1` the way the dev build (served from `http://localhost:1420`) does.

### Phase 6: Scheduling

- [x] Schedule editor on the tool page: inputs (same form as Run) plus a shape picker: every N minutes, hourly at :MM, daily at HH:MM, weekdays at HH:MM, chosen weekdays at HH:MM
- [x] Generate the LaunchAgent plist (`ProgramArguments` calling `devspace-run`, `EnvironmentVariables` with the resolved `PATH`, `StandardOutPath` / `StandardErrorPath` to a schedule log); load with `launchctl bootstrap`, unload with `bootout`
- [x] Schedules page with next run time, last result and an enabled toggle; Run now
- [x] On start-up, check every enabled schedule's plist exists and is loaded, and repair it if not
- [x] Option to skip a scheduled run if the previous one from the same schedule is still going

**Done when:** a weekday 08:30 jira-pickup schedule fires with DevSpace quit, and its run shows up in history.

Decisions made while building it:

- No separate `devspace-run`: the plist runs the DevSpace binary as `DevSpace __schedule <id> --db <path>`, which starts a normal detached runner (`__run`) with the `schedule` trigger and the schedule's id on the run. It exits straight after, so launchd's clean-up of the job never touches the run.
- The plist carries only `HOME`, `PATH` and `SHELL`. The rest of the environment comes from the login shell when the schedule fires, the same as a run from the app, so no token is written to a plist.
- A schedule that can't run (tool gone, inputs no longer valid, manifest errors) records a failed run with the reason, so it shows in history (and later as a notification) instead of failing silently in a log.
- Interactive tools can't be scheduled. A tool with `confirm` can, once the editor's "Run it on this schedule without asking each time" is ticked; if a tool gains `confirm` later, its schedules fail until that's accepted.
- Next run times are worked out in the UI from the shape in local time. "Every N minutes" has no fixed next time: launchd counts it from when the agent was loaded.
- **Run now** kickstarts the real LaunchAgent, so it checks the same path launchd uses.
- Start-up repair rewrites any agent whose plist differs from what this binary would write. The dev build and a built DevSpace.app would therefore keep pointing schedules at themselves, so whichever started last owns them. Phase 8 must settle this, for example by repairing only from the built app.
- Checked against real launchd with a temporary agent (ignored test `real_launchd`): it fired, the run succeeded with the `schedule` trigger, and the agent was removed.
- Checked in the app (2026-11-03): a weekday jira-pickup dry-run schedule (FP_BAU, `MAX=1`) succeeded from **Run now**, and again when launchd fired it at its set time (16:09 for the check). DevSpace was open for that run; the app plays no part in firing, so the "with DevSpace quit" part was accepted without a separate check.
- Migration 4 was changed after the dev app had applied it, which broke schedules in the running app. The column moved to migration 5, and AGENTS.md now says a migration counts as shipped once `pnpm tauri dev` has run it.

### Phase 7: Notifications and menu bar

- [x] Notifications when a run finishes (failed always; succeeded configurable per tool); clicking opens that run. `devspace-run` sends them, so they work when the app is closed
- [x] Menu-bar icon (monochrome template image) with running jobs, favourites and Open / Quit; a dot on the icon while anything is running
- [x] Closing the window keeps DevSpace in the menu bar; Quit from the menu exits
- [x] Launch at login setting (a macOS login item through `SMAppService`; see Phase 8)

**Done when:** a scheduled run that fails overnight leaves a notification that opens its log.

Decisions made while building it:

- The runner sends notifications (there's no `devspace-run`). From a bundled DevSpace.app they use UserNotifications as DevSpace with the run id as the request id, and the app's delegate opens that run on a click, including when the click launches the app. The dev build isn't a bundle, which UserNotifications needs, so it falls back to `osascript`: shown as Script Editor, and a click doesn't open the run. Settings says so in the dev build.
- Failed and lost runs notify by default (Settings switch); successes only for tools whose bell (tool page header) is on. Runs the user stopped never notify.
- Favourites are the star on a tool's page. From the menu bar they run with their last inputs (trigger `tray`). Tools that ask first or ask questions, or whose last inputs no longer fit, open their Run tab instead, shown with "…".
- The menu-bar icon is the sidebar logo (a rounded square with `>_` cut out) as a template image drawn in code (no image files), with a dot at its top right while runs are going. It started as Vercel's triangle and was changed to match the app icon. The menu is rebuilt from the database every 2 s when something changes, and every 10 s while runs are going, for their elapsed time.
- Closing the window hides the Dock icon too; DevSpace lives in the menu bar until opened. (Open at login first started it hidden with `--background`; Phase 8 changed that.)
- The schedule question left from Phase 6 is settled: an agent keeps the binary its plist names while that file exists, and moves to the running binary only if it's gone. So the dev build and a built app don't take each other's schedules.
- Checked with a debug DevSpace.app (2026-11-03): a run's notification sent by the bundled binary appeared as DevSpace, and clicking it brought DevSpace forward on that run's page. Notifications from the dev build (`osascript`) open Script Editor when clicked, as expected.
- That needed the bundle signed with its own identifier: the linker's ad-hoc signature (`devspace-<hash>`) made macOS refuse permission without asking. `bundle.macOS.signingIdentity` is now `"-"` (ad-hoc, identifier `com.oxara.devspace`), the local-use signing Phase 8 planned, done early. Also, macOS only asks once the app has been opened as an app; a binary run from a terminal is refused until then.
- Not yet true for schedules: Morning Pickup points at the dev binary, so its notifications come through `osascript`. Phase 8 moves schedules to the installed app, after which a failed overnight run notifies as DevSpace and opens its log.
- Building it found a start-up bug: the window (and now the menu bar) were created before the database was managed, and the menu bar read it at once and crashed. Setup now manages everything first.

### Phase 8: Packaging

- [x] App icon in the Vercel style (white mark on black)
- [x] `pnpm tauri build` produces `DevSpace.app` and a `.dmg`; ad-hoc signing for local use, with notes for Developer ID signing and notarisation if it is ever shared
- [x] Check the bundled `devspace-run` path is stable across updates, since launchd plists point at it; rewrite plists on version change
- [x] README: install, add a workspace, write a manifest

**Done when:** DevSpace installs from its `.dmg`, schedules and notifications work from the installed app, and updating it needs no extra steps.

Decisions made while building it:

- The app icon is the sidebar logo, a light rounded square with a black `>_`, drawn by `scripts/make-icon.py` (standard-library Python) and turned into every size with `pnpm tauri icon`. The menu-bar icon draws the same logo as a template image, the `>_` cut out of a solid square.
- The bundled executable is `DevSpace` (`mainBinaryName`), so processes, runs and login items read DevSpace, not the Cargo package name `devspace`. The bundle identifier stays `com.oxara.devspace`.
- Builds are ad-hoc signed with the hardened runtime (`signingIdentity: "-"`, set in Phase 7 for notifications). `codesign --verify --deep --strict` passes and the `.dmg` checks out with `hdiutil verify`. The README has the Developer ID and notarisation steps for sharing it.
- Schedules belong to the installed app. An installed DevSpace.app always takes them; the dev build only takes one whose binary is gone. Updating replaces the bundle at the same path, and start-up repair rewrites any plist that differs. Checked by updating the installed app twice: Morning Pickup was rewritten and reloaded each time, still running the installed app.
- Open at login became a real login item (`SMAppService.mainAppService`), so it's listed under Open at Login with DevSpace's icon (checked in System Settings). It replaced `tauri-plugin-autostart` and then a LaunchAgent of DevSpace's own, which both showed as a plain "DevSpace" background item. DevSpace now opens with its window at login, rather than hidden in the menu bar.
- Schedules stay plain background items: macOS ignores `AssociatedBundleIdentifiers` for an executable without a Team ID (its log says so), so only Developer ID signing gives them DevSpace's name and icon. Accepted for now; the tag is in place for when it's signed.
- Checked in the installed app: the review UI shows inside the app (the open question from Phase 5); **Run now** on Morning Pickup ran through launchd and the installed binary; a success notification came from DevSpace with its icon and opened the run.
- macOS's app registry had kept the debug test bundle (with Tauri's stock icon), the build outputs and two `.dmg` mounts under the same identifier, so notifications showed Tauri's icon. They were unregistered (`lsregister -u`), the debug bundle deleted, and Notification Center restarted. When testing a fresh build, unregister the build output after copying it to Applications.

> **Status.** Phase 9 (with the per-ticket lock before it) was agreed with the user on 2026-11-03 and finished on 2026-11-04. Phase 10 was agreed on 2026-11-04, with the runner in DevSpace, and widened the same day, when Phases 11 (Evaluate) and 12 (Choosing the harness) were agreed. Phases 13–15 are still a draft: proposals, not agreed. Go through them with the user, and change or drop them, before building any of them.

In short: **watch** agents (Phase 9), **build** them from parts (Phase 10), **prove** which version is best (Phase 11), **choose** what runs them (Phase 12), **link** them into pipelines (Phase 13), run them **in parallel** (Phase 14), and let an orchestrator **spawn** the runs it needs (Phase 15).

### Before Phase 9: a per-ticket lock in the agents

`agent-pickup.sh` and `agent-review.sh` both `git worktree remove --force` a ticket's worktree before starting, so a second run on the same ticket (a Re-review in the review UI while DevSpace or a terminal reviews the same PR) deletes the first one's worktree while its agent works in it. Two pickups with no tickets named, for the same client, can also pick the same ticket.

- [ ] In the Agents repo, under its own `CLAUDE.md`: a per-ticket lock (an atomic `mkdir` lock holding the pid, released on exit, a stale one taken over) in both scripts, and a per-client lock for pickups with no tickets named; a second run fails at once with a one-line message instead of touching the worktree

This has to live in the tools, not DevSpace, because runs from a terminal or the review UI never pass through DevSpace.

### Phase 9: Watching agents

A live, replayable view of an agent run: who handed what to whom, how many tokens moved each way, what each agent's context was made of, what it cost and what it was refused. It answers three questions at a glance:

- Is the orchestrator passing the right context to each sub-agent, and are sub-agents compressing what they send back?
- Which agents are active right now, and which are blocked on a human?
- For any past run, what happened, in order, and what did each agent know when it acted?

The viewer design comes from the handover `~/Documents/Agent graph viewer build handover.md` (2026-11-03). Its graph, inspector, playhead and live/replay design are adopted below. Its data layer (instrumenting the agent with OpenTelemetry, a Node collector, SQLite and Server-Sent Events) is not: the agents are Bash scripts running Claude Code headless (`claude -p`), so their prompt assembly can't be hooked, and Claude Code already writes a complete event log while the agent runs.

**The data is already there,** for code-review: every session writes Claude Code's `stream-json` log (`logs/*.jsonl`), with:

- sub-agent spawns (`Agent` tool calls, with the task given), and every later line tagged with its sub-agent (`parent_tool_use_id`)
- token usage on every model call (input, cache read, cache creation, output)
- timestamps on most lines, tool calls and their results, refused permissions, rate-limit events
- a closing result with cost, turns, duration and `subagent_stats`

On 2026-11-04 there were 40 of them: 40 finished sessions costing $98.60 in all, 22 with sub-agents, 2 turned away by the rate limit. Runs are 80–380 lines long. (An earlier count of $235.98 over 55 sessions added up every result line, but a log repeats its session's running total in each one.) jira-pickup's older `logs/*.log` are not this: until 2026-11-04 `agent-pickup.sh` ran `claude -p` with the default text output, so they hold only the agent's final answer. It writes `stream-json` from then on.

**How the handover's concepts map onto the logs:**

| Handover   | From the logs                                                                                                                                                                                                                                 |
| ---------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Thread     | One ticket: the key in the log's file name (`…-DE-3215-pr3610-20261103-1504.jsonl`), `NOTICKET-<n>` for a PR with no ticket                                                                                                                   |
| Trace      | One session, i.e. one log file. A resumed session (Phase 13's gates) continues the thread, linked by `session_id`                                                                                                                             |
| Agent      | The main session, or a sub-agent: the lines whose `parent_tool_use_id` is the `Agent` call that spawned it                                                                                                                                    |
| Role       | The sub-agent's `subagent_type`. All 45 spawns so far are `general-purpose`, so roles only become meaningful once agents use named sub-agents (Phase 10); until then instances are labelled by the task's description and grouped as one role |
| Handoff    | Down: the `Agent` call's task. Up: the sub-agent's result returned to the parent                                                                                                                                                              |
| Model call | An assistant message with usage (counted once per message id)                                                                                                                                                                                 |
| Tool call  | A `tool_use` and its `tool_result`; refusals from `permission_denials`                                                                                                                                                                        |
| Human wait | None in headless runs today. Arrives with Phase 13's gates, drawn as the Human node                                                                                                                                                           |

**Context attribution is an estimate.** The logs give each model call's exact total context, not where it came from. The breakdown is estimated:

| Type    | What it covers                                  | Estimated from                             |
| ------- | ----------------------------------------------- | ------------------------------------------ |
| `sys`   | System prompt, skill, agent instructions, tools | The agent's first model call               |
| `task`  | The ticket or brief passed down                 | The prompt or `Agent` task                 |
| `data`  | Results handed back by sub-agents               | Sub-agent results                          |
| `tool`  | Raw tool output (reads, greps, test runs)       | Tool results                               |
| `human` | Review feedback and approvals (from Phase 13)   | The feedback passed into a resumed session |

Anything the estimate can't place is shown as unattributed, never hidden. Cached tokens still count as context and are marked as cached. A first check on 39 logs: estimating growth from the size of tool results and messages at 4 characters per token was off by a median 25%; at 2.5 characters per token, 8%, with 23 of 39 logs under 10%. That ratio was fitted to the same logs, so it's optimistic until checked on new runs.

Tasks:

- [x] **Gate first.** Parse logs (below) and add an ignored test, `agentlogs::tests::real_attribution`, that prints for each of the 10 most recent real runs only the estimate's error against the reported totals (no content). Go on if the median is within 10% and no run is worse than 25%. If not, show exact totals and growth only, without the breakdown, and say so in the view. **Passed on 2026-11-04** (see below)
- [x] Manifest field `agentLogs` (e.g. `"logs/*.jsonl"`) on a project, validated like `outputs` and never matching a `private` path
- [x] `src-tauri/src/agentlogs/`: parse a log leniently into a session (agents, spawns, handoffs, model calls, tool calls, refusals, rate-limit events, the result line); skip unknown lines and fields and keep `claude_code_version`. Parsed sessions are kept in memory and reparsed when the file's size or modification time changes; no new tables, and no snapshots, at 80–380 lines a run (add snapshots only if seeking gets slow)
- [x] Match logs to runs by the ticket key and time in the file name and the run's start and end. Logs from runs started outside DevSpace (terminal, review UI) are listed as sessions of the tool without a run
- [x] jira-pickup writes `stream-json` too, so its sessions can be watched: `agent-pickup.sh` in the Agents repo runs with `--output-format stream-json --verbose` into `logs/<…>.jsonl`, and writes the agent's final answer and any errors next to it as `.log` (so the Logs output still reads as before); `agentLogs: "logs/*.jsonl"` in its manifest
- [x] Mask secret values from the tool's dotenv `configFiles` in any log text sent to the UI, as run output is. Logs hold client code and ticket text: shown in the app, never sent anywhere, never deleted by DevSpace (their retention belongs to the tools)
- [x] **Graph** (the handover's spec), as a tab of the run page beside the terminal:
  - One node per role, not per instance ("Researcher ×3"), showing the role, instance count, status ("2/4 active", "4 done", "waiting 12s") and a stacked context gauge for its busiest instance. States: active, waiting on a human, done, and not spawned yet (dashed outline)
  - **Aggregated** / **Expanded** (one card per instance)
  - One edge per parent–child pair, drawn as two strands, tasks down and results up, with width by the square root of tokens carried; a packet sized by its tokens travels along the strand during a handoff (respecting `prefers-reduced-motion`)
  - Layout computed as a left-to-right tree (columns about 120 px apart, rows about 50 px, each parent centred on its children), curved edges that never cross a box, and the same drawing every time so nodes don't jump while scrubbing
- [x] **Timeline**, built alongside the graph, not after it: one lane per agent, tool calls and model calls as bars, refusals in red, waits shaded; it shares the selection and the playhead with the graph. Runs with one agent (4 of the last 6 reviews) open on the timeline, since their graph is a single node
- [x] **Inspector**: the orchestrator shows its context breakdown now and the roles it has spawned; a role shows every instance with its gauge, tokens held, tokens handed back and status; an edge shows every handoff along it, newest first, with direction, tokens and its text; a model call shows the breakdown at that moment. Each role and instance shows its compression ratio (context held ÷ tokens handed back) and its cost
- [x] **Live and replay** with one renderer, `render(t)`, and a playhead: `head` is the newest event, `play` the time drawn, and `follow` is on while live. Scrubbing, pausing or selecting turns `follow` off; playing past `head` turns it back on. The view loads the whole log, then tails it over a Tauri channel the way `stream_run` tails `output.log`; open tool calls draw as growing until they finish. Controls: play/pause, **Live** with a red dot while following, a scrubber whose end grows with `head`, and a chip per ticket to switch threads
- [x] Colour tokens in `src/styles/globals.css` for task, result and human strands and for the five context types (the handover uses purple, teal, pink, grey and coral), so components still use tokens only
- [x] **Spend** view: cost by project, client, ticket and week, and refused permissions grouped by tool across sessions
- [ ] Fixture logs in `src-tauri/tests/fixtures/`, written by hand with no client data: one with sub-agents, one with refusals and a rate-limit event, one cut off mid-run; tests for the parser, the role grouping, the log-to-run matching and the masking

Left out of the first pass until runs need them (no human waits yet, and most runs have one to four agents, though one of the 10 newest had ten): collapsing a lead's subtree into one node ("+9 agents · 3 active"), ELK layout for hierarchies deeper than three levels, 1×/2×/4× replay speeds, and skipping through waits.

Choices settled with the user (2026-11-03):

- Graph scope: the core graph plus the packets that travel along edges; team collapse, ELK, replay speeds and skip-waits wait.
- Graph and timeline are both built now, sharing the selection and the playhead.
- The estimate gate is a median error within 10% with no run worse than 25%, else exact totals only.
- Spend is part of Phase 9.

Decisions made while building it:

- The gate passed (2026-11-04). `src-tauri/src/agentlogs/` parses a log into its agents (sub-agents by `parent_tool_use_id`, each message's usage counted once although Claude Code repeats it on every content block), handoffs, model calls, refusals (reported as they happen and again in the result, kept once), rate-limit events and the result. Of 39 finished runs with more than one model call, the ratio was fitted on the 29 older ones, giving 2.2 characters per token (`CHARS_PER_TOKEN`), and judged on the 10 newest: median error 2.4%, worst run 6.7%. At the 2.5 first tried, the same 10 runs gave 7.4% and 11.7%.
- The breakdown gets a sixth part, `own`: the agent's own text and tool calls, which stay in its context and would otherwise be unattributed. Text passed into an agent before its first model call counts as its task; after that, as `data`. Earlier turns' thinking isn't counted.
- The fixtures are synthetic logs in `src-tauri/tests/fixtures/agentlogs/` (one agent, sub-agents, refusals with a rate-limit warning, and a log cut off mid-line).
- `agentLogs` is one glob, like `worktrees`, listed with the Outputs tab's walker, so `private` folders are never entered; symlinked logs are refused. code-review's manifest sets `logs/*.jsonl` (its `logs/.claude-settings-*.json` don't match). `agentlogs::sessions::AgentLogs` caches each parsed log by path until its size or modification time changes: 40 real logs list in about 0.5 s, then in 1 ms from the cache.
- A session belongs to the run that was going when its first timestamp was written (Claude Code's timestamps and the run's `started_at`/`ended_at` have the same format, so they compare as text). When several runs were going, the newest whose inputs or command name the log's ticket or `pr<n>` wins, else the newest. A run that was lost has an end time, so it can't claim later sessions. One run can have several sessions (a pickup with `MAX` above 1).
- A log keeps its session's running cost and turns in every result line, so only the last one counts.
- `list_agent_sessions(projectId, runId)` returns each session's summary (ticket, times, run, cost, turns, agents, model calls, peak context, refusals, rate-limited), never log text; the text, masked, comes with the view.
- Sessions are listed on the **Runs** page, under **Agent sessions** (`/runs?view=sessions`): every project's sessions together, newest first, whether DevSpace started them or not, with a ticket filter, a project filter and the total cost (filters in the URL). A first version put them in a Sessions tab on each tool's page; the user found that the wrong place (2026-11-04), since what ran belongs in Runs. Runs that wrote sessions show their agents and cost in the runs list (`3 agents · $2.31`), and a run's page has a line per session with **View agents**. A session without its result whose log was written in the last 10 minutes shows as Running, an older one as Cut off. Lists poll every 5 s while a session is going, and a run's page also while the run is.
- The agent view is a page per session, `/runs/sessions/<project>/<log path>`, opened from **Agent sessions** and from **View agents** on a run's page, rather than a tab beside the terminal: most sessions (code-review's from its review UI) have no run. `agent_session(projectId, id)` opens a log only if the project's `agentLogs` lists it, and masks every text it sends (tasks, results, what a tool was called on) with the login-shell environment's and the project's dotenv secrets, as run output is. Checked on the real logs by `agentlogs::view::tests::real_views_never_expose_secrets` (ignored): 40 code-review views, about 38 KB each, built in 0.56 s with none of the 6 secret values left.
- Tasks and results are kept up to 20 KB each, and a tool call's input as a one-line summary of up to 160 characters (the file, command or pattern). Background sub-agents (`run_in_background`, which code-review's reviews use) hand their result back in a `task_notification` line, not a tool result; its text is the result, timed at the latest timestamp before it, since system lines have none.
- Live sessions are re-read every 2 s (the log is re-parsed only when it changed) instead of tailed over a Tauri channel: at 80–1,400 lines a log, a whole re-read is cheap, and it needs no new streaming code. Revisit if a log gets slow to re-read.
- Replays play the whole session in about a minute (and never slower than real time), with the speed shown, since 1×/2×/4× speeds were left out and a 40-minute session at 1× isn't usable. The graph starts on **Each agent** when a session has 8 agents or fewer, since every spawn so far is `general-purpose` and **By role** would draw them as one box. Tool calls are bars on each agent's life band, model calls short ticks above them (the log has one time per call), and the moments a task is given and a result handed back are dots in the strands' colours. Hovering a tool bar shows its tool, duration and what it ran on, through one label per lane rather than a tooltip per bar (with 650 bars, per-bar tooltips made each redraw four times slower). The inspector lists an agent's tool calls up to the playhead, newest first. Both came from the user finding tool calls hard to see in the first version (2026-11-04). The timeline also zooms, at the user's request: drag across the lanes to zoom into that stretch (a click still moves the playhead), ⌘-scroll or pinch to zoom around the pointer, scroll sideways to move along, and Zoom in, Zoom out and Fit buttons. It zooms to 2 s at the closest, marks outside the stretch are clipped, and the axis shows tenths of a second below 20 s. Zooming is the timeline's own; the graph and the playhead are unchanged by it.
- **Spend** is a third tab on the Runs page (`/runs?view=spend`), beside Runs and Agent sessions: tiles for what was spent, sessions, cost per session and this week; spend per week as bars (Monday weeks, empty weeks as zero, a tooltip per week); and tables by project, by repository, by ticket (top 10, each linking to its sessions) and refused tool calls by tool. Period (4 weeks, 12 weeks, all time) and project filters live in the URL. Sessions without a reported cost (still going or cut off) count as sessions but add nothing.
- Spend groups by **repository**, not client: logs are named `<owner>__<repo>-<KEY>-…`, so the repository comes from the name (all 40 real sessions have one), while a client name is known only for sessions DevSpace started, and reading it from the clients' `.env` files would mean opening files that hold tokens for a label.
- Cost per agent: the log reports only the session's total, so each agent's share is that total in proportion to what its model calls would cost at their model's prices (`agentlogs::prices`, from the Claude API reference cached on 2026-10-06; a model not listed gets the usual ratios). Only the ratios matter, and the shares add up to the reported total. Every call in the real logs so far is Claude Opus 5.5 ($4 input, $5 cache write, $0.20 cache read, $20 output per million tokens). The inspector shows it as an approximate cost for an agent and for each instance of a role.

- Checked against "done when" (2026-11-04): the gate passed; the 40 real code-review sessions all appear in Spend ($98.60); the largest real session (6 agents, 175 model calls, 325 tool calls) is drawn from a 227 KB view, and a synthetic one twice its size redraws in a median 9.4 ms per playhead position (worst 38 ms) in jsdom, slower than the app's own view, with the graph's boxes unchanged while scrubbing (`SessionPage.perf.test.tsx`). The user followed a real running review live in the dev build and confirmed it works (2026-11-04). **Phase 9 is done.**

**Done when:** the attribution gate is passed (or the breakdown is dropped and the view says why); a code-review run that spawned sub-agents replays with its orchestrator, its helpers, the tokens on each edge and its cost; a running review can be followed live; seeking on the longest real log is instant and nothing moves while scrubbing; and every existing log appears in Spend.

### Phase 10: A shared agent runner and the Agent tab

Each existing agent is about 370 lines of Bash, most of it the same guardrails written twice: fetching the ticket or PR so the agent never sees a token, the worktree, the sandbox settings with `denyRead` on `env`, `clients/*.env`, `accounts/` and `settings.json`, no MCP, no wakeup or cron tools, max turns, and the attribution check. A new agent today means copying one and cutting it down without breaking a guardrail.

- [x] **The runner is part of DevSpace** (`src-tauri/src/agents/`, in Rust, with tests), run like every other run: detached, by the DevSpace binary's runner mode, so quitting the app never stops an agent. For each run it carries every guardrail above, none of them optional: it reads the ticket or PR (and the ticket's images) from Jira and GitHub itself, so the agent never sees a token; makes the worktree; writes the sandbox settings (`denyRead` on the tools' `env`, `clients/*.env`, `accounts/` and `settings.json`, writes only to the worktree, no unsandboxed commands); runs `claude -p` with no MCP, no wakeup or cron tools, the agent's tools and its max turns, logging `stream-json` into the run's folder; takes the per-ticket lock; and checks the outputs for Claude/AI mentions. Runner agents never push, open PRs or write to Jira or GitHub
- [x] An agent is a folder, `agents/<id>/` in this repo (committed, like `manifests/`): `agent.json` (workspace: none, read-only worktree or ticket worktree; context to fetch: ticket and images, PR and threads, dropped-in files; permission preset and extra tools; model, Claude account, max turns; outputs and their fields), `SKILL.md`, and named helpers as agent files. Clients and their Jira and repository settings come from jira-pickup's `clients/*.env`, read by the runner only
- [x] One agent written by hand on the runner first: bug triage, a read-only report per ticket with `size` and `cause` fields (written and run; tuning it moved to Phase 11, as its first comparison)
- [ ] Sub-agents are named plugin agents (e.g. `spec-reviewer`, `quality-reviewer`), never `general-purpose`, so the Agent view groups them by role. Optionally, as its own change in the Agents repo, code-review's two sub-agents become named agents the same way. Runner agents can now insist on it with **Only named sub-agents** (2026-11-05, below); it's off by default, and on for none yet
- [x] DevSpace lists runner agents as tools of a built-in **Agents** project, so Run, Runs, Schedules, Outputs, the agent view, Spend and notifications work for them as for any tool
- [x] **New agent** on the Tools page: blank, read-only report, or works on a ticket
- [x] **Agent tab** for runner agents only (never jira-pickup or code-review): the `agent.json` form, the skill in the CodeMirror editor, extra skills, helpers, and the guardrails shown padlocked; a diff before saving over existing files; an `agent.json` the form can't represent shows "Edited outside DevSpace" with **Open** and **Show in Finder** instead of overwriting it
- [x] **Helpers become sub-agents** (2026-11-04, at the user's request): "sub-agent" everywhere in the UI, and the folder `helpers/<name>.md` becomes `subagents/<name>.md` (no agent has any yet, so nothing moves)
- [x] **Connectors**: DevSpace's own **read-only** Jira, GitHub and Figma reads, as tools the agent calls during a run. The runner starts a small connector server for the run (the DevSpace binary in a connector mode, given to Claude Code as its only MCP server), which reads the tokens from the client's `.env` for each request and offers only the reads ticked on the agent: Jira (an issue, a search, comments, attachments), GitHub (a PR and its threads, files, issues, code search), Figma (a file, a frame, a frame as an image). There is no write call to make; the agent sees results, never a token; each call is a tool call in the Agent view. Figma needs a `FIGMA_TOKEN` in the client's `.env`, masked like every secret. Third-party MCP servers (Atlassian's, GitHub's, Figma's) are not used: they hold the token, can write and run outside the sandbox
- [x] **Connector rework** (agreed with the user 2026-11-04, replacing the TODO): connectors become a library on the Agents page beside Tools and Plugins. Each connector (Jira, GitHub, Figma, then Confluence, Slack and a read-only database) has a page: what it reads, which clients have its login set up (set or missing, never the values) with a link to their settings, a **Test** per client that makes one harmless read, and which agents use it. An agent chooses per read **Off**, **Before** (DevSpace fetches it before the agent starts, from what the ticket links: linked issues, text attachments, PRs, Figma frames, Confluence pages, Slack threads) or **During** (the agent calls it, as now), under a **Connectors** item in its Agent tab, out of Settings. Reads fetched before the run land beside the ticket and are listed in the run's skill. `agent.json` keeps reading the old list form (all During)
- [x] **New connectors**, read-only like the rest, each its own change: **Confluence** (done 2026-11-04: a page's text with its space, parents and version, and search by words or CQL, with the Atlassian login Jira uses at `CONFLUENCE_URL` or `JIRA_URL` + `/wiki`; Before fetches pages the ticket links, only on the client's own site, since a page id means nothing on another; its Test reads the signed-in user), **Slack** (done 2026-11-04: a thread by its link, and a channel's recent messages, oldest first, by name, id or link, with people's names and plain links; a `SLACK_TOKEN` with read scopes only, and the connector only ever calls `auth.test`, `conversations.replies`, `conversations.history`, `conversations.list` and `users.info`, so it can't post even with a broader token; Before fetches threads the ticket links; its Test reads the workspace and user), and a **database** (done 2026-11-04: Postgres through `psql`, found on the PATH or where Homebrew's `libpq` and Postgres.app put it; `DATABASE_URL` for a read-only user, its parts passed to `psql` in `PG*` variables, never argv; every query runs with `default_transaction_read_only=on` and a 15-second timeout, is checked to be one statement starting `SELECT`, `WITH`, `EXPLAIN`, `SHOW`, `TABLE` or `VALUES`, and returns at most 500 rows as CSV; a Schema read lists tables and columns; During only; `DATABASE_URL` and `*_DSN` now count as secret keys, and the URL's password is masked on its own too; its Test shows the user, database and that the session is read-only)
- [x] **Custom tools**: a shared library of scripts beside the agents (`agents/tools/`, any language), each with a description and usage in its leading comments; each agent ticks the ones it uses, and a run allows each by its exact path (never a broader `Bash` rule) and lists it in the skill. They run inside the sandbox: no secrets, writes only to the worktree, network only to the agent's listed domains
- [x] **Run inputs** (replacing prep steps, 2026-11-04): an agent declares inputs in `agent.json` (text, long text, a choice or a file; required or optional, with a default), asked next to client and ticket wherever it's run, saved with the run, and given to the agent as `inputs.json`. The canvas shows them on the left with the ticket
- [x] **Plugins**: a library of Claude Code plugins (skills, sub-agents, commands), added from a GitHub repo or a marketplace, pinned to one commit and kept in DevSpace's data folder, with their contents listed. Each agent ticks the plugins (or single skills) it uses. The runner loads skills, sub-agents and commands only; a plugin's hooks and MCP servers are listed as "not loaded", padlocked. An update shows a diff before DevSpace takes the new commit. Pins live in a file beside the agents, so a teammate gets the same versions. Skills that need what the guardrails refuse (a GitHub login, watching CI, wake-ups) are listed with that warning, which is why skills are ticked one by one. The first three, all MIT, all Claude Code marketplaces:
  - Matt Pocock's skills, `mattpocock/skills`
  - pstack, `michael-denyer/pstack-claude` (the Claude Code port of Lauren Tan's pstack): about 65 skills and 4 sub-agents. Its one Claude Code hook (SessionStart) only adds the `poteto-mode` routing text, so without hooks an agent gets that by invoking `pstack:poteto-mode` from its skill. `babysit`, `fix-ci`, `get-pr-comments` and `swarm` need the GitHub CLI or wake-ups and will be refused
  - Addy Osmani's skills, `addyosmani/agent-skills`: 24 skills, 4 sub-agents and commands; its plugin declares no hooks or MCP servers
- [x] **Agent canvas**: the Agent tab's overview, drawn from the agent's own files (no format of its own, so the form, the files and the canvas never disagree). Left, what goes in (ticket, images, PR, run inputs, connectors); middle, the agent (skill, model, turns) with its sub-agents as their own boxes, each with its tools, and its tools, skills and plugins attached; right, what comes out (the report and its fields, commits). The guardrails are a padlocked frame around what runs in the sandbox. Clicking a box opens the existing editor in a side panel; wiring edits the files (dragging a tool onto a sub-agent gives it that tool). After a run, it shows which tools were called and which were refused. `@xyflow/react`, bundled, drawn like the Agent view's graph
- [x] Canvas after a run: which tools each box called and which were refused, from the agent's latest session
- [x] **Try it**: pick a client and ticket, **Save and run**, and land on the Agent view; each refused permission has **Allow** (adds it to the extra tools), except reads of secret files, which stay padlocked

**Done when:** a second agent is created from **New agent** and set up on the canvas, using a connector and a plugin, and tried on a real ticket, without writing any Bash.

Choices settled with the user (2026-11-04):

- The first agent on the runner is **bug triage**: read-only, a report per ticket with `size` and `cause` fields.
- DevSpace may create and edit **runner agents' own files only** (`agent.json`, `SKILL.md`, helper files and their test tickets), showing a diff before saving. It never edits the runner itself (`run.sh` and the guardrails), jira-pickup or code-review. This narrows AGENTS.md's "never change how a wrapped tool behaves" rule for runner agents, and AGENTS.md says so once Phase 10 is agreed.
- The first pass includes all four parts: **New agent** and the **Agent tab**, **Try it** with **Allow**, **Compare** attempts, and **Test tickets**. (Widened later the same day, below: Compare and Test tickets moved to Phase 11, Evaluate.)
- code-review's two helpers become **named agents** (e.g. `spec-reviewer`, `quality-reviewer`) as their own change in the Agents repo, under its `CLAUDE.md`, with the review itself unchanged.
- The runner lives **in DevSpace**, not the Agents repo. That changes three of AGENTS.md's rules, for runner agents only, once Phase 10 is agreed: DevSpace's runner reads tickets, PRs and images from Jira and GitHub (reading only; the app's window still makes no network calls); it creates worktrees of client repos for runner agents (agents may commit locally on their own branch in a ticket worktree, never push); and it reads the Jira token from the client's `.env` for the request alone, never logging, storing or showing it, never passing it to the agent. Tokens still never reach the frontend.

Decisions made while building it:

- The runner is the DevSpace binary in agent mode, `DevSpace __agent <id> --manifest <path> --client <name> [--target <KEY>]` (`src-tauri/src/agents/run.rs`), and each agent is a tool whose command is that. So an agent run is an ordinary run, started detached by the run runner: Runs, Stop, schedules, notifications and output masking work unchanged, and its terminal shows the steps and each tool call as it happens.
- The Agents project is a manifest, `manifests/agents.devspace.json`, with a new field `agents: "*/agent.json"` (root `../agents`): loading it adds a tool per agent, named after its folder. Its `clients` are jira-pickup's `clients/*.env`; its `configFiles` (jira-pickup's and code-review's `.env` files) give both the output masking and the sandbox's deny list, which adds each tool folder's `env`, `settings.json` and `accounts/`. Reports go to `agents/<id>/out/reports/` (an output), sessions to `agents/<id>/out/logs/*.jsonl` (`agentLogs`), and `out/` is git-ignored as client data. Worktrees go to `worktrees/<agent>/` in DevSpace's data folder. The watcher rescans when an `agent.json` changes.
- Each run: the ticket from Jira's REST API v2 and its images up to 10 MB, through curl with the login on stdin (never in argv); `gh repo view` for the repository and its default branch; a fresh worktree (detached for read-only agents, whose Edit and Write in it are denied; `-B agent/<id>/<KEY>` for ticket agents); the skill and helpers as a one-off plugin, `devspace-agent:<id>`, invoked with `ticket=`, `images=`, `report=` and `fields=` arguments; Claude Code with the settings and flags code-review uses (sandbox with no way around it, no MCP, no web or timers, max turns, `stream-json`); a lock per agent and ticket (exit 75 when held); an earlier report kept as `.roundN.md`; then the report's fields and any Claude/AI mentions are reported. `DRY_RUN` prepares everything but doesn't start the agent. Tested end to end with stand-ins for gh, curl and claude against a real git repository (`agents::run::tests`).
- A runner agent's run page has **Output** and **Report** tabs, and opens on the report once there is one (unless a tab was picked). The runner hands agent mode the run's folder (`DEVSPACE_RUN_DIR`, only for `__agent` commands), and agent mode copies the report there as `report.md` (mode 600, only into a folder holding the run's `output.log`), so each run shows the report it wrote even after a later run on the ticket replaces the file in `out/reports/`. `run_report` reads it (2 MB at most, never through a symlink); it's deleted with the run's history. Outputs still lists every report and its rounds.
- The Agent tab (`src/features/agent-editor/`, `agents::edit`) edits only `agent.json`, `SKILL.md`, `helpers/<name>.md` (named helper agents, copied into the run's plugin as agents) and `skills/<name>.md` (extra skills, copied in as skills), never through a symlink, each saved against the version it was opened at (a changed file is a conflict) and written through a temp file. Every change is checked before any is written. The form writes `agent.json` with the main settings always and the optional ones only when set, arrays and objects inline, so Bug triage's file round-trips unchanged and a small edit is a small diff. Review and save shows a unified diff of every file first. "Edited outside DevSpace" means an `agent.json` that doesn't parse as an agent (e.g. an unknown field); the form then offers Open and Show in Finder, and the skill and helpers can still be edited. The guardrails are listed from the runner's own constants (tools, never-allowed tools, the deny list), so they can't drift from what runs.
- New agent makes `agents/<id>/` with `agent.json` and a `SKILL.md` to fill in, from three templates (read-only report, works on a ticket, blank), only in a project whose `agents` is `*/agent.json`, then opens its Agent tab. Saving `agent.json` or creating an agent rescans at once, so the tool list follows without waiting for the watcher.
- Runner agents have their own **Agents** item in the sidebar (2026-11-04, at the user's request) and leave the Tools page: `/agents` lists them, with New agent, and an agent's page is `/agents/<project>/<id>` (the tool page with the Agent tab; `/tools/<project>/<id>` links from runs, schedules and the menu bar redirect there). An agent whose `agent.json` doesn't parse, or that has no `SKILL.md`, no longer makes the whole project unusable: it's an `agentProblems` entry on the project, listed on the Agents page with its problem, and opens to its files so it can be fixed.
- Not yet: PRs as a target (runner agents name a ticket for now). The GitHub connector gives an agent a PR and its threads to read.

Widened with the user on 2026-11-04, after the Agent tab and New agent landed:

- **The aim, as agreed with the user:** an agent studio where agents are assembled from parts rather than programmed, with safety built in, so the best version of each agent can be proven and then used for clients, and later shared with the team. Parts: what an agent knows (ticket, design, PR), what it can do (tools, scripts, connectors), how it thinks (skills, its own or from plugins), who it delegates to (sub-agents) and what runs it (the harness). Easy to set up, with the option to go deep: templates and the canvas, the form, and the raw files all edit the same files, and nothing done deep is lost going back to the canvas.
- Phase 10 grows to cover the parts (sub-agents, connectors, custom tools, plugins, the canvas, Try it; prep steps were later swapped for run inputs). Compare and Test tickets become Phase 11, **Evaluate**; choosing the harness is Phase 12, after Evaluate, because "is pi better for this agent?" is a question Evaluate answers. Pipelines, parallel runs and orchestrators move to Phases 13–15, still drafts.
- Prep steps dropped (2026-11-04, with the user): user scripts run before the agent with the client's `.env` mostly duplicated connectors, which read Jira, GitHub and Figma without a script of the user's ever holding a token, and the ticket fetch is already the built-in one. In their place: **run inputs**, context only the user has (notes, a choice, a dropped file), and in the connector rework, a read can be marked to run before the start, so "always fetch the linked issues" needs no script. Services other than Jira, GitHub and Figma (Sentry, a database, Confluence) become new connectors in that rework, not prep scripts. So an agent's context comes from three places: fetched before the run (the ticket, images, up-front connector reads), from the user before the run (inputs), and explored during it (connectors and tools).
- Run inputs as built (2026-11-04): each input (`name`, `label`, `kind`: `text`, `longText`, `choice`, `file`; `options`, `required`, `default`, `description`) becomes one of the agent's run params, `in_<name>`, passed to agent mode as `--input <name>=<value>`; so the Run tab, schedules and the menu bar get them with no extra work, and a schedule keeps its own answers like any tool's inputs (rather than "defaults only", as first planned). The Agent tab has an **Inputs** item of its own beside Tools and Plugins, and the canvas always shows them on the left, with a dashed Inputs box when there are none yet, so they're easy to find (moved out of Settings at the user's request; the name follows the label until edited); Try it shows each as a field (long text as a box, a file with Choose…, a native picker). The runner checks them (unknown names, required ones, choices), writes `out/inputs/<run>/inputs.json` (mode 600) and passes it to the skill as `inputs=`. A file is copied in beside it, at most 10 MB, never through a symbolic link, and refused when it looks like a login or key: on the deny list, in a hidden folder of the home folder (`~/.ssh`, `~/.aws`…), in a login folder anywhere (`.ssh`, `.config`, `accounts`…), a dotenv file, or a key file (`.pem`, `.key`, `.p12`…). An agent whose inputs don't check out (bad or reserved names, a choice with no options or a default outside them) is listed with the problem.
- The connector rework as built (2026-11-04): `agent.json`'s `connectors` is now a map of read to `before` or `during` (`{ "jiraIssue": "before", "githubPr": "during" }`); the old list still reads, as During. A read can be Before only if it can come from the ticket (Jira issues: the ticket's links, parent and subtasks; Jira attachments: its text attachments; GitHub pull requests: links to the client's repository; Figma frames and frame images: Figma links with a `node-id`), and only when the agent fetches a ticket; otherwise the agent is listed with the problem. Before reads run in the runner straight after the ticket, through the same read-only code as the connector server (`Connectors::fetch_before`), up to 8 of each, with secrets masked, into `out/tickets/<KEY>-context/` (mode 600, cleared each run); a read that fails is noted in the output and the run goes on; the run's skill gets a "Fetched before the run" list. Only During reads are given to the agent as `mcp__devspace__…` tools. The Agents page lists Jira, GitHub and Figma (`agents::connectors`); each has a page with its reads (Before or during, During only), each client's login as set or missing with the setting names, a **Test** per client (Jira's `myself`, `gh` reading the client's repository, Figma's `me`) and the agents using it with how many reads before and during. The Agent tab has a **Connectors** item with Off / Before / During per read (Before greyed out with the reason when it can't apply), replacing the checkboxes in Settings; the canvas marks Before reads. Bug triage's `agent.json` moved to the map form.
- Guardrail changes, for runner agents only: "no MCP" becomes "only DevSpace's own read-only connectors"; the runner may read from Figma as well as Jira and GitHub; DevSpace may download plugins from GitHub (pinned, shown before use), and third-party skill text may enter agent runs, loaded without hooks or MCP servers. Everything else stands: the agent never holds a token, nothing writes to Jira, GitHub or Figma, and client data stays on this laptop.
- Ready for sharing later: an agent's files carry no personal paths, accounts or tokens (those stay in Settings and the clients' `.env`), plugin pins sit beside the agents, and agents can later move to a git repo of their own. Evaluation results are client data and stay local; what's shared later is scores, not reports.
- Connectors as built (2026-11-04): `agent.json` lists the ticked reads in `connectors` (`jiraIssue`, `jiraSearch`, `jiraAttachment`, `githubPr`, `githubIssue`, `githubFile`, `githubSearch`, `figmaFile`, `figmaNode`, `figmaImage`), and the form shows them as checkboxes by service. The runner checks the client has what they read with (Jira's login, `FIGMA_TOKEN`, a `REPO_DIR` for GitHub) before starting, writes an MCP config naming only `DevSpace __connector` (`agents::connect`, JSON-RPC over stdio, with PATH and HOME, never a token), passes it with `--strict-mcp-config`, and allows only `mcp__devspace__<read>`. The connector loads the client's settings itself: Jira through curl with the login on stdin (attachments only from the client's `JIRA_URL`), GitHub through `gh api -X GET` inside the client's repository (`repo:`/`org:`/`user:` stripped from searches, paths and refs checked), Figma through curl with the token on stdin (rendered images downloaded without it). Results are trimmed, capped at 80 KB of text or a 5 MB image, and the client's secret values masked. Checked with stand-ins and through the real binary's handshake; not yet in a real run, which will show whether Claude Code's sandbox leaves the connector able to read the client's `.env` (it should: the sandbox wraps Bash, not MCP servers).
- Plugins as built (2026-11-04): the library is `agents/plugins.json` (name, GitHub repository, folder, full commit; committed, so teammates share versions), and each pinned commit is unpacked from a bare clone (`plugins/.repos/`) into `plugins/<name>/<commit>/` in DevSpace's data folder with `git archive`. Add plugin reads a repository's `marketplace.json` (plugins in its own folders, or a GitHub source naming the same repository) or a root `plugin.json`; plugins elsewhere are listed but can't be added. Skills are folders holding a `SKILL.md` in `skills/` and `plugin.json`'s `skills` (skill folders or folders of them, as Matt Pocock's lists); sub-agents and commands are `.md` files in `agents/`, `commands/` and the manifest's paths. Hooks, MCP and LSP servers and output styles are listed as never loaded. An agent's `plugins` names each plugin with an optional `only` list (`skills/tdd`, `agents/reviewer`); without it, everything, including what later versions add. Each run builds `.plugins-<pid>/<name>/` with only those parts and a `plugin.json` of name, version and description, never following symbolic links, and passes it with `--plugin-dir`; a plugin missing from the library or not downloaded stops the run before it starts. Warnings on skills (the GitHub CLI, pushing, timers, the web, MCP, asking questions) are guesses from their text. Check for updates shows the commits and diff in the plugin's folder before moving the pin. Tested against a local repository standing in for GitHub, and against the three real plugins in a temporary store (`plugins::tests::real_plugins`, ignored): Matt Pocock's 27 skills; pstack's 67 skills and 4 sub-agents, its SessionStart hook never loaded; Addy Osmani's 25 skills, 4 sub-agents and 9 commands. Not yet used by a real agent run.
- Repositories of plain skills (2026-11-05, at the user's request, for `cloudflare/security-audit-skill`): a repository with no `marketplace.json` or `plugin.json` but folders holding a `SKILL.md` (what the Skills CLI, `npx skills add`, installs from) is offered as one plugin named after the repository, pinned and downloaded like any other. DevSpace doesn't run the Skills CLI: it downloads and runs an npm package, isn't pinned, and writes into `~/.claude/skills`. In such a repository (`path` `.` and no `.claude-plugin/` folder), skills are found more widely than in a plugin: a `SKILL.md` at the top makes the repository one skill (named by its `name:`); otherwise any folder up to three deep, outside `node_modules` and hidden folders other than `.claude` and `.agents`, not inside another skill, the first of each name winning with `skills/` first. Each skill's whole folder is copied into the run, so its reference files and scripts come along. Checked with `real_plugins`: the Cloudflare repository gives one skill, `security-audit`, and the other three plugins list as before. Its validators are Node scripts, which only agents that edit may run (`node` is in the edit tools, not the read-only ones).
- Sub-agents known before a run (2026-11-05, agreed with the user): a skill like Cloudflare's names the agents it starts only in its text ("Launch several `research` agents"), so the plugin library spots them: a backticked name before "agent(s)" or "sub-agent(s)", or a `subagent_type`, in a skill's SKILL.md and the Markdown beside it, with what the text says each is for when it defines it. Each is marked as Claude Code's own (general-purpose, Explore…), the plugin's own sub-agent, or one nothing defines yet; a few words that come before "agent" without naming a role (parent, main…) are skipped. It's a guess like the warnings: on the real plugins it finds `research` and `general` in Cloudflare's skill, and pstack's own sub-agents and built-ins in pstack. The Agent tab's Plugins lists the ones the ticked items start that the agent doesn't name yet, with **Add n sub-agents**, which writes `subagents/<role>.md` (described as the skill describes it, every tool until `tools:` narrows it) as unsaved files. **Only named sub-agents** in Settings (`onlyNamedSubagents`) then refuses Claude Code's own sub-agents, so a run can hand work only to sub-agents shown on the canvas. Tried against Claude Code 2.1.311 first: an allow list can't narrow the Agent tool (starting a sub-agent never asks for permission), but a deny rule `Agent(<name>)` holds, so the runner denies each built-in by name (`BUILTIN_AGENTS`, the list 2.1.311's `init` event gives). A newer Claude Code may add more, so a run says which agents it offers that are neither named nor on that list. A refused sub-agent comes back as an error result, not a permission denial, so the runner and the Agent view read it from the result's text; it's kept in `refusals.json` and offered under Refused as `Agent(<name>)`, which Allow adds to extra tools and the runner then doesn't deny. Not yet tried on a real agent run.
- Deleting an agent (2026-11-05, at the user's request): Delete… at the foot of the Agent tab's Settings moves `agents/<id>/` to the Trash through `NSFileManager` (`trash.rs`), so Finder's Put Back undoes it, with its git-ignored `out/` (reports, logs, inputs) inside. Its schedules are removed first (LaunchAgents unloaded), so nothing fires for a missing agent, and its runs stay in history. It's refused while a run of it is queued or going, and only for a real folder inside the project that the `agents` glob matches. Its worktrees in DevSpace's data folder are left as they are.
- A fourth New agent template, **Reviews the repository** (2026-11-05, at the user's request, after Security Auditor was made from Read-only report and so asked for a ticket): a read-only worktree of the default branch with no ticket or images, and a skill that maps the repository and reports findings with file and line. Read-only report stays the default and stays per ticket.
- Try it as built (2026-11-04): a bar at the top of the Agent tab with the client (the project's clients) and, for agents that fetch a ticket, the ticket, remembered per agent in the browser's storage. With nothing unsaved it says **Run**; with changes it says **Save and run**, which still opens the diff (its button then reads Save and run), saves, and starts the run. It lands on the run's page, where the live output and the agent session are, rather than the session view, which only exists once Claude Code has started. The runner keeps each refused call (`{tool, input}` from the result's `permission_denials`) as `refusals.json` in the run's folder (mode 600, only into a folder holding `output.log`), and a finished agent run's page gets a **Refused** tab. `agents::allow` offers a rule per program a refused shell command ran (`Bash(wc:*)`, `Bash(git ls-files:*)`, skipping `cd` and what's already allowed; interpreters like `python3` carry a caution), or the tool's name; it padlocks secret reads (the deny list), other reads and writes outside the worktree, edits by a read-only agent, the web and timers, other MCP servers, unticked connector reads, and programs that delete, escalate or reach the network (`rm`, `sudo`, `curl`, `ssh`, `git push`…). Allow adds the rule to the agent's extra tools against `agent.json` as it is on disk (a version check, so an open edit in the Agent tab becomes a conflict there). The runner's own deny rules still win, so an allowed `Read` of a secret file stays refused.
- The canvas as built (2026-11-04): the Agent tab now opens on **Canvas** (`canvas.ts` lays it out, `AgentCanvas.tsx` draws it). It's drawn like the Agent view's graph, in HTML and SVG, not with `@xyflow/react`: every box's place follows from the agent's files, so there are no positions to drag or store, and the library would only add weight (Phase 13's pipeline canvas may still want it). Left: ticket, images, each service's connector reads, the repository; middle, inside a dashed, padlocked Guardrails frame: the agent (model, effort, turns), its skill, sub-agents (with their `tools:`), extra skills, plugins (everything, or n of m) and its tools; right: the report (its fields) and, for ticket agents, commits. Clicking a box opens its editor (Settings, the file, Plugins, Guardrails) in a panel under the canvas rather than beside it, since the page's 1200 px leaves no room for both side by side. Dragging a tool from the Tools box onto a sub-agent adds it to that sub-agent's `tools:` as an unsaved change; one with no `tools:` already has every tool, so it's left alone.
- The canvas after a run as built (2026-11-04): `agent_last_run` finds the agent's newest session among the project's agent logs (`<agent>/out/logs/`) and returns only counts by part (`agents::lastrun`): base tools, connector reads (`mcp:`), custom tools (a Bash command running `…/tools/<file>`), skills and sub-agents (by their roles), each with how many calls were refused; never the log's text. Above the canvas, a **Show the last run** switch and a line with when it ran, cost, turns and refusals, with links to the run and its Agent view. On the boxes it applies to (connectors, Tools, custom tools, sub-agents, extra skills, plugins), a count, `unused` (dimmed) or refusals in red. Reads fetched Before aren't in the session log, so they aren't counted there; the run's output says how many were fetched.
- Custom tools as built (2026-11-04), first per agent, then (at the user's request, the same day) as a shared library, since tools should serve several agents: scripts in `agents/tools/<name>.<ext>` (`sh`, `bash`, `zsh`, `js`, `mjs`, `cjs`, `py`, `rb`, `pl`), listed on the Agents page beside the agents and plugins, each with its own page (`/agents/<project>/tools/<file>`: the script in the editor, who uses it, a diff before saving, Delete warning which agents still tick it). New tool starts from a template with the right `#!` line and `description:`/`usage:` comments; tools are saved executable (755) and checked against the version they were opened at. An agent ticks them in its Agent tab's **Tools** (`agent.json`'s `tools`, by file name); there are no per-agent tools. `agents::tools` copies the ticked ones into the run's plugin, allows each as `Bash(<its full path>:*)` and nothing broader, and appends a "Your tools" section to the run's copy of the skill listing each command, its usage and description. A ticked tool missing from the library stops the run before it starts; one without a `#!` line is skipped with a note. An agent can't be called `tools`, which is the library's folder. The canvas shows each ticked tool as a box with its description.
- The sidebar's **Tools** page is now **Scripts** (2026-11-04, at the user's request), so "tools" means agent tools only. Only the names changed (sidebar, title, breadcrumbs, links); its URLs stay `/tools/…`, so links from runs, schedules, notifications and the menu bar keep working.

### Phase 11: Evaluate

Prove which version of an agent is best before using it for clients: what it costs, how long it takes, what it's refused, and how good its answers are.

- [ ] **Versions**: every saved change to an agent is a version (a hash of its files, with the files kept), and every run records the version it ran. **Duplicate as variant** tries another model, skill, plugin set or harness beside the current one without touching it
- [ ] **Test sets**: 3–5 or more tickets saved per agent, each with an optional **expected answer** (for triage, `size` and `cause`). A test set can be built from closed tickets whose outcome is known (the fix that merged, the final estimate), the strongest signal there is
- [ ] **Compare runs**: pick versions × tickets; DevSpace shows an estimated cost from earlier runs and asks before starting, then runs them a few at a time
- [ ] **Scores**: automatic ones (cost, turns, time, refusals per run, and whether the report's fields match the expected answer); the user's verdict, two reports side by side **blind** (which version wrote which is hidden until the pick or rating), the most reliable signal; and an optional judge agent scoring against a rubric, which costs money and has its own biases, so it supports the verdict rather than replacing it. A test ticket can carry `expectations` ("names the component", "doesn't propose a schema change"), graded from the run's `stream-json` log in skill-creator's `evals.json` / `grading.json` shape, the way `addyosmani/agent-skills` grades its skills; the log is fenced as untrusted data in the judge's prompt, and a run that didn't finish cleanly gets no score
- [ ] **Results** per agent: version, score, cost per ticket, time, refusals; **Compare with last attempt** (the report diff, cost and turns between two runs on the same ticket) from any run
- [ ] **Use for clients** marks the winning version: schedules, the menu bar and later pipelines run it, and the Agents page shows which version that is
- [ ] Bug triage tuned over three rounds of comparisons on its test set

**Done when:** Bug triage has been tuned over three rounds, each a comparison on its test set with blind verdicts, and the winning version is marked for clients, entirely from DevSpace.

Choices settled with the user (2026-11-04, starting Phase 11):

- Test sets are client data (ticket keys, expected causes), so they stay local, in the agent's git-ignored `out/`, like reports and logs; teammates build their own.
- A variant is a copy beside the agent (Duplicate as variant makes `agents/<id>-<name>/`, marked in its `agent.json` as a variant of the original and grouped under it on the Agents page), edited freely; Use for clients picks which one runs for clients.
- Build order: versions (snapshots of an agent's files, its ticked tools and plugin pins, recorded on every run), variants, test sets, comparison runs (with a cost estimate first and a few at a time), automatic scores and the blind verdict, results with Use for clients, then the optional judge.

### Phase 12: Choosing the harness

pi logs in through `earendil-works/pi-claude-code`, a pi extension that sends pi's model requests through the Claude Code CLI (`claude -p`) on the user's Claude subscription. Claude Code keeps its own login (the extension never reads it, and it takes `PI_CLAUDE_CODE_CONFIG_DIR`, so the runner's Claude accounts still work); pi runs the tools and Claude Code only talks to the model. So no API key enters the agent's process, and the harness changes without the billing changing. It's experimental, and its README warns that how `claude -p` is billed may change (announced in May 2026, then put on hold). Its guard that fails a turn charged to usage credits stays on.

- [ ] **DevSpace's own sandbox for the tools a harness runs**: pi has no sandbox or permissions of its own, so a DevSpace pi extension runs each of pi's tools (bash, edit, write) under a macOS sandbox profile with the same rules as Claude Code's: no reading secrets or Claude logins, writes only to the worktree, network only to the connectors and the agent's listed domains. pi itself and its Claude Code child stay outside it, because the child has to read the login; a profile around the whole process tree would hand the agent's commands that login too. Claude Code keeps its own sandbox
- [ ] `harness` in `agent.json`: Claude Code (the default) or pi; the canvas and form show what a harness can't do (pi: Claude Code plugins load as skills only, sub-agents through an extension)
- [ ] **pi**, after a short spike: pi-claude-code with one of the runner's accounts, sub-agents through `pi-subagents` (pstack also ships a pi extension with sub-agent tools), skills (`SKILL.md`, the same standard), the connectors as pi tools, and a reader for pi's session log (JSONL with a tree of entries) for the Agent view and Spend
- [ ] An agent run on pi and on Claude Code compared with Phase 11

**Done when:** the same agent runs on both harnesses with every guardrail, both appear in the Agent view and Spend, and Evaluate compares them.

### Phase 13: Pipelines on a canvas

A pipeline chains tools: each step is a whole run of a tool (script, hand-written agent or runner agent), not a piece of an LLM call, so graphs stay small. The canvas is the only pipeline editor.

- [ ] Output fields: declared in `agent.json` and on manifest `outputs` (e.g. code-review's verdict), read from the files locally
- [ ] Manifest flag `publishes: true` for tools that push or open PRs (jira-pickup's `pickup`)
- [ ] New migration: `pipelines`, `pipeline_runs`; runs gain `pipeline_run_id` and the trigger `pipeline`
- [ ] `DevSpace __pipeline <run id>`, detached like runs: a step starts when everything it takes is ready, so steps that don't depend on each other run together; quitting DevSpace doesn't stop a pipeline
- [ ] Gates on a step's input: a condition on earlier output fields, and a manual **Continue**. A step that publishes always has the manual gate, padlocked; its Continue is only on the pipeline run page, never in a notification or the menu bar
- [ ] Canvas editor with `@xyflow/react` (bundled, no network): nodes are tools, input ports are their params, output ports their output fields; wiring is typed, cycles are refused, and steps that run together get a frame drawn for them; the inspector edits mappings, fixed values and gates; **Run this step only** reuses the previous step's last output (and asks first for a step that publishes)
- [ ] A runner agent's node opens to show its sub-agents, drawn the same way as sub-agents in the Agent view
- [ ] Pipeline run page: step statuses linking to their runs, the waiting gate with the report and the command it will run, **Stop pipeline**, **Retry step** and **Skip** for a failed step
- [ ] A waiting gate sends a notification and shows in the menu bar; schedules can fire a pipeline
- [ ] Human in the loop as a gate, not a paused process (a headless session can't wait cheaply; a wakeup kept one review idle for 20 minutes): the agent's session ends, the gate shows **Approve** and **Request changes** with optional feedback, and the next step resumes that session with `claude -p --resume <session_id>`, the feedback entering as a `human` item. Every decision is recorded with the decision, feedback and how long it waited, shown in replay as the Human node and as waits on the timeline. A gate can only be answered on the pipeline run page while it's waiting; desktop notifications only, no Slack
- [ ] Concurrency keys in manifests (`"concurrency": { "key": "{client}/{tickets}" }`, and `{client}` for a pickup with no tickets named): runs with the same key never overlap, the later one waits as `queued`, and a runner that finishes starts the next queued run itself

**Done when:** "Bug to draft PR" (triage, gate, pickup with `DRY_RUN=1`, then review and QA notes together) runs end to end with DevSpace quit between steps, and stops at the padlocked gate until Continue.

### Phase 14: Parallel work

- [ ] Lanes: a pipeline given several tickets runs one lane per ticket, each with its own gates; **Continue all that passed** only on the pipeline run page, beside each lane's report summary
- [ ] Settings: most agent runs at once (default 3) and per Claude account (default 2)
- [ ] When a run's log shows a rate-limit rejection, no new runs start on that account until the reset time the event gives ("Paused until 14:20")
- [ ] The queue on the Runs page and in the menu bar ("2 running · 3 queued"), with reorder and cancel

**Done when:** five tickets through "Bug to draft PR" with a cap of three queue and finish in order, and a rate-limit rejection pauses only that account.

### Phase 15: Orchestrators that spawn runs

Sub-agents inside one session (Phase 10's sub-agents) cover most orchestration: they share the orchestrator's sandbox, worktree and account. This phase is for an orchestrator that needs other tools, other workspaces or the user, and decides at runtime which.

- [ ] The orchestrator asks through files, never a tool call out of its sandbox (no MCP, no network): it writes requests such as `requests/1.json` ("run bug-triage on DE-3215", "ask the user: is this in scope?") and ends its session
- [ ] DevSpace checks each request: the tool must be on the orchestrator's allowlist in `agent.json`, the inputs must pass the same validation as the Run form, it goes through the queue and account limits, a tool that publishes gets the padlocked gate, and "ask the user" becomes a gate
- [ ] When the requested runs finish, DevSpace resumes the orchestrator with `claude -p --resume <session_id>` and where their results are; it can request more or finish. The Agent view's graph grows as it does
- [ ] Limits: spawned runs can't spawn (depth one); at most N spawns and $X per orchestration, after which it waits for the user; it can never give a run more than that tool's own permissions or skip a publishing gate

**Done when:** an orchestrator on a ticket requests triage and QA notes, waits for both, asks the user one question, and finishes, all within its caps and visible as one growing graph.

Decisions so far for Phases 9–15:

- The runner is part of DevSpace (decided with the user on 2026-11-04, replacing a draft that put it in the Agents repo as `agent-runner/run.sh`): agents are built, run and watched in one product, and the guardrails are Rust with tests rather than Bash. It keeps using `claude -p` as the engine: the Claude Agent SDK is documented for API-key billing rather than the user's Claude logins, and pi's durable harness calls model APIs directly, without Claude Code's tools, skills or sandbox. jira-pickup and code-review stay hand-written in the Agents repo, and DevSpace never edits them.
- DevSpace still never publishes on its own: a publishing step always waits for the user, and nothing in a notification or the menu bar can continue it.
- Langflow was considered and not used: its agents call model APIs with keys and run custom Python unsandboxed, without Claude Code's tools, skills, sandbox or the user's Claude logins. Its canvas and Playground ideas are borrowed (Phase 13, and Try it in Phase 10).
- Agents talking to each other live across runs (shared state between sandboxes) is out; collaboration is sub-agents inside one run, or pipelines across runs that hand off through files.
- The agent viewer reads Claude Code's own logs inside DevSpace. The handover's OpenTelemetry instrumentation, collector and Server-Sent Events are replaced by that, so there's no new process, port or server; Claude Code's own OpenTelemetry export stays an option to check later, not a dependency.
- Context attribution is an estimate, labelled as one; the handover's "under 5% unattributed" gate becomes the estimate gate in Phase 9.
- The timeline is built with the graph, not after it, because most runs today have a single agent.
- Human approval is a gate that ends the session and resumes it (Phase 13), not an agent waiting on a promise.

## Risks and open questions

- **Shell env in GUI apps.** nvm, asdf or Homebrew set up in `.zshrc` may need an interactive shell; `-l -i` covers most cases, but a slow `.zshrc` can stall start-up. The timeout and the Settings readout make this visible.
- **launchd and sleep.** `StartCalendarInterval` jobs missed while the Mac sleeps run once on wake; `StartInterval` jobs don't catch up. Show this in the schedule editor.
- **PTY in a detached process.** If `portable-pty` misbehaves after `setsid`, fall back to plain pipes for non-interactive runs and keep the PTY for interactive ones.
- **Claude logins.** jira-pickup and code-review choose a Claude account with `CLAUDE_ACCOUNT`; DevSpace passes it as an env input and never reads `accounts/`.
- **Manifest drift.** Tool scripts change their arguments over time. Invalid or stale manifests must fail loudly on the tool page rather than run with wrong arguments.
- **Agent log format.** `stream-json` isn't a stable API and changes between Claude Code versions. Parse leniently, keep `claude_code_version`, and show "Couldn't read this log" rather than a wrong graph.
- **Context breakdown is an estimate.** The logs give token counts per call, not per part of the prompt. A first check was 8% median error at best, fitted to the same logs; Phase 9's gate decides whether the breakdown ships or only totals do.
- **The viewer becomes the project.** Let real debugging needs drive each part of Phase 9, and stop adding to it if it isn't used.
- **Roles are all `general-purpose` today.** Until agents use named sub-agents, the graph groups every sub-agent into one role; the timeline and instance labels carry the detail.
- **Runaway orchestrators.** An agent choosing its own steps can spend without limit; Phase 15's depth, spawn and cost caps are required, not optional.
- **Rate limits.** The five-hour limit was already hit running one agent at a time; parallel runs on one account will hit it sooner, which is why Phase 14 caps runs per account.
- **Gates need structured outputs.** Conditions only work on fields a tool declares; reports written for people stay Markdown, and a missing field fails the gate rather than passing it.
- **Later, maybe:** command palette (⌘K), rebuilding the code-review UI natively, Keychain-backed secrets, moving jira-pickup and code-review onto the shared runner.
