---
status: accepted
---

# The wrapped tools and their manifests live in DevSpaceWorkspace

The wrapped tools (`Workflows`, `Agents`) and their manifests are one git repo of their own, `DevSpaceWorkspace`: each person adds its `manifests/` in Settings › Workspace folders, next to this repo's `manifests/`, which keeps only DevSpace's own agents. Neither folder names the other's place, so a teammate can put each wherever they like. Chosen by the user (2026-12-11), to share DevSpace with another developer.

- **Manifest paths are relative to `DevSpaceWorkspace`** (`../Workflows/fp-bau`); nothing in this repo points outside it. A pipeline that needs another project's files names them with `{folder.<project>}`, filled in from the scanned projects (`pipelines::add_folders`), e.g. Batch review PRs' `{folder.agents}/code-review/out/reports`.
- **Runner agents pick from DevSpace's clients only.** The agents manifest no longer globs jira-pickup's `clients/`; a project with runner agents needs no `clients` globs to have a client picker.
- **A tool inside a client repo's clone** (Chill's a11y report) has a manifest for one Mac only, in the git-ignored `manifests/local/`, since each person's clone is somewhere else.
- **Secrets and client data stay out of the repo** by the tools' own `.gitignore` files, plus jira-pickup's `state/*.done`; the old `Agents` and `Workflows` repos' history stays with them.
- **Tests that check the real tools' manifests** read `DevSpaceWorkspace/manifests` beside this repo, or `DEVSPACE_TOOLS_MANIFESTS`, and are skipped where neither is.

## Considered options

Git submodules for `Workflows` and `Agents` (keeps their histories, more to clone and update), separate repos side by side, and a setting or `{workspace}` variable for manifest roots (more to build, for what workspace folders already do).
