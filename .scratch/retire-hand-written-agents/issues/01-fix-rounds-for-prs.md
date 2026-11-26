# 01: Fix rounds for an existing PR in the jira-pickup runner agent

**What to build:** jira-pickup's runner agent, given `pr<n>`, fixes the review comments and failing checks on an existing PR, as `agent-pickup.sh` does today: a worktree on the PR's branch, the PR's threads and checks read through the runner's reads, commits on that branch, and publishing through jira-pickup's `publish-pr.sh --pr <n>` (already built) after Continue in the **Pick up a ticket** pipeline.

This is one of the four gaps that keep the hand-written agents in DevSpace. Close it, or the user drops it.

**Blocked by:** None (can start immediately)

**Status:** ready-for-human

- [x] A `pr<n>` target runs the runner agent on the PR's branch with its threads and checks
- [x] The pipeline publishes the fix to the same PR after Continue
- [ ] Tried on a real PR with the **Fix a PR** pipeline (preview first)
- [ ] Or: the user drops fix rounds, recorded here

## What landed (2026-11-24)

A runner agent of its own, `agents/pr-fix`, rather than a `pr<n>` mode of jira-pickup's: it's a `pullRequest` agent with `edit` permissions (`AgentDef::fixes_pull_request`). For it the runner (`agents::pull`) makes the PR's worktree on a branch, `agent/pr-fix/<owner>__<repo>-<KEY>-pr<n>`, at the PR's head; keeps its commits after the run (only uncommitted changes are reset); runs even with no new commits on the PR; keeps an earlier run's unpublished commits on a `-kept-` branch; keeps the worktree when a pipeline's Request changes resumes it; and writes `worktree`, `branch`, `pr` and `key` to the run's `fields.json`. The PR's checks (`statusCheckRollup`) are now read with it, for reviews too. Check logs aren't fetched: the agent reproduces failures locally.

The **Fix a PR** pipeline (`pipelines/fix-a-pr.json`) runs it with a review gate, then jira-pickup's `publish-preview` and `publish` with `--pr`, the push after Continue. Replies for each thread are in the report for the user to post; nothing is commented.

Left for the user: try it on a real PR, then decide whether jira-pickup's hand-written fix rounds (`agent-pickup.sh` with `pr<n>`) can go.
