# 04: concurrency on pipeline files

**What to build:** a pipeline file gets `concurrency` as tools have (`key`, `whenEmpty`), plus `team: true` for a team lock, e.g. `{ "key": "figma-to-jira/{inputs.client}", "team": true }`. Without `team` it's a local key (pipelines have none today). Validation, the schema and the pipeline editor.

**Blocked by:** 01

**Status:** ready-for-agent

- [ ] A local key stops two pipeline runs with the same key overlapping on one Mac
- [ ] `team: true` validates, and the editor edits both
