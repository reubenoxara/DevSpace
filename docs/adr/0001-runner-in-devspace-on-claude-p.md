# The agent runner is part of DevSpace and drives `claude -p`

Runner agents are run by DevSpace's own runner, in Rust with tests, not by a Bash `agent-runner/run.sh` in the Agents repo as first drafted. Agents are built, run and watched in one product, and guardrails written once in tested Rust replace the same 370 lines of Bash copied into each hand-written agent. The runner starts Claude Code as `claude -p` with `stream-json`, and every run and App chat goes through one place that adds the fixed guardrails.

## Considered options

- **The Claude Agent SDK**: documented for API-key billing, not the user's Claude logins, so every run would cost API money on top of the subscription.
- **pi's own harness**: calls model APIs directly, without Claude Code's tools, skills or sandbox. (pi via `pi-claude-code` was added later as an optional harness; whether it stays is an open ticket.)
