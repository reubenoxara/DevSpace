# 01: Try the plugin session-start line, then keep or drop it

**What to build:** when a plugin is switched on **In Claude Code**, DevSpace's copy of it carries one `SessionStart` hook of DevSpace's own that prints `<name> (<commit>) loaded from DevSpace`. Nobody has checked what that line looks like in a real session. Install a throwaway plugin whose only hook prints a `systemMessage` (with the CLI, from a temporary marketplace), start a new session in a terminal and in the Code tab, note what each shows, uninstall it, and keep or drop the hook.

The agent can't do this: installing into the user's own Claude Code is a change to its own setup. The hook stays on until this is decided (a constant in the Claude Code plugin module; `false` drops it).

**Blocked by:** None (can start immediately)

**Status:** ready-for-human

- [ ] What a terminal session and the Code tab show is noted here
- [ ] The hook is kept, or the constant set to `false` and `AGENTS.md`'s plugin rule updated
