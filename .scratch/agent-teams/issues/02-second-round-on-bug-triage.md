# 02: A second round through the orchestrator, on bug-triage

**What to build:** if 01 works, let an agent tick `SendMessage` (an extra tools rule, or a setting such as `followUpSubagents`), and give bug-triage a second-round prompt: the orchestrator passes one reviewer's finding to another ("standards-reviewer flagged `x.ts:40`; is it in scope?"). Compare it with the current bug-triage in Evaluate. If that's enough, the full team design (03) isn't built.

**Blocked by:** 01

**Status:** needs-triage

- [ ] An agent can opt in to messaging its sub-agents
- [ ] An Evaluate comparison of bug-triage with and without the second round
