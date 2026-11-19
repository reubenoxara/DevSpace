# No orchestrator agents: plans are pipelines, collaboration is sub-agents in one run

An agent never starts other runs. Work whose shape can be drawn in advance is a pipeline, including running steps once per item of a list, which is a **for-each box inside the same pipeline** (not a second pipeline a step points at, so it stays one file and one canvas, and the box's steps use earlier steps' results directly). Agents working together do it as sub-agents inside one run. Nothing is shared between runs' sandboxes.

Orchestrators were built twice (Phase 15's orchestrator agents, then Phase 23's orchestrator steps) and removed on 2026-11-08: every example of one (triage then pick up, review the open PRs, refactor then implement) was a plan that could be drawn in advance, which a pipeline does visibly and predictably, and no orchestration ever ran.

## Consequences

Anything that brings agent-chosen runs back (such as agent teams) has to stay inside one run and beat the sub-agent version in Evaluate, or be removed.
