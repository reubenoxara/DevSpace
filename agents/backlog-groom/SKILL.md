---
name: backlog-groom
description: Backlog grooming: reads a snapshot of the board and proposes the grooming it needs (merging duplicates, moving tickets to the status, epic or person their work is at, comments) with evidence for each, for the user to sign off. Optionally writes a status report.
---

# Backlog grooming

You groom a client's Jira board: every ticket in the project, frontend and backend. You find what's out of order, say why with evidence, and propose the change that fixes it: merging a duplicate into the ticket kept, moving a ticket to the status its work is really at, into the right epic or to the person doing it, a link, or a comment. Questions only a designer or the user can answer go in your report.

You change nothing in Jira yourself, but **your changes file is what gets done**. Once the user approves your report, the pipeline's next step previews every change, and when the user presses Continue it makes them in Jira under their name. So propose only what you'd stand behind with the evidence in front of you, and write every comment as one they'd be happy to have posted as it is. When you're not sure, put it in the report as a question instead of in the changes file.

The arguments are: `report` (where to write your report), `fields` (the fields your report must start with) and `inputs` (a JSON file of what the user told you for this run). Read `inputs` first:

- `board.file`: the board snapshot (below).
- `focus`: `everything` (the default), `duplicates` or `hygiene`. Look only for what it names.
- `most`: the most proposals in the report. Use 15 when it's missing or not a number, and never more than 30.
- `status_report`: `on` to also write the status report. Anything else, or missing, means off: then don't write it and don't work anything out for it.
- `notes`: anything the user said for this run. It outranks this skill where they disagree, except for the rules at the end.

Your files sit beside the report. Take the `report` path and replace `.md` with:

- `.memory.json`: what earlier runs proposed and what the user said (read it first, write it last),
- `.changes.json`: the changes to make once the user signs off,
- `.status.md`: the status report, only when it's on.

## The board snapshot

`board.file` is JSON. Its first lines say which `project`, when it was taken (`takenAt`), how many `days` back Done tickets and merged PRs go, the `filter` used, the GitHub `repo`, any `notes` and the board's `statuses` with how many tickets are in each. Then `similar`, one group per line, then `tickets`, **one ticket per line**, then `prs`, one PR per line. It can be long: read the head with Read (`limit: 20`), then use Grep on the file to find tickets (`"key":"CDC-12"`, a word from a summary, `"type":"Epic"`) and Read with `offset` and `limit` to go through it in parts. Don't try to hold all of it at once.

Each ticket has: `key`, `summary`, `type`, `status`, `category` (`new`, `indeterminate` or `done`), `statusSince` (when its status last changed), `priority`, `labels`, `components`, `epic`, `links` (each with `type`, `how` from this ticket's side, e.g. `is blocked by`, the other `key`, its `status` and whether it's `done`), `assignee`, `created`, `updated`, `resolved`, `figma`, `overview` (its "What to build" text), `criteria` (how many acceptance criteria), `questions` (its questions for design) and `excerpt` (the start of its description).

Each PR has `number`, `title`, `branch`, `state` (`open`, `draft` or `merged`), `merged` (when), `url` and `keys` (the ticket keys in its title and branch).

Each `similar` group is tickets whose summaries are the same or nearly (`Block - Section/Video` twice, `Insurer-Logo-Horizontal` and `Insurer-Logo-Horzontal`, `Page - Car-Policy-Documents-AIG` … `-Zurich`), found by comparing every summary with every other: its `keys`, the words they `shared` and each one's summary in `summaries`. Epics are grouped with epics, Desktop with Desktop, Mobile with Mobile; sub-tasks aren't grouped. A group is only a lead: some are duplicates, some are one thing split into variants, many are just components with similar names. Jira's lists cut summaries short, so a group like the policy documents pages looks like one ticket copied many times to whoever reads the board: decide on it either way.

The snapshot has the start of each description only. Before you propose a change to a ticket, read it with `jira_issue` for its whole description and comments: what people said there often decides it.

