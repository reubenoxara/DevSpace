# Runs use the user's Claude subscription through setup-token accounts

Agent runs are billed to the user's Claude subscription, never an API key. Each DevSpace Claude account holds a `claude setup-token` token (pasted in by the user, so it never appears in a run's output) and has its own Claude Code config folder, passed as `CLAUDE_CODE_OAUTH_TOKEN` and `CLAUDE_CONFIG_DIR`. Accounts are what DevSpace queues and pauses on: slots per account, a pause after a rate limit, and optional fail-over to another account. This is also why the runner drives the Claude Code CLI rather than the Agent SDK (ADR-0001).

## Consequences

Tokens last a year (Home warns 30 days before). The arrangement depends on how Claude Code bills `-p` and setup-token use, which could change.
