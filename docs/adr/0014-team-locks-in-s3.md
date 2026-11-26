---
status: accepted (not yet built)
---

# Team locks are kept in an S3 bucket

Locks that stop two teammates' DevSpaces running the same pipeline at once are objects in a shared S3 bucket (or anything S3-compatible, by endpoint), taken and renewed with conditional `PUT`s so only one writer wins, through curl's SigV4 with no AWS SDK. The store sits behind a trait. It's set up in Settings › Team, not as a connector: only DevSpace's coordinator and app use it, never an agent. Chosen by the user (2026-11-13); the bucket's Terraform is in `infra/team-locks/`.

## Considered options

Refs in a team GitHub repo (least to build, but DevSpace would write to GitHub), Cloudflare R2, Upstash Redis, Postgres (Neon, Supabase) and Jira. All cost about nothing at a team's usage; S3 is about $0.10 a month for ~20k writes.

## Decided with the tickets (2026-11-20)

- **One key per teammate**, so one person can be revoked without the others; the Terraform makes an IAM user each and no keys.
- **A 15-minute lease, renewed every 5 minutes.** A lock left waiting on a closed laptop lapses, but its run takes it back on waking if nobody else took it; if someone did, the run stops before its next step. Nobody waits hours on a sleeping Mac.
- **Lock keys are client data**, since they name client repos: an object is named by the key's SHA-256 and never holds the key itself, only the holder, the pipeline name, times and the pipeline run id.
- **Team locks are for pipelines only** for now; tools' and runner agents' keys stay local.
