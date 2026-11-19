# Handoff: replace DevSpace's `plan.md` with local tickets, ADRs and a glossary

Repo: `/Users/reuben/Workspace/oxara/DevSpace`. Read `AGENTS.md` first (it auto-loads).

## Why

`plan.md` is 317 KB / 1,959 lines (~80k tokens), and `AGENTS.md` line 3 tells every agent to read it. It is mostly finished history: Phases 0–35, 214 ticked tasks and 73 open ones spread over 20 phases. Its top section is stale and contradicts the code:

- the intro says Phases 13–15 are drafts;
- the Decisions table says secrets live in the tools' `.env` files, names a `devspace-run` binary and describes code review in an iframe;
- jira-pickup and code-review in `../Agents` are listed as managed tools.

Agents either burn context on it or read fragments of it, and get misled either way.

The user chose **local markdown tickets** (no git remote exists; GitHub Issues is out). The user does not know Rust well and wants agent-facing docs small and accurate.

## Goal (done when)

1. The tracker is configured for local markdown: `docs/agents/issue-tracker.md`, `docs/agents/triage-labels.md`, `docs/agents/domain.md`, and an `## Agent skills` block in `AGENTS.md`. There is no `CLAUDE.md`; edit `AGENTS.md` and don't create one.
2. Each of the 73 open `- [ ]` items in `plan.md` is accounted for: a ticket under `.scratch/<feature>/issues/NN-<slug>.md`, `wontfix` (in `.out-of-scope/` if it's a rejected idea), or already done in the code (cite the file). The mapping is recorded in `.scratch/plan-migration/mapping.md` (plan line → outcome).
3. ADRs exist in `docs/adr/` for the decisions that pass the three-part test (hard to reverse, surprising, a real trade-off). Everything else is left out.
4. `GLOSSARY.md` exists at the root with DevSpace's domain terms and no implementation details.
5. `plan.md` is archived (`git mv plan.md docs/plan-history.md`), with a first line saying it is archived and not maintained, and pointing to `.scratch/` and `docs/adr/`. Every reference to `plan.md` is updated (list below).

## Suggested skills (installed: `mattpocock-skills@devspace`, pinned commit 4ae2317)

- `setup-matt-pocock-skills`, for step 1. Answers: tracker **Local markdown**, **default** triage labels, **single-context** domain docs.
- `triage`, for step 2 (going through the open items with the user).
- `to-tickets`, for turning kept items into tickets with `Blocked by` edges.
- `domain-modeling` (or `grill-with-docs` if the user wants to be interviewed), for steps 3–4. Formats: its `ADR-FORMAT.md` and `GLOSSARY-FORMAT.md`.

## Steps

### 0. Safety

The working tree was clean at handoff (82 commits, no remote). Commit before starting, and consider `git tag pre-plan-migration`.

### 1. Setup

Run `setup-matt-pocock-skills`. The local template (`issue-tracker-local.md`) has no closing convention. Add one to `docs/agents/issue-tracker.md`: a finished ticket gets `Status: done` and stays in place; a rejected one gets `Status: wontfix`. "Open work" means files whose `Status:` is neither of those.

### 2. Triage the 73 open items, **with the user** (they decide keep or drop)

List them yourself with:

```bash
awk '/^### /{h=substr($0,5)} /^\s*- \[ \]/{print NR": ["h"] "$0}' plan.md
```

Line numbers below are valid only while `plan.md` is unchanged.

| Phase (lines)                               | Open | What's known going in                                                                                                                                                                                                                                                                                                                                                        |
| ------------------------------------------- | ---- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Before 9 (236)                              | 1    | Work in the **Agents repo**, not DevSpace. Probably out of scope here.                                                                                                                                                                                                                                                                                                       |
| 9 (302), 10 (342)                           | 2    | Fixture logs; named sub-agents. Check the code before keeping.                                                                                                                                                                                                                                                                                                               |
| 11 Evaluate (409, 412)                      | 2    | Blind scores; bug-triage tuning.                                                                                                                                                                                                                                                                                                                                             |
| 12 pi (439–440)                             | 2    | **No agent in `agents/` uses `"harness": "pi"`**, and pi has never had a real run (plan.md line 451). The user is weighing removing pi (`agents/pi.rs`, `agents/sandbox.rs`, `run_pi`/`pi_setup` in `run.rs`, the Harness select in `src/features/agent-editor/`). Make a `needs-triage` ticket "Remove the pi harness, or run the comparison", unless the user decides now. |
| 16 (569), 20 (841), 21 (929–930), 22 (1050) | 5    | Several compare runner agents against `agent-*.sh` scripts that Phase 24 retired. Likely `wontfix` or done; verify.                                                                                                                                                                                                                                                          |
| 24 (1155–1180)                              | 6    | Likely partly done already: `AGENTS.md` says manifests with `services` are refused and the flat files were removed. Check the code item by item.                                                                                                                                                                                                                             |
| 27 Ask about this (1323–1330)               | 8    | A real feature, so a real ticket set.                                                                                                                                                                                                                                                                                                                                        |
| 28 (1368), 29 (1449)                        | 2    | 1449 is a "The user:" item → `ready-for-human`.                                                                                                                                                                                                                                                                                                                              |
| 30 Sigrid tickets (1507–1513)               | 5    | Several are "The user:" or try-it items → `ready-for-human`.                                                                                                                                                                                                                                                                                                                 |
| 31 (1542)                                   | 1    | Try-it → `ready-for-human`.                                                                                                                                                                                                                                                                                                                                                  |
| 32 code-review fixture repo (1598–1603)     | 6    | A ticket set.                                                                                                                                                                                                                                                                                                                                                                |
| 33 Team locks (1651–1659)                   | 9    | A ticket set. Terraform already exists in `infra/team-locks/`.                                                                                                                                                                                                                                                                                                               |
| 34 Agent teams (1690–1727)                  | 12   | Step 0 (lines 1690–1691) is a spike that gates the rest: one `research`/`prototype` ticket that blocks everything else in the phase.                                                                                                                                                                                                                                         |
| 35 Backlog grooming (1861–1868)             | 5    | Mostly try-it runs → `ready-for-human`; `figma-review` (1868) is code.                                                                                                                                                                                                                                                                                                       |
| Later, maybe: container sandbox (1924–1936) | 7    | A "maybe": one `needs-triage` spec ticket, or `.out-of-scope/`. Don't expand it into 7 tickets.                                                                                                                                                                                                                                                                              |

Before keeping an item, check the code for it (the triage skill's redundancy check). The plan is known to lag the code. Copy each kept ticket's context out of its phase section; don't link back to `plan-history.md` line numbers, since agents shouldn't have to read the archive. Per `to-tickets`, avoid file paths in tickets unless they encode a decision.

Also create these tickets, which came out of this conversation:

- **Slim `AGENTS.md`** (67 KB, loaded on every turn). Its long feature paragraphs (the Code review App, pull request reviews, Pipelines, for-each) belong in module doc comments next to the code; keep the rules, stack, commands, layout and design system. `needs-triage`.
- **Split `agents/connect.rs`** into one file per service, the way `google.rs` and `sigrid.rs` already are, and **split `run::run`** (`agents/run.rs` lines ~280–1086, one 807-line function) into named steps. `needs-triage`.

### 3. ADRs

Candidates are the `Decided` lines in `plan.md`:

```bash
rg -n -i 'decided' plan.md
```

Write ADRs only for those that pass the three-part test. Likely ones:

- The runner is part of DevSpace and drives `claude -p`, not the Agent SDK and not an `agent-runner/run.sh` in the Agents repo (line 534).
- Runner agents live in DevSpace's `agents/`; scripts stay in their own repos (481).
- Pipeline definitions are files in the repo, not SQLite (480).
- `publishes` tools wait for Continue with a preview (482).
- A for-each box sits inside the same pipeline (1204).
- S3 for team locks (1642).
- Agents collaborate through sub-agents inside one run, not across runs (1680).
- From `AGENTS.md`: launchd and no cron parser; the runner as the app's own binary (`__run`), so plists point at it; a named pipe, not a socket (the 104-byte socket path limit); Phase 24's removal of services and frames; Phase 28's removal of the In Claude chat export.

Skip small product rules: Home's ordering, empty values not hiding earlier ones, and similar. `AGENTS.md`'s **Rules** section stays where it is; ADRs record why, not rules.

### 4. Glossary

Write `GLOSSARY.md` from the terms `AGENTS.md` uses. Group them:

- **The world:** client, repo, connector (and connected), logins, Claude account, default account.
- **What runs:** project, manifest, tool, runner agent, hand-written tool, App, plugin, harness, sub-agent.
- **Running:** run, runner, slot, queue, worktree.
- **Pipelines:** pipeline, pipeline run, step, gate, Continue, review (Approve, Request changes), for-each box, item, copy, lane, `publishes`, preview.
- **What a run leaves:** report, fields, refusals, reads (Before and During).
- **The app:** Needs you, private path, secret-looking key.

Watch for collisions to flag to the user. For example, "client" means a company (Chill) but a run's `client` field stores a **repo** name; "agent" means a runner agent, a sub-agent and the old manifest `kind: agent`.

### 5. Cutover

- `git mv plan.md docs/plan-history.md` and add the archive header.
- Update the references:
  - `AGENTS.md:3` ("read `plan.md` for what to build next" → the open tickets in `.scratch/`, plus `GLOSSARY.md` and `docs/adr/`);
  - `AGENTS.md:276` ("Keep `plan.md` current…" → update the ticket's `Status:`, and record hard-to-reverse decisions as ADRs);
  - `README.md:35`;
  - `infra/team-locks/README.md:3`;
  - `infra/team-locks/main.tf:1` (point to the team-locks tickets or the ADR).
- Check: `rg -n 'plan\.md' -g '!docs/plan-history.md'` returns nothing.
- Run `pnpm format` only if Prettier touches markdown here (`.prettierignore` doesn't list `.scratch` or `docs`).

## Open decisions for the user

- Remove pi now, or keep it until it's been compared?
- Keep `docs/plan-history.md`, or delete it and rely on git? There is no remote, so git history exists only on this Mac.

## Risk noted, not in scope

The repo has **no git remote**, so the whole project (~100k lines) exists only on this Mac. The user should back it up (a private remote or another backup), whatever tracker they use.
