# 05: Pipeline runs take, wait for and release locks

**What to build:** a pipeline run with a team key takes the lock when it starts and releases it when it ends (finished, failed or stopped), holding it through gates. If it's held, the run waits with the reason and starts by itself when free, checking every 30 s; a scheduled firing with `skip_if_running` skips instead (as decided in 01). An unreachable store stops the run from starting, saying why.

**Blocked by:** 02, 03, 04

**Status:** ready-for-agent

- [ ] Two DevSpaces on one bucket (two data folders will do): the second run waits, names who it's waiting for, and starts when the first ends
- [ ] With the bucket unreachable, the run doesn't start and says why
