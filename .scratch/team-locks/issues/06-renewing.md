# 06: Renewing team locks, and losing one

**What to build:** a 15-minute lease, renewed every 5 minutes: the coordinator renews the lock while steps run and before each step; the app renews it for its own pipeline runs waiting at a gate. A run whose lease lapsed (the laptop slept) checks when it wakes: if nobody took the lock, it takes it back quietly and carries on. A lock lost (expired and taken) stops the next step: "Sam took the team lock at 14:02. Start again." This matters most before a `publishes` step.

**Blocked by:** 05

**Status:** ready-for-agent

- [ ] A lock taken over while the first run waits at Continue stops the first's publish step, with the reason
- [ ] A lapsed lock nobody took is taken back on waking, and the run carries on
