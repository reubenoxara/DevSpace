# 03: Repo notes for the jira-pickup runner agent

**What to build:** jira-pickup's hand-written agent reads per-repo notes (`clients/<owner>__<repo>.md` in its own repo): how to build, test and work in that repo. The runner agent doesn't read them. Give repo notes a home in DevSpace's repo settings (Settings › Clients › the repo), editable there, and have runner agents that work on a repo read them.

Repo notes are client data: kept in DevSpace's data folder with the repo, never in the repo itself, and on the agents' deny list only if they hold secrets (they shouldn't).

One of the four gaps that keep the hand-written agents in DevSpace.

**Blocked by:** None (can start immediately)

**Status:** needs-triage

- [ ] A repo's page has its notes, editable and saved with the repo
- [ ] A runner agent run on that repo gets the notes, and its output says so
- [ ] The existing notes can be brought over from jira-pickup's files (by import or by hand)
