# 07: Remove the DevSpace code kept only for the hand-written agents

**What to build:** with the hand-written agents gone, DevSpace reads nothing in jira-pickup's or code-review's `clients/`, `env` or `accounts/`. Remove:

- the fallback in the runner's client loading to the manifests' `clients` globs (and `agents.devspace.json`'s `clients` naming jira-pickup's files), so a runner agent's client comes from DevSpace's store only;
- Claude accounts found only in login.sh's `accounts/`, and the run's line saying to add them;
- concurrency keys built on jira-pickup's client names;
- output, worktree and agent-log globs that only the old tools write;
- `kind: agent` for manifest tools, if 05 decided so.

**Blocked by:** 05, 06

**Status:** needs-triage

- [ ] A runner agent on a repo that isn't in DevSpace's clients fails with a clear reason instead of reading a tool's file
- [ ] Nothing in DevSpace opens a path under jira-pickup's or code-review's `clients/`, `env` or `accounts/`
