# One binary, with hidden modes for background work

Everything that must keep going without the window is the DevSpace executable started with a hidden first argument: `__run` (a run), `__schedule` (a schedule firing), `__pipeline` (a pipeline run's coordinator), `__agent` (a runner agent), `__connector` (an agent's read-only MCP server), `__evaluate` (a comparison) and `__notify`. They're started detached in their own session (`setsid`), so quitting DevSpace never stops a job, and launchd plists can point at the app's own executable.

## Considered options

- **A sidecar binary** (`devspace-run`): one more thing to build, sign and keep in step with the app, and plists would name a second path.

## Consequences

Whichever DevSpace started last owns the schedules: start-up rewrites every plist naming another binary, so `pnpm tauri dev` takes them over and the installed app takes them back.
