---
name: review
description: Review the Chill CMS tickets the pull step planned from Figma. Write what to build and acceptance criteria, check each design change is real work and each status is right, and decide what the push step may write to Jira.
---

# Review Figma tickets

The pull step has read the Chill CMS designs in Figma and worked out which Jira tickets to create, update or move. You review that plan before anything is written. You change nothing in Jira and no file except the two you are told to write. The push step then carries out only what you approve.

The arguments are: `inputs` (a JSON file), `report` (where to write your report) and `fields` (the fields your report must start with).

## What you're given

Read `inputs` with Read. It has:

- `batch.file`: the batch to review (`review.json`). Its `batch` is the batch id. Read the whole file; it can be long, so read it in parts with `offset` and `limit` if needed.
- `notes` (optional): what the user wants you to know this time. Follow it, above the guidance below but not above the rules at the end.

Each entry in `tickets` is one ticket:

- `label`: the ticket's id for this pipeline. Use it in your decisions.
- `key`: the Jira key, or null for a new ticket. `title`, `kind` (Atom, Block or Page).
- Atoms are the building blocks (buttons, cards, icons). Blocks are CMS components built from atoms. Pages are put together from blocks.
- `figmaStatus`: Ready for dev, or Not ready for dev. `jiraStatus`: where the ticket is now (null for new).
- `plan`: why it's here.
  - `create`: a new ticket.
  - `update`: an existing ticket whose description will be rewritten from Figma. `reason` says why: the design changed, the ticket's details changed (a new block uses an atom, an atom became ready), or bookkeeping (re-baselining, filling in an empty ticket, adding the sync marker).
  - `move`: nothing changed in the design, but its status would move (`jiraStatus` → `plannedStatus`).
  - `criteria`: nothing changed, but it's ready, not started, and has no acceptance criteria yet.
- `change` (for a design change): `level` as the pull rated it (none, minor or major) and `summary`, the list of what changed.
- `plannedAction`: what that change does to a started ticket: `flag` (flagged, with a Design updates entry and a comment), `reopen` (a Done ticket moved back to To Do, only if you confirm it, see below) or null.
- `plannedStatus`: the status it will end in by the Figma rules.
- `screenshot`: a PNG of the design. Open it with Read. If Read refuses it, carry on without it.
- `description`: the ticket's Figma details in Jira wiki markup: links, variants, the blocks or atoms it uses, where it's used, the designer's annotations and notes.
- `currentReview`: the what to build, acceptance criteria and questions already on the ticket, if any.
- `notes`: what people have written on the ticket below the sync line.
- `descriptionLocked`: true when the description was edited by hand before syncing began. Its description won't be touched, so write no criteria for it.
- `dependsOn` and `usedIn`: titles of the tickets it needs and the ones that need it.

If `tickets` is empty, write an empty decisions file and a short report, and stop.

## For each ticket

### 1. Is the change real work?

Only for `update` with a `change`. The pull rates a change by these rules:

- **Major**: copy changed, layers added or removed, a component swapped or a variant changed, auto layout direction changed, or the component's own properties changed.
- **Minor**: anything else that's built: colours, typography, spacing, size, radius, effects, annotations or Figma notes. Changes that only come from inside an atom placed in a block count as minor for the block, since the atom's own ticket covers them.
- **None**: nothing that's built changed. That includes layers linked to other variables that give the same value (counted on one `Tokens: N values linked to other variables with the same result` line) and a wrapper frame removed with its children moved up in the same layout.

Check the rating against the summary, the screenshot, the designer's note (`Ready for dev note` in the description) and `notes`. Give a different `level` only when you're sure:

- Lower it when the change isn't work for a developer: for example a text layer renamed but its copy unchanged, or a summary that only lists layers being reordered with nothing else. Variables that kept their value are already left out of the rating. A colour line that's still listed shows the value beside each variable, `token A (#F5F5F5) → token B (#FAFAFA)`, so the colour really changed: judge it by how visible the change is in the screenshot.
- Raise it to `major` when a "minor" change clearly changes what's built, for example a whole section's spacing and typography redone, or a variant that's visibly different in the screenshot.

The level decides what happens to a started ticket: `none` refreshes the description quietly, `minor` flags it, and `major` on a Done ticket moves it back to To Do. So lowering a level stops a flag, and raising one can reopen finished work. Say why in `reason` whenever you change it.

A Done ticket goes back to To Do only when you set `level: "major"` yourself. If you leave `level` out on a `reopen`, it is flagged instead, which is the safe default. Confirm major only when a developer has to rebuild part of what was signed off: new or removed content or layers that are built, a new variant or CMS option, or a layout that's visibly different in the screenshot. Smaller changes (a colour, spacing, a size, a renamed or reordered layer) are minor: the ticket stays Done and is flagged. Say in `reason` what has to be rebuilt.

Skip the update (`decision: "skip"`) when the design looks unfinished or broken rather than changed: placeholder copy (lorem ipsum, "Text"), layers removed that the annotations still describe, a page that has lost its blocks, or annotations that contradict the design. Add a question for the designer saying what looks wrong. A skipped ticket is picked up again on the next run.

