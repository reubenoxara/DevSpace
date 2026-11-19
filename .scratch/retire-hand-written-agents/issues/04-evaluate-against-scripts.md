# 04: Compare the runner agents with the hand-written scripts

**What to build:** before the hand-written agents are removed, compare each runner agent with the script it replaces, with Evaluate, on the same tickets and PRs: jira-pickup's runner agent against `agent-pickup.sh`, and code-review's against `agent-review.sh`, with the scores the user chooses. If a runner agent loses, it's improved before 05.

This needs real runs and the user's ratings, so it's the user's. Note that Evaluate compares versions of runner agents; comparing against a manifest script may need the runs done side by side and rated by hand.

**Blocked by:** None (can start immediately)

**Status:** ready-for-human

- [ ] jira-pickup: runner agent and script compared on the same tickets
- [ ] code-review: runner agent and script compared on the same PRs
- [ ] The user is happy to retire the scripts, or lists what the runner agents must fix first
