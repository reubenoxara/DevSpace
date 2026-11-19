# 01: Remove the pi harness, or run the comparison

**What to build:** a decision on pi, then one of two outcomes.

A runner agent's `harness` can be Claude Code (the default) or pi. pi was built with DevSpace's own `sandbox-exec` profile and a pi extension holding its tools to the guardrails, and its events are translated into `stream-json` so the Agent view, Spend and the Refused tab read pi runs unchanged. But no agent uses `"harness": "pi"`, and pi has never had a real run. Known gaps on pi: connectors set to During aren't available, sub-agents aren't loaded, commands get no network at all, and plugins load as skills only. It also depends on `pi-claude-code`, which is experimental and whose billing through `claude -p` may change.

- **Compare:** install pi and pi-claude-code, run one agent on pi with a DevSpace account, and compare it with the same agent on Claude Code in Evaluate. Keep pi only if it wins on something that matters.
- **Remove:** take out the pi harness (the harness option, the pi runner path, the pi extension and translator, DevSpace's `sandbox-exec` profile if nothing else uses it, the editor's Harness select) and its mentions in `AGENTS.md`. Existing agents are unaffected, since none use it.

**Blocked by:** None (can start immediately)

**Status:** needs-triage

- [ ] The user has chosen compare or remove
- [ ] Compare: a real pi run with every guardrail, compared in Evaluate, and the result recorded (an ADR if pi stays)
- [ ] Remove: no pi code, setting or doc remains; `agent.json` with `"harness": "pi"` is refused by validation with a line saying pi was removed