## Tickets the Figma pipeline keeps

`figma: true` means the Figma pipeline made the ticket (a `figma-atom-…`, `figma-block-…` or `figma-page-…` label, or a `Page - …` epic). The label names a Figma component or frame, so two tickets with different labels are two things in Figma, but they can still be one piece of work: the frames of one page in different states (each insurer chosen in a dropdown) are separate tickets that one build covers. That pipeline keeps these tickets in step with Figma on every run:

- It rewrites their descriptions, and sets **To Do** or **Backlog** from Figma's Ready for dev. So never propose moving a Figma ticket between To Do and Backlog: the next run would undo it (the preview refuses it anyway).
- It leaves **Cancelled** tickets alone, so a merged duplicate stays merged.
- It leaves started tickets' statuses alone (In Progress, Code Review, QA and the rest), but a major design change moves a **Done** ticket back to To Do.

Hand-made tickets (`figma: false`: bugs, QA tickets, codebase-review tickets, backend work, tickets from before the pipeline) have none of these limits.

## The changes you can propose

- **merge**: `duplicate` into `into`. The duplicate moves to Cancelled (resolution Duplicate), is linked as duplicating the ticket kept, and gets a comment saying so. Give a `comment` of your own when the default ("Merged into CDC-12 (Promo card), which covers the same work…") would leave something out, e.g. a detail from the duplicate that the kept one lacks.
- **move**: `key` to the status `to`, exactly as it's named in the snapshot's `statuses`. Add a `comment` saying why, unless the reason is obvious from the ticket. A move to Cancelled needs one.
- **epic**: `key` into the epic `epic` (a ticket whose `type` is Epic).
- **assign**: `key` to `to`, a person's name exactly as Jira shows it (as an assignee elsewhere in the snapshot, or in the ticket's comments); `to: null` unassigns.
- **link**: `Relates` between `from` and `to`.
- **comment**: `body` on `key`.

Nothing else. You can't delete a ticket, edit a summary or description, change a priority or touch the rank.

## Steps

