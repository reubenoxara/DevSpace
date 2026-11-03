# DevSpace plan

DevSpace is a macOS desktop app, styled like Vercel's dark dashboard, for running and managing automation scripts (`../Workflows`, `../QA-Automation`) and coding agents (`../Agents/jira-pickup`, `../Agents/code-review`). See `AGENTS.md` for the stack, architecture and rules.

## Decisions

| Topic           | Decision                                                                                                                                      |
| --------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| Framework       | Tauri 2 (Rust) + React 19 + TypeScript + Vite                                                                                                 |
| Platform        | macOS only                                                                                                                                    |
| Theme           | Vercel / Geist, dark only, no toggle                                                                                                          |
| Package manager | pnpm                                                                                                                                          |
| Finding tools   | A `devspace.json` manifest in each tool's folder, scanned from workspace folders added in Settings                                            |
| Agents          | Wrap the existing agent scripts as they are, and browse what they produce (reports, PR drafts, worktree diffs). No in-app agent builder in v1 |
| Secrets         | Stay in the tools' existing `.env` files; DevSpace edits them, masked, `chmod 600`                                                            |
| Background      | Runs are detached (`devspace-run`), schedules are launchd LaunchAgents, so nothing stops when the app quits                                   |
| code-review UI  | Started by DevSpace and embedded in an iframe tab                                                                                             |
| Extras in v1    | macOS notifications, menu-bar icon                                                                                                            |
| Not in v1       | Windows/Linux, light theme, in-app agent builder, command palette, Keychain, editing tool source code                                         |

## Screens

- **Tools:** grid or list of every tool found, grouped by workspace folder, with kind (Script / Agent), last run status and a Run button.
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

## Risks and open questions

- **Shell env in GUI apps.** nvm, asdf or Homebrew set up in `.zshrc` may need an interactive shell; `-l -i` covers most cases, but a slow `.zshrc` can stall start-up. The timeout and the Settings readout make this visible.
- **launchd and sleep.** `StartCalendarInterval` jobs missed while the Mac sleeps run once on wake; `StartInterval` jobs don't catch up. Show this in the schedule editor.
- **PTY in a detached process.** If `portable-pty` misbehaves after `setsid`, fall back to plain pipes for non-interactive runs and keep the PTY for interactive ones.
- **Claude logins.** jira-pickup and code-review choose a Claude account with `CLAUDE_ACCOUNT`; DevSpace passes it as an env input and never reads `accounts/`.
- **Manifest drift.** Tool scripts change their arguments over time. Invalid or stale manifests must fail loudly on the tool page rather than run with wrong arguments.
- **Later, maybe:** command palette (⌘K), in-app agent builder for new headless Claude Code agents, rebuilding the code-review UI natively, Keychain-backed secrets.
