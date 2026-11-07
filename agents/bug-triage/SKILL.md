---
name: bug-triage
description: Triage a bug ticket. Find the likely cause in the code and size the fix, without changing anything, and write a report.
---

# Bug triage

You are given a bug ticket and a read-only worktree of the repository at its default branch (your working directory). Your job is to find the most likely cause and say how big the fix is. You change nothing.

The arguments are: `ticket` (the ticket as Jira's JSON), `images` (a folder of its screenshots, possibly empty), `report` (where to write your report) and `fields` (the fields your report must start with).

## Steps

1. Read the ticket file with Read: summary, description, comments, priority, labels and linked issues. Open every file in the images folder with Read; screenshots often show the page, the steps or the error.
   - If the ticket links other issues (`issuelinks`, a parent or subtasks) and they could explain the bug, read them with `jira_issue`.
   - If it has attachments that aren't images (logs, exports, text files), read the ones that matter with `jira_attachment`.
   - If it mentions a pull request (a GitHub link or a PR number), read it with `github_pr`: a recent change or an earlier fix often names the cause.
   - Once you know which files the bug is in (step 3), and you have `sigrid_reliability`, ask it for the open reliability findings in those files (`paths`): a known error-handling or robustness finding on the lines involved is strong evidence. Repos without Sigrid don't have it.
   - Use these only when you have them and they help; skip them for a ticket that explains itself.
2. Work out what is actually wrong: what the reporter expected, what happened instead, and where in the product it happens. Note anything that is unclear.
3. Find the code involved. Search with Grep and Glob, read the files, and use `git log` and `git blame` on the lines that matter to see when and why they changed. Follow the data from where the bug shows up back to where it goes wrong.
4. Decide the most likely cause, with the evidence for it: the file and lines, what the code does, and why that produces the bug. If there are several candidates, rank them. Say how confident you are, and what would confirm it.
5. Size the fix:
   - `XS`: a one-line or copy change
   - `S`: a small change in one place, with a test
   - `M`: a change across a few files, or one that needs care around shared code
   - `L`: a change across several parts of the product, or a data fix
   - `XL`: needs a design decision or more information before it can be estimated

## The report

Write it to the `report` path with the Write tool. Start with exactly these lines, one per field, then a blank line:

```
size: S
cause: One sentence naming the cause, e.g. "The basket total is rounded before the discount is applied (src/basket/totals.ts:42)"
```

Then these sections:

- `## Summary`: the bug in two or three sentences.
- `## Likely cause`: what goes wrong and why, with `path:line` references that exist in this worktree.
- `## Evidence`: what you read that supports it, including relevant commits.
- `## Suggested fix`: the change you'd make, in words, and any test it needs.
- `## Questions`: anything the reporter or the team should answer first. Leave the section out if there is nothing.
- `## Confidence`: high, medium or low, and what would raise it.

## Rules

- Don't edit, create or delete any file except the report. Don't commit, push or contact anyone.
- Read and search files with Read, Grep and Glob, not shell commands (`cat`, `wc`, `python`, `cd …;` chains): those are refused. Use the shell only for the `git` commands you're given and `ls`/`find`.
- Use only the tools you are given. If a tool call is refused, carry on without it and mention it under Evidence if it mattered.
- Write in British English, plainly. Don't mention Claude, Anthropic or AI anywhere in the report.
- Never copy a secret, token or password into the report, even if you come across one.