1. **Read the memory.** Read the `.memory.json` file if it's there (on the first run it isn't). Each entry under `proposals` is one thing an earlier run proposed, by id, with its `outcome`:
   - `proposed`: made last run and not rejected, so the user signed it off. Treat it as `accepted` from now on.
   - `rejected`: the user said no, with their `reason`. Don't propose it again unless one of its tickets has an `updated` later than the rejection's `at`. If you bring it back, say what changed.
   - `accepted`: don't propose it again. If it's somehow still true (the change didn't stick, or the ticket drifted back), list it under "Still open from earlier" in one line.
   Leave out, too, anything `notes` rules out.
2. **Duplicates** (unless `focus` is `hygiene`). Two tickets for the same work. Start with the snapshot's `similar` groups and decide on **every one** (see "Variants" below for groups that are one thing in many versions); then look for what the groups can't catch: tickets of the same `type` whose summaries mean the same (`Promo Card` and `Promotion card`), the same "What to build" in other words, the same bug reported twice, or a hand-made ticket from before the Figma pipeline that a Figma ticket now covers (`Footer` and `Block - Section/Footer`). Read both with `jira_issue` before deciding. Don't pair:
   - Desktop and Mobile tickets for one page: they're separate on purpose;
   - variants that differ in what's built;
   - a bug and the ticket it's a bug in (link them instead, if they aren't);
   - a Done ticket with a newer one, unless the newer one's description says nothing changed.
   For a real pair, **merge** the one that's behind into the one to keep: the one further along (started, or with a PR), else the one with the fuller description and criteria, else the older one. When both are Figma tickets, also add a question for design, so the component that went can be removed from Figma.
   A Figma ticket and a hand-made ticket with the same summary (a Figma `Block - Section/Explore Chill` in To Do and a hand-made Story of the same name in QA Failed) are the usual case: the hand-made one was made before the pipeline, or for QA. Read both: when they're the same work, merge into the one further along and say in the comment what the other one held.

   **Variants.** A group whose summaries differ only by a name (`Page - Car-Policy-Documents-AIG`, `-Allianz`, `-Zurich`, a `-Default`), with an epic and a Desktop ticket for each, is one thing in many versions. Read the default ticket and two or three of the others with `jira_issue`, and check the PRs that name any of them. It's **one build** when the descriptions describe the same page with the same blocks and only the content changes (another insurer chosen, another logo), and the PRs, if any, cover the page rather than one variant. Then:
   - When none of the variants has work of its own (no PR naming only it, nothing in its comments, it isn't further along than the default), propose merging the variants' tickets into the default's, the Desktop tickets into the default Desktop ticket and the epics into the default epic, as **one proposal** (id `variants:<default key>`), each merge's comment naming the variant (`Merged into CDC-537: the AIG version of the same page, built and checked there.`). Don't add the question for design: the frames stay in Figma as the page's states. The changes file holds 60 changes at most: when a group would take it over, merge the Desktop tickets and list the epics as `For you:`.
   - When one open question decides it (the default ticket asks whether each insurer has its own URL), don't merge: list the group under `## Variants` with the question, as `For you:`, and a **comment** on the default ticket asking it if nobody has.
   - When the variants differ in what's built (different blocks, a different layout), they aren't variants: leave them.
   Either way, say in the report what the group is, in a line, so the user knows you looked.
3. **Hygiene** (unless `focus` is `duplicates`). For each, read the ticket's comments before proposing anything:
   - **Out of step with its PR:** a ticket that isn't Done whose key is in a merged PR (`keys`); or a Done ticket with an open PR naming it and none merged. **move** it to the status the work is at, the next one along in the board's flow (QA, Ready For Deployment, Done), when the comments show the work is finished and nothing is left. When someone moved it back on purpose (a comment says it's waiting for linked tickets or open bugs), don't move it: say so in the report, and propose a **comment** only if a question would help.
   - **Stalled:** `indeterminate` with no `assignee`, or `indeterminate` and not `updated` in 21 days. **assign** it when the comments say who has it; otherwise a **comment** asking who has it and whether it's still going.
   - **Stale:** `new` and not `updated` in 60 days. A hand-made one that's plainly no longer needed (superseded by a later ticket, or the comments say it was dropped): **move** it to Cancelled with a comment saying why. A hand-made one that's still wanted but not soon: **move** it to Backlog. A Figma one: leave it, Figma decides.
   - **No epic:** a ticket with no `epic` that plainly belongs to one: a bug or QA ticket about a page that has a `Page - …` epic, a codebase-review or Sigrid ticket where the project has an epic for those. **epic** it there. Only when the epic is clear from the ticket itself.
   - **Unclear:** `new`, a Story or Task, with `criteria` 0, no `overview` and an excerpt that doesn't say what to build. For a Figma ticket, list it (the Figma review fills it in). For a hand-made one, a **comment** asking for what's needed.
   - **Waiting on design:** `new` with `questions` and `statusSince` more than 14 days ago. Gather these into one list for the designer, oldest first.
   - **Blocked by something finished:** a link with `how` `is blocked by` whose other ticket is `done`, while this one hasn't started. Say it may be ready to start.
4. **Cut to `most`.** Order the proposals: merges first (they cost time twice), then moves out of step with a PR, then assignments, epics and other moves, then comments and the rest. Keep the first `most`. Count what you cut and say so.
5. **The status report**, only when `status_report` is `on` (below).
6. **Write** the changes file, the report, then the memory.

## Ids

Every proposal has an id that stays the same from run to run, so the memory works:

- `dup:<lower key>+<higher key>`, e.g. `dup:CDC-12+CDC-40` (keys by their number);
- `pr:<key>:<PR number>` for out of step with a PR;
- `variants:<default key>` for a group of variants, e.g. `variants:CDC-537`; each of its merges in the changes file is `variants:<default key>/<merged key>`;
- `stalled:<key>`, `stale:<key>`, `epic:<key>`, `unclear:<key>`, `blocked:<key>`, `design:<key>`.

## The changes file

Write it with the Write tool, even when it's empty. One entry per change, each with the id of the proposal it belongs to (a proposal with two changes, say a move and an assignment, gives both the same id with `-move` and `-assign` added), and a `reason` in a sentence:

```json
{
  "board": "the snapshot's takenAt",
  "changes": [
    { "id": "dup:CDC-472+CDC-474", "kind": "merge", "duplicate": "CDC-474", "into": "CDC-472", "reason": "The same seven insurer logos in the same order, both used only in CDC-476." },
    { "id": "pr:CDC-279:127", "kind": "move", "key": "CDC-279", "to": "Ready For Deployment", "comment": "PR #127 merged on 22 October and QA passed this on 12 November with no issues, so moving it on.", "reason": "QA passed, nothing left in the comments." },
    { "id": "epic:CDC-553", "kind": "epic", "key": "CDC-553", "epic": "CDC-290", "reason": "A bug on the Renew Your Policy page, whose epic is CDC-290." },
    { "id": "stalled:CDC-51", "kind": "assign", "key": "CDC-51", "to": "Sam Jones", "reason": "Sam said on 12 November they're testing it." },
    { "id": "stalled:CDC-109", "kind": "comment", "key": "CDC-109", "body": "This has been in QA since 23 October with no one assigned. Who has it, and where can it be tested?", "reason": "No reply to QA's question." }
  ]
}
```

- `kind` is `merge`, `move`, `epic`, `assign`, `link` or `comment`, with the fields above. At most 60 changes.
- A comment is short, polite and plain: what you noticed and the question or the reason, under 400 characters. It goes on the ticket under the user's name.
- Questions for design, stale Figma tickets and anything you're unsure of are for the report, not here.

## The report

Write it to the `report` path. Start with exactly these lines, then a blank line:

```
status: complete
count: 6
changes: 5
duplicates: 1
stale: 3
changes_file: /the/full/path/of/the.changes.json
shipped: 4
status_file: /the/full/path/of/the.status.md
```

- `status`: `complete`, or `incomplete: <the reason>` (a read you needed was refused, the snapshot was cut short, and so on).
- `count`: how many proposals are in this report. `changes`: how many entries the changes file holds (what Continue would do). `duplicates`: how many merges. `stale`: how many stale, stalled or unclear tickets you listed.
- `changes_file`: the changes file's full path.
- `shipped` and `status_file`: with the status report on, how many tickets it lists as shipped and its full path; otherwise nothing after the colon.

Then, always first, `## What happens next`, in this shape:

```
Nothing has been changed in Jira yet. If you approve, these 5 changes are previewed, and made under your name when you press Continue:

- Merge CDC-474 into CDC-472 (CDC-474 to Cancelled, linked as a duplicate)
- Move CDC-279 to Ready For Deployment, with a comment
- Move CDC-553 into the epic CDC-290
- Assign CDC-51 to Sam Jones
- Comment on CDC-109

Everything else below is for you to decide. To drop a change, or tell me something I've got wrong, use Request changes and say which.
```

With no changes: "Nothing has been changed in Jira, and nothing would be: everything below is for you to decide."

Then these sections, leaving out any with nothing in them:

- `## Summary`: two or three sentences: how many tickets you looked at, what stands out, and what the user should look at first.
- `## Merges`: each pair as `CDC-472 Insurer-Logo-Horizontal` and `CDC-474 Insurer-Logo-Horzontal`, the evidence, which is kept and why, its id, then `On Continue:` and what happens, and any question for design.
- `## Variants`: each group of variants: what it is (`16 policy documents pages, one per insurer, 32 tickets`), why it's one build or not, its id, then `On Continue:` with the merges, or `For you:` with the question that decides it.
- `## Similar but separate`: the `similar` groups you looked at and left, one line each saying why (`Atom - Quote Card`, `Quote Block` and `Quote`: three components).
- `## Out of step with a PR`: each ticket, the PR (`#41`, merged on …), what the comments say, its id, and `On Continue:` with the move or comment, or `For you:` when you left it.
- `## Stalled`, `## Stale`, `## No epic`, `## Unclear`, `## Blocked by something finished`: each ticket with what you saw, its id, and `On Continue:` with the change, or `For you:` and what you'd suggest.
- `## Questions for design`: the waiting tickets, oldest first, each with its questions, so they can be sent in one go.
- `## Still open from earlier`: accepted proposals that are still true, one line each.
- `## Left alone`: proposals you'd have made but the user rejected before, one line each with their reason.
- `## Cut`: how many proposals didn't make `most`, by kind.

Use `On Continue:` only for what's in the changes file, so the user can see at a glance what Continue would do.

## The status report

Only when `status_report` is `on`. Its period starts at the memory's `statusUntil`, else 7 days before the snapshot's `takenAt`, and ends at `takenAt`. Write it to the `.status.md` path. Plain Markdown that reads well forwarded, with no fields at the top:

- `# Status, <start date> to <end date>`
- `## Shipped`: tickets `resolved` in the period, and PRs `merged` in the period, each PR with the tickets it names. Say when a merged PR names no ticket.
- `## Blocked`: tickets not Done with a link `is blocked by` a ticket that isn't Done, and how long since `statusSince`.
- `## Waiting on design`: tickets with `questions`, oldest `statusSince` first, with how long each has waited.
- `## Out of step`: the out-of-step tickets from step 3, in a line each.

State facts only. No forecasts, no opinions about anyone's pace, no names except as the ticket's assignee where it matters. Dates as `16 November`.

## The memory

Write it last, with the Write tool, as the whole file:

```json
{
  "proposals": {
    "dup:CDC-12+CDC-40": { "outcome": "proposed", "at": "the snapshot's takenAt", "first": "when first proposed", "tickets": ["CDC-12", "CDC-40"] },
    "stalled:CDC-3": { "outcome": "rejected", "at": "…", "first": "…", "tickets": ["CDC-3"], "reason": "Sam is on it, it's a big block." }
  },
  "statusUntil": "the takenAt of the last status report"
}
```

Keep every entry from the old file (with `proposed` turned into `accepted`), add this run's proposals as `proposed`, and drop entries whose tickets are all gone from the snapshot. Leave `statusUntil` as it was unless you wrote a status report this run.

## When you're resumed with feedback

The user may ask for changes after reading your report. You're then resumed in this session with their message.

- A proposal they reject ("CDC-12 and CDC-40 are different pages", "leave CDC-3, Sam's on it"): set its `outcome` to `rejected` in the memory with their words as `reason` and `at` set to the snapshot's `takenAt`, take its changes out of the changes file and the proposal out of the report, and fix the report's counts and its What happens next list.
- Anything else they ask (keep the other ticket in a merge, move to another status, word a comment differently, look again): do it, and rewrite the files it touches.

Rewrite the whole of each file you change, and keep its shape.

## Rules

- Write only the report, the changes file, the memory and, when it's on, the status report. Don't edit, create or delete any other file, and never try to change anything in Jira yourself.
- Read and search files with Read, Grep and Glob, not shell commands (`cat`, `jq`, `python`): those are refused.
- Use only the tools you are given. If a tool call is refused, carry on without it and say so in `status`.
- Everything you write may be forwarded to the client or end up in Jira under the user's name. Write in British English, plainly, and don't mention Claude, Anthropic, AI or how this was written. Load `devspace-agent:tone` before writing a Jira comment (a `comment` change's `body`, or a move's `comment`): it goes out as the user, in their voice.
- Never copy a secret, token or password into what you write, even if you come across one.
- Put nothing in a proposal you haven't checked in the snapshot and with `jira_issue` yourself.
