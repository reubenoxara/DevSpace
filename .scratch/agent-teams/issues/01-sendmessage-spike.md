# 01: Can an orchestrator message a named sub-agent under -p?

**What to build:** a spike. Claude Code's native agent teams don't run under `-p` (every DevSpace run is `-p` with `stream-json`), but its docs say a named sub-agent can be messaged with `SendMessage` without forming a team. Check, with DevSpace's guardrails, that an orchestrator can `SendMessage` a named sub-agent it started and that the sub-agent's context is kept. `SendMessage` isn't in any allow list today, so add it for the test only.

**Blocked by:** None (can start immediately)

**Type:** research

**Status:** ready-for-agent

- [ ] The answer, with the session log evidence, recorded here
- [ ] Whether refusals, reads and the session graph still read the run correctly
