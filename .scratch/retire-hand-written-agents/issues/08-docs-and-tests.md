# 08: AGENTS.md and tests after retiring the hand-written agents

**What to build:** `AGENTS.md` and the tests brought in line once 06 and 07 land.

- `AGENTS.md`: the tools table, the paragraph that says jira-pickup and code-review stay hand-written, Config and secrets' "jira-pickup and code-review still read their own files", and anything else that describes the old tools as current.
- Tests: the manifests test without the removed tools; a runner agent's client loaded from the store only; a schedule naming a removed tool records a failed run with the reason.

(Services and the flat client layout were already removed in Phase 24, with their tests.)

**Blocked by:** 07

**Status:** needs-triage

- [ ] `AGENTS.md` describes only runner agents as DevSpace's agents
- [ ] The tests above exist and pass with `cargo test`
