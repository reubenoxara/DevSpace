# 03: Agent teams inside one run (spec)

**What to build:** only if 02 isn't enough. A draft, nothing agreed.

**Decided earlier and kept:** a team is one run (one worktree, sandbox, run folder and report, several Claude Code sessions inside it); nothing is shared across runs. It's only for work that can't be drawn in advance (peers challenging each other's findings); drawn fan-out stays a pipeline's for-each box. It has to beat the agent's sub-agent version in Evaluate, or it's removed.

**Proposed shape:**

- `team` in `agent.json`: members (files in the agent's `subagents/`), `maxMembers`, `maxWakes`, `maxCostUsd`. Read-only agents and Claude Code only, at first.
- The lead starts members with `team_spawn(member, prompt)`; DevSpace runs each as its own `claude -p` session with the lead's guardrails, plugins, connectors and account. Members can't start members.
- Coordination through DevSpace's connector process (`team_send`, `team_inbox`, `team_tasks`, `team_add_task`, `team_claim`, `team_done`), keyed by run and member so none can act as another; state in the run folder, never `~/.claude`.
- A member with mail or an unclaimed task is resumed with `--resume`; the team ends when the lead's turn ends with every member idle and no open tasks.
- Caps (members, wakes, spend, wall clock): past one, members stop and the lead writes up with `status: incomplete: team cap`.
- Messages are data; masked like the report. Native teams forced off (`CLAUDE_CODE_EXPERIMENTAL_AGENT_TEAMS=0`).
- Each member session takes an account slot. The graph draws members as peers; the run page gets a Team tab; refusals and reads say which member.
- First agent: bug-triage with `hypothesis` members and a `skeptic`.

**Open questions:** MCP tools or a shared folder for coordination? One slot per member or per team? Members that edit code (each needing a worktree and a merging lead): in or out? How much better must a team be in Evaluate to stay?

**Blocked by:** 02

**Status:** needs-triage

- [ ] The open questions answered and the design broken into tickets with `to-tickets`
