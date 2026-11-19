# 02: Ask about this: a read-only chat on runs, steps and agents (spec)

**What to build:** proposed, not agreed. **No general chat**: a blank chat box would be a worse Claude Code, and would soon need writes, the network or MCP. Instead, the read-only chat Code review already has opens from things DevSpace owns, with that thing's files as its context, and only answers questions.

Subjects, first cut:

- **A run** (beside Run again): its output, report, refusals, reads and fields, the tool's manifest entry, and for a runner agent its `agent.json`, skill and sub-agents. In the run's worktree if it's still there, else a scratch folder.
- **A pipeline step waiting for Continue or review**: what Before you continue shows, plus the step's run.
- **A runner agent** (its Agent tab): its folder and last few runs' reports and refusals.
- **Code review's Ask**, moved onto the shared chat.

Shape: a context folder per chat with exactly the subject's files, masked again and rebuilt each turn, large files cut to their tail; the chat gets `--add-dir` on that folder only. The same guardrails as the comment chat, from the shared guard. The account is the run's, else its client's, else the default. A system prompt per subject. A run's chats are kept in its run folder (deleted with it); a step's and an agent's under the data folder's `chats/`. The chat core moves out of the App into a shared module taking a subject; the chat sheet becomes a shared component. Not on Home or the menu bar.

Not in it: a Chats page, a chat that writes or starts runs, connector reads during a chat, pi as a chat harness.

**Open questions:** one chat per subject with Clear, or several? Is a run the right first subject, or the pipeline gate? Should a chat about a step waiting for review draft the Request changes feedback?

**Blocked by:** 01

**Status:** needs-triage

- [ ] Questions answered and the design broken into tickets with `to-tickets`
- [ ] Done means: a failed run, a run with refusals and a step at Continue can each be asked about, the answers quote their files, no chat reads outside its context or writes anywhere, and deleting a run deletes its chats
