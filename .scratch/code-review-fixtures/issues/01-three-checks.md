# 01: Three checks before building the code-review fixture repo

**What to build:** answers to three questions, recorded here, before the fixture repo is built. The fixture is a small repo of DevSpace's own with open PRs that never merge, each with a planted problem (or none), so Evaluate can score code-review against a known answer.

1. Would the fixture's reviews show among real ones in the Code review App (it lists the agent's reports)? If so, should the Fixtures client be left out of it?
2. Can a run read its agent's test set (`out/tests.json`)? That would hand the agent the answers.
3. Does an archived GitHub repo still serve its open PRs to `gh pr view` and `git fetch origin pull/<n>/head`? Archiving would freeze it for free.

**Blocked by:** None (can start immediately)

**Type:** research

**Status:** ready-for-agent

- [ ] Each question answered with evidence, and any change it needs made a ticket here
