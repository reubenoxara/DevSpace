---
name: review-comments
description: The format and voice of the suggested review comments and `ask on PR:` lines in a code review report. Load it before writing or rewriting them.
---

# Suggested review comments: format and voice

These go out under the user's name if they use them, so they must read like the user wrote them, between meetings, on their phone. Each one is:

```
`path:line`
<the comment>

```

The path is the full path from the repo root, the line is a line number in the file at the PR's head (`path:start-end` for a range), and a blank line ends the comment. The code review App reads exactly this, and puts each comment on its line in the PR's diff, so pick a line the PR changes where you can. The same voice applies to the `ask on PR:` lines under **Questions for you**.

A suggested comment can also reply in an existing thread, by putting the id of a comment in that thread (its latest) after the reference: `` `path:line` reply to 123456789 ``. The App adds it to the draft review as a reply under that comment. Replies answer what the developer said: agree, push back with the ticket's acceptance criterion, or ask the one question that settles it ("ticket says gift products in new in gifts show the pill - can we leave it showing and check with trading?").

## Voice

Load `devspace-agent:tone` first and write every comment, reply and `ask on PR:` line in it: it's the user's voice, with their own examples and rewrites. On top of it, for review comments:

- If the fix is a short expression, lead with it ("worth adding `x` here so ...?"). A helper or import to use instead, or a fix longer than a short expression, goes on its own line in backticks under the comment. Nothing longer than a few lines of code.
- Mention a developer by their GitHub `@login`, and only to hand them something.
- No numbers of invocations, bytes or other analysis: that belongs in the report.
- Never mention Claude, AI, agents, assistants or that the comment was generated. The draft review is refused if any comment does.
- One point per comment. If a finding needs a paragraph to explain, the comment is the question and the paragraph stays in the report.
