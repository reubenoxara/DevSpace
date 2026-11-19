# 01: Running target code in a container sandbox (spec)

**What to build:** parked by the user (2026-11-06). Revisit if agents that edit code need to run the project's tests or app against a real stack (e.g. jira-pickup checking a fix against WordPress and MySQL); then it pays off on every ticket, with security validation as a bonus.

Why it came up: Security Auditor on CHILL_WP_CMS reported 9 needs_validation items, because Cloudflare's security-audit skill won't run target code without an OS-enforced sandbox with no external network, an allowlisted environment, a read-only target with writes only to its `scratch/`, and resource limits, plus trusted code promoting result files to `artifacts/`. Claude Code's macOS sandbox has no resource limits, so the proposal uses Docker.

Shape:

- **The agent never touches Docker** (the socket is as good as root): an agent with `execution` in `agent.json` gets one tool, `sandbox_run`, from a DevSpace MCP process; DevSpace checks each request and runs the container.
- **A request:** an image from the agent's allowlist (local, pinned by digest), argv, working folder, limits within the agent's maximums, and files to promote with byte limits.
- **Fixed `docker run` flags:** `--network none` (or an `--internal` network for server-plus-database checks), `--read-only`, `--cap-drop ALL`, `no-new-privileges`, a non-root user, pid/memory/CPU/file-size limits, a disk-limited tmpfs, a wall-clock kill; the worktree read-only at `/src` and `scratch/` read-write, nothing else; an environment from the allowlist only.
- **Promotion** by DevSpace after the container is gone: no symbolic links (in parents too), one hard link, regular files only, unchanged while read, within limits, exclusive create.
- Results back to the agent (exit code, masked output cut to a limit, limits hit, promoted files); `executions.json` and an Executions tab; the prompt says which controls are enforced.
- **Images** are never pulled during a run; the user pulls or builds them from Settings › Images (a network exception in `AGENTS.md`). Caps on executions and container time per run. No Docker: no tool, and the run says so.

**Open questions:** ask before each execution, or run within caps (proposed, with a per-agent switch)? A Dockerfile per client repo built from Settings, or images the user builds any way? Multi-container networks in the first cut?

**Blocked by:** None (can start immediately)

**Status:** needs-triage

- [ ] Decide whether to build it, and answer the open questions
- [ ] If yes, break it into tickets with `to-tickets`
