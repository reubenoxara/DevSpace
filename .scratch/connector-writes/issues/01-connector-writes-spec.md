# 01: Connectors carry out approved write plans (spec)

**What to build:** decided by the user (2026-11-19, ADR-0005): writes to Jira, GitHub and other services move into DevSpace's connectors. An agent never calls a write. It writes a **plan**; the pipeline shows the plan as a preview at a Continue gate; after Continue, DevSpace's connector carries out exactly what the preview showed, with the client's token, and records what it did. Today each kind of write is its own script in another repo (`publish-pr.sh`, `post-review.ts`, `submit-review.ts`, `create-tickets.js`, `update-tickets.js`), each with its own preview format and copy of the login.

To design, then break into tickets with `to-tickets`:

- **The plan format**: one shape for every service (an item per write: service, action, target, body, images), close to today's preview layout and backlog-groom's changes file, so the existing **Before you continue** preview can show it.
- **Where the write runs**: a pipeline step kind (or a built-in tool) that takes the plan file and runs only after Continue, never from an agent's session; what a write that partly fails leaves behind, and whether it can be retried safely (skipping items already done, as `update-tickets.js` skips what changed since the preview).
- **Which writes first**: likely Jira (create, comment, link, transition) to retire `create-tickets.js` and `update-tickets.js`, then GitHub (push and draft PR, pending review, submit) for jira-pickup and the Code review App.
- **The safeguards the scripts carry today**: attribution filters (no Claude/AI mentions), `--force-with-lease`, leaving alone anything changed since the preview, dry runs.
- **What a write's record holds** in the run folder (like `reads.json`), and how it shows on the run page.
- **The rule change**: `AGENTS.md`'s "DevSpace doesn't push, open PRs or write to Jira or GitHub" and its network rule, rewritten when the first write lands; the connector's read calls offered to agents stay read-only.
- **Tokens**: whether the connector's Google and GitHub logins need write scopes (Google's connector token is read-only by design, ADR-0013; GitHub reads use the user's `gh`).

**Blocked by:** None (can start immediately)

**Status:** needs-triage

- [ ] The design questions above answered here
- [ ] Broken into tickets, one per service and write, each retiring a script
