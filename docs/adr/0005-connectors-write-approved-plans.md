---
status: accepted (not yet built)
---

# Connectors can write, but only by carrying out a plan the user approved

Writes to Jira, GitHub and other services move into DevSpace's connectors, replacing the per-tool publish scripts over time. An agent never calls a write: it writes a **plan** (as backlog-groom's changes file does), the pipeline shows it as a preview at a Continue gate, and after Continue DevSpace's connector carries out exactly what the preview showed, with the client's token, and records the result. Decided by the user (2026-11-19) to get one place for tokens, one plan and preview format, and writes inside DevSpace, without giving agents a write they could be steered into (ADR-0004).

## Considered options

- **As before: each tool's own script publishes** (`publish-pr.sh`, `post-review.ts`, `submit-review.ts`, `create-tickets.js`, `update-tickets.js`). Safe, but every kind of write needs its own script, preview format, tests and copy of the login, in other repos.
- **Agents call write tools, each paused for approval mid-run.** Runs under `-p` can't pause for a prompt, and call-by-call approval is easy to rubber-stamp.
- **Agents write freely within a narrow allow list** (e.g. comment on their own ticket). Steered text could still post; rejected.

## Consequences

Until it's built, `AGENTS.md`'s rule that DevSpace doesn't write to Jira or GitHub describes the code as it is; the rule changes when the first connector write lands. Existing publish scripts keep working and are retired one by one. See `.scratch/connector-writes/`.
