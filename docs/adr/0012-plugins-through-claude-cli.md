# Plugins reach the user's Claude Code only through `claude plugin`, from a local marketplace

A plugin's **In Claude Code** switch installs it at user scope with Claude Code's own CLI, from a marketplace folder DevSpace builds in its data folder (named `devspace`). DevSpace never writes to `~/.claude` itself, never runs anything in a plugin, and leaves hooks and MCP servers out unless the user lets them in for that commit. Claude Code stays in charge of its own settings, and an install can be undone with Claude Code's tools alone.

## Considered options

- **An "In Claude chat" export** of skills as zips for claude.ai: built (2026-11-11) and removed (2026-11-13), because uploading by hand after every update was too much friction. Plugins are for Claude Code only.
