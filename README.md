# DevSpace

A macOS app for running your own automation scripts and coding agents from one place. It finds them through small manifest files, runs them with live output, keeps a history of every run, schedules them, edits their config without showing secrets, shows what agents produce, and tells you when a run fails, even with the app closed.

DevSpace doesn't change the tools it runs: it starts them the way you would in a terminal, with your login shell's environment.

## Install

1. Build it (below) or take `DevSpace_<version>_aarch64.dmg` from `src-tauri/target/release/bundle/dmg/`.
2. Open the `.dmg` and drag **DevSpace** to **Applications**.
3. The build is signed ad hoc, not with a Developer ID, so the first time, open it from Finder with **right-click → Open**, then **Open**. (A copy that never left this Mac opens normally.)
4. When macOS asks, allow notifications. If you said no, turn them on in **System Settings → Notifications → DevSpace**.
5. To open DevSpace when you log in, turn on **Settings → Open at login**. It's listed under **System Settings → General → Login Items → Open at Login**. Each schedule also appears there under **Allow in the Background** as "DevSpace, item from unidentified developer" with a plain icon, until the app is Developer ID signed; leave it allowed, or the schedule won't run.

DevSpace keeps its data in `~/Library/Application Support/DevSpace` (database, run logs, schedule logs). Schedules are LaunchAgents in `~/Library/LaunchAgents` named `com.oxara.devspace.schedule.<id>.plist`.

### Updating

Quit DevSpace from its menu-bar icon, then replace `/Applications/DevSpace.app` with the new one. The path stays the same, so schedules keep working; DevSpace checks and repairs their LaunchAgents each time it starts. Runs that are going when you update finish normally.

### Removing

Delete every schedule in DevSpace first (that removes their LaunchAgents), turn off **Open at login** in Settings, quit, then delete the app and, if you want, `~/Library/Application Support/DevSpace`.

## Build from source

Needs macOS 13 or later, [Rust](https://rustup.rs) and [pnpm](https://pnpm.io).

```bash
pnpm install
pnpm tauri dev      # run it with hot reload
pnpm tauri build    # DevSpace.app and the .dmg, in src-tauri/target/release/bundle/
```

See `AGENTS.md` for the architecture, checks and conventions, the open work in `.scratch/`, and why the big decisions went the way they did in `docs/adr/`. `docs/plan-history.md` is the archived plan it was built from.

## Add a workspace

DevSpace looks for manifests in the folders you add in **Settings → Workspace folders**, up to four folders deep. Add DevSpace's own `manifests/` folder (its agents), and the folder that holds your tools and their `manifests/`, for example `~/Workspace/oxara/DevSpaceWorkspace/manifests`. The two can be anywhere. Tools show up on the **Tools** page, and edits to a manifest show up when you save it.

## Write a manifest

A manifest describes one project: a folder of tools that share clients, config files and outputs. Put it in a `manifests/` folder as `<id>.devspace.json` with a `root` pointing at the tool folder, or next to the tool as `devspace.json` (no `root` needed). Every other path is relative to `root`.

```json
{
  "$schema": "../schemas/devspace.schema.json",
  "id": "fp-bau",
  "root": "../Workflows/fp-bau",
  "name": "FP BAU",
  "tools": [
    {
      "id": "sync",
      "name": "Sprint sync",
      "kind": "script",
      "command": ["node", "bau-jira-sync.js", ["--pdf", "{pdf}"], "{dryRun}"],
      "params": [
        { "name": "pdf", "type": "file", "label": "Sprint planning PDF", "glob": "*.pdf" },
        { "name": "dryRun", "type": "boolean", "label": "Dry run", "flag": "--dry-run" }
      ]
    }
  ],
  "configFiles": [{ "path": "../.env", "label": "Tokens", "format": "dotenv" }],
  "outputs": [{ "label": "Sprint PDFs", "glob": "*.pdf" }]
}
```

- **`command`** is run without a shell. `{name}` is replaced by an input; an argument whose input is empty is left out, and a nested array like `["--pdf", "{pdf}"]` is left out as a whole. Booleans add their `flag` when on.
- **`params`** and **`env`** are the Run form's inputs: `string`, `number`, `boolean`, `enum` (with `options`), `client` (names from the `clients` globs) or `file` (with a `glob` for suggestions), each optionally `required`, `multiple` and with a `default`. `env` inputs set environment variables, and `setEnv` sets fixed ones.
- **`interactive: true`** for tools that ask questions (you answer in the run's terminal); they can't be scheduled. **`confirm`** shows a warning before every run, for tools that delete or publish things.
- **`clients`** (e.g. `["clients/*.env"]`), **`configFiles`** (dotenv or JSON files the Config tab may edit), **`outputs`** (globs shown in the Outputs tab), **`worktrees`** (e.g. `"worktrees/*"`, the agent's git worktrees, read only), **`services`** (long-running local servers, started on a free port and shown in the app) and **`private`** (folders DevSpace never opens or lists, e.g. `["accounts"]`).

`schemas/devspace.schema.json` describes every field; editors that read `$schema` complete and check them as you type. A manifest with problems is listed on the Tools page with each problem and the field it's in.

## Secrets

Secrets stay in your tools' own `.env` files. DevSpace never sends a secret value to its window: the Config tab shows at most the last four characters and lets you replace a value without seeing the old one, run output masks secret values as `••••`, and schedules' LaunchAgents hold only `PATH`, `SHELL` and `HOME`. Files with tokens are saved private to you (`600`), and the Config tab warns about any that aren't.

## Sharing it with someone else

The `.dmg` is signed ad hoc for this Mac. On another Mac, Gatekeeper blocks it until the person right-clicks → **Open** (or runs `xattr -dr com.apple.quarantine /Applications/DevSpace.app`). To hand it out properly:

1. With an Apple Developer account, create a **Developer ID Application** certificate and set it in `src-tauri/tauri.conf.json` as `bundle.macOS.signingIdentity` (for example `"Developer ID Application: Oxara Ltd (TEAMID)"`) instead of `"-"`.
2. Set `APPLE_ID`, `APPLE_PASSWORD` (an app-specific password) and `APPLE_TEAM_ID` in the environment; `pnpm tauri build` then signs with the hardened runtime and notarises the app and the `.dmg`.
3. Check it with `spctl -a -vvv /path/to/DevSpace.app` (it should say `accepted, source=Notarized Developer ID`).

The bundle identifier, `com.oxara.devspace`, is what macOS remembers notification permission and login items by; keep it the same across versions.
