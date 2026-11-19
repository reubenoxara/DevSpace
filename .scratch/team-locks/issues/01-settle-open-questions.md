# 01: Settle team locks' open questions

**What to build:** decisions on what's still proposed, recorded here and as an ADR where hard to reverse.

Background: concurrency keys stop runs overlapping on one Mac only (they live in each Mac's database). With teammates running DevSpace on their own Macs, two can run the same pipeline at once; Figma to Jira Tickets started this, since two pushes seconds apart can both create the same new ticket. **Decided:** the store is an S3 bucket (anything S3-compatible by endpoint), in a new Settings › Team, not a connector; no agent or run ever gets its key. The bucket's Terraform is written (`infra/team-locks/`), not yet applied.

Open:

- One key per teammate (revocable one at a time) or one shared key?
- The lease: 15 minutes after the last renewal loses a lock waiting at a gate on a closed laptop; hours keeps it but leaves teammates waiting, with Take over as the way out.
- Do lock keys (which name a repo, e.g. `figma-to-jira/chill_frontend`) count as client data?
- The proposed behaviour when a lock is held: the start form says who has it; starting anyway waits and starts by itself when free (checked every 30 s); a scheduled firing with `skip_if_running` skips; a run holds its lock through gates until it ends; the coordinator renews before every step and a lost lock stops the next step; Take over with a confirm; an unreachable store fails closed with no override; Home lists runs waiting on a teammate.
- `team` on tools' and runner agents' keys after pipelines?

**Blocked by:** None (can start immediately)

**Status:** needs-triage

- [ ] Each question answered here
- [ ] Hard-to-reverse answers recorded as an ADR