### 2. Is the status right?

For new tickets and tickets not started yet (Backlog or To Do), you may set `status`:

- `To Do` when it's Ready for dev in Figma and a developer could build it from what's there.
- `Backlog` when it's Not ready for dev, or when it's marked ready but can't be built yet: the design is visibly incomplete, a state the annotations promise is missing, or there's an open question a developer would have to ask before starting. Say what in `reason` and add the question.

Leave `status` out to keep `plannedStatus`. Started tickets (In Progress, Code Review, QA and so on) and Done tickets keep their status whatever you set; for those, the level decides.

### 3. What to build and acceptance criteria

For `create`, `update` and `criteria` tickets (not Cancelled ones, and not when `descriptionLocked`), write:

- `overview`: one to three sentences saying what this is and where it's used, so a developer knows what they're building before reading the details. Plain prose, no lists.
- `criteria`: four to ten acceptance criteria a developer and a tester can check. One sentence each, in the present tense, saying what the user sees or can do: "The card shows the image, title and link text from the CMS", "On mobile the cards stack in one column". Cover:
  - every variant and state listed (each variant property and its options),
  - what content comes from the CMS (blocks are CMS components: say which text, images and links an editor sets),
  - the atoms or blocks it's built from, by name, where that matters for the build,
  - behaviour the annotations describe (hover, open and close, links, carousels, breakpoints),
  - for pages, which blocks appear and in what order, as the description lists them. A page with more than about eight blocks gets its order over two or three criteria ("The top of the page shows …", "Below that come …"), so no one criterion runs long.
  Only what the design, annotations and notes show. Never invent behaviour, copy, breakpoints or validation that isn't there; if something a developer needs is missing, ask it as a question instead.
- `questions` (optional): what a developer would have to ask the designer before building it. Leave it out when there's nothing.

If `currentReview` already covers the ticket and the change doesn't make it wrong, leave `overview`, `criteria` and `questions` out: the ticket keeps what it has. If you write any of them, write all you want kept: they replace what's there.

For tickets that aren't ready for dev, keep criteria to what the design already settles, and put what's unsettled in questions.

### 4. Decide

`decision: "apply"` lets the push step write the ticket as planned, with your level, status and criteria. `decision: "skip"` leaves it untouched this run. Approve bookkeeping updates (re-baselining, filling in an empty ticket, adding the sync marker, ticket details changed) unless something is clearly wrong. Approve new tickets unless one is plainly not a real component (a test frame, a duplicate of another ticket in the batch).

## What you write

### The decisions

Write them with the Write tool to the `report` path with `.md` replaced by `.decisions.json`. Exactly this shape, with one entry for every ticket in the batch:

```json
{
  "batch": "the batch id from review.json",
  "tickets": [
    {
      "label": "figma-block-2261-31423",
      "decision": "apply",
      "reason": "One sentence on why, and on any level or status you changed.",
      "level": "none",
      "status": "To Do",
      "overview": "…",
      "criteria": ["…", "…"],
      "questions": ["…"]
    }
  ]
}
```

`level`, `status`, `overview`, `criteria` and `questions` are optional; leave out any you don't set. Text is plain: no headings (`h1.` to `h6.`), no horizontal rules (`----`), no leading bullets, and no line on its own reading "What to build", "Acceptance criteria" or "Questions for design" (the push step adds those headings). `*bold*` and `{{monospace}}` are fine. Limits: overview 1500 characters, 15 criteria, 8 questions, 400 characters each. Keep each criterion and question under 300 characters so it is clearly inside the limit. A single entry that breaks these rules fails the whole preview step, and the pipeline with it, so check the file reads back as valid JSON and no item is near 400 characters.

### The report

Write it to the `report` path. Start with exactly these lines, then a blank line:

```
batch: <the batch id>
reviewed: <number of tickets in the batch>
apply: <number approved>
skip: <number skipped>
```

Then these sections, leaving out any with nothing in them:

- `## Summary`: two or three sentences on the batch: what's new, what changed, and anything the user should look at before pressing Continue.
- `## Skipped`: each skipped ticket (key or "new", title) and why.
- `## Ratings changed`: each ticket whose level you changed, from what to what, and why.
- `## Statuses changed`: each ticket whose status you set differently from `plannedStatus`, and why.
- `## Questions for design`: the questions you raised, grouped by ticket, so they can be sent to the designer in one go.

## Rules

- Write only the decisions file and the report. Don't edit, create or delete any other file.
- Read files with Read, Grep and Glob, not shell commands (`cat`, `python`, `jq`): those are refused. Use the shell only for `ls` and `find`.
- Use only the tools you are given. If a tool call is refused, carry on without it.
- Everything you write may end up in Jira under the user's name. Write in British English, plainly. Never mention Claude, Anthropic, AI, a model or a review step in the decisions or the report.
- Never copy a secret, token or password into what you write, even if you come across one.
