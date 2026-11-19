# 05: figma-review checks Jira for duplicates

**What to build:** `agents/figma-review` reviews the tickets Chill CMS's pull step planned from Figma, but has no Jira reads, so it can't tell when a planned new ticket duplicates one already on the board (backlog grooming found Figma tickets with the same summary as hand-made Stories). Give it Jira's search read and a question in its skill: before approving a new ticket, search for an existing one with the same build, and flag a likely duplicate instead of approving it.

**Blocked by:** None (can start immediately)

**Status:** needs-triage

- [ ] figma-review has Jira search in its connectors
- [ ] A planned ticket that duplicates an existing one is flagged in its report, with the existing key
