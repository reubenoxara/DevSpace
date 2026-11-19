# 09: team on tools' and runner agents' keys

**What to build:** `team` on tools' and runner agents' `concurrency`, taken by the runner when a run leaves the queue and released when it ends. Only if 01 decides it's wanted.

**Blocked by:** 01, 08

**Status:** needs-triage

- [ ] A tool or agent run with a team key waits on a teammate's run
