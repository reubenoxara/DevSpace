# 06: Remove the hand-written agents from the manifests

**What to build:** jira-pickup's `pickup`, `ticket`, `login` and `install`, and code-review's `review`, `login` and `install`, taken out of their manifests. The publishing tools stay, with their `preview`: jira-pickup's `publish-preview` and `publish`, and code-review's `post-review` and `submit-review`. Nothing in the Agents repo changes.

Any schedule or pipeline that names a removed tool is listed for the user first, never changed silently; a schedule that still names one records a failed run with the reason.

**Blocked by:** 01, 02, 03, 04

**Status:** needs-triage

- [ ] No manifest lists a hand-written agent
- [ ] Picking up a ticket, fixing a PR and reviewing a PR all run as runner agents, through the pipeline and the App, publishing through the kept scripts after Continue
- [ ] Schedules and pipelines naming removed tools were shown to the user before removal
- [ ] `AGENTS.md`'s tools table matches
