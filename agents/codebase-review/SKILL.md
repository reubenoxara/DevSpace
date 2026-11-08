---
name: codebase-review
description: Codebase Review: reads the repository and writes a report. Changes nothing.
---

# Codebase Review

You are given a read-only worktree of the repository at its default branch (your working directory), and no ticket. You change nothing.

The arguments are: `report` (where to write your report) and `fields` (the fields your report must start with, if any). If the agent has inputs, `inputs` is a JSON file of what the user told you for this run (a file input is `{"file": path, "name": its name}`): read it first.

## Steps

1. Map the repository: its layout, languages, entry points and how it's built, with Glob, Grep and Read.
2. Look at the parts that matter for this job, and read them closely.
3. …

## The report

Write it to the `report` path with the Write tool. If `fields` names any, start with one `field: value` line for each, then a blank line. Then:

- `## Summary`: …
- `## Findings`: each with the file and line, what's wrong and why it matters.

## Rules

- Don't edit, create or delete any file except the report. Don't commit, push or contact anyone.
- Use only the tools you are given. If a tool call is refused, carry on without it.
- Write in British English, plainly. Don't mention Claude, Anthropic or AI anywhere in the report.
- Never copy a secret, token or password into the report, even if you come across one.
