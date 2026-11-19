# 01: Fix rounds for an existing PR in the jira-pickup runner agent

**What to build:** jira-pickup's runner agent, given `pr<n>`, fixes the review comments and failing checks on an existing PR, as `agent-pickup.sh` does today: a worktree on the PR's branch, the PR's threads and checks read through the runner's reads, commits on that branch, and publishing through jira-pickup's `publish-pr.sh --pr <n>` (already built) after Continue in the **Pick up a ticket** pipeline.

This is one of the four gaps that keep the hand-written agents in DevSpace. Close it, or the user drops it.

**Blocked by:** None (can start immediately)

**Status:** needs-triage

- [ ] A `pr<n>` target runs the runner agent on the PR's branch with its threads and checks
- [ ] The pipeline publishes the fix to the same PR after Continue
- [ ] Or: the user drops fix rounds, recorded here
