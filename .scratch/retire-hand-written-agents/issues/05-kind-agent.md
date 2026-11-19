# 05: Decide whether a manifest tool can still be kind: agent

**What to build:** a decision. Once the hand-written agents leave the manifests, every agent is a runner agent. The proposal is that a manifest tool can't be `kind: agent` any more: the field goes, or validation refuses `agent` with a line saying agents are runner agents now. What `kind: agent` gives a tool today (a queue slot, a Claude account, the Agent view) has to move or go with it.

**Blocked by:** None (can start immediately)

**Status:** needs-triage

- [ ] The user decides keep or remove
- [ ] Remove: the decision recorded as an ADR, and 07 does the removal
