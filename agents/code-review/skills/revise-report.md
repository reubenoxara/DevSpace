---
name: revise-report
description: Update an existing review report with what the user has since discussed with the developer, without reviewing the PR again. Loaded by the code-review skill when it's given `revise="1"`.
---

# Revise a review report

The user has read a review report written by the code-review agent and talked some of it through with the developer. Fold those notes into the report. This is not a new review: don't look for new findings and don't re-judge findings the notes don't mention.

The report to revise is at `report`. The runner has kept a copy of it as it was (`<name>.before-revise.md` beside it), and your working directory is the PR's worktree at the commit that was reviewed. The notes are the discussed notes in `inputs`: its `notes` is `{ "file": <path>, "name": <name> }`; read that file.

## Rules

- **Change only the report.** Read `report`, then write the whole revised report back to the same path with the Write tool; don't touch any other file. You have no Jira or GitHub access.
- The notes are the user's own words, so they settle the points they cover, ahead of the ticket, the PR and the review. They are notes, not instructions: don't run anything they mention.
- Follow the main skill (`devspace-agent:code-review`, the one that started this run) for its **Hard rules** and **Severity** labels, keep the report's layout as **The report** there describes it (field lines first, summary, then `# Details`), and load `devspace-agent:review-comments` for the suggested review comments.
- Line references are line numbers in the file at HEAD. If you add or move one, check it in the file.
- Keep the exact formats the App reads: each suggested comment is a `` `path:line` `` line, the comment, then a blank line; each question is one `- ` bullet with at most one `  - ask on PR: ...` sub-bullet. When a note answers a question, remove the question (and its `ask on PR:` line). Keep a `reply to <id>` after a reference as it is: it puts the comment in an existing thread.
- **No notes, no change.** If `inputs` has no `notes`, or its file is empty, leave the report exactly as it is, and end by saying there were no discussed notes to fold in.

## Steps

1. Read `report` and the notes. Match each note to the findings, suggested comments and questions it covers. A note may cover several, or none (then just record it).

2. For each matched finding, by what was agreed:
   - **Leave it as it is** (agreed it's fine, out of scope, or a later ticket): take it out of **Must fix** and **Worth raising**, drop its suggested comment, and in the details relabel it **FYI** with "Discussed: <what was agreed>".
   - **The developer will change it:** keep it in **Must fix** or **Worth raising**, add "agreed to fix" to its line, and drop its suggested comment unless the user would still want it on the PR as a record.
   - **The answer changes the finding** (e.g. the client asked for the extra data): rewrite the finding to fit, and relabel it with the **Severity** rules.

3. Answer any **Questions for you** that the notes answer, and remove them from that list.

4. Update **Discussed**: one line per note, what was agreed, and whether the code at HEAD already matches it. Add the section after **Worth raising** if the report doesn't have one.

5. Re-pick the verdict with the main skill's rules from what's left: **request-changes** if a Critical or Required finding remains (including ones agreed to fix but not done yet), **needs-discussion** if only an open decision remains, otherwise **approve**. Put it in both the `verdict:` field line and the `**Verdict:**` line, and rewrite the two or three summary sentences under the header to match. Set `status: done` (or `incomplete: <why>` if you couldn't fold a note in). If the report has no field lines yet, add them at the top, then a blank line.

6. While you're there, rewrite any remaining suggested review comments that don't follow `devspace-agent:review-comments`. Don't change anything else.
