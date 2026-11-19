# 02: Comparisons always review a pull request in full

**What to build:** a comparison can't repeat a review today. A PR the same agent reviewed at the same commit gets "No new commits… tick Full review to review it again" and nothing runs, and a comparison sends params only, so it can't tick `FULL`. The first comparison works (a variant has its own folder); the next reviews nothing. A comparison's runs of a pull request agent should set `FULL`.

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [ ] A comparison's runs of a `pullRequest` agent set `FULL`
- [ ] A test: a second comparison on the same PR at the same commit reviews it again
