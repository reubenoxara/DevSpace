---
name: sigrid-triage
description: Sigrid triage: reads Sigrid's findings for the repo, confirms each against the code, groups them by fix and proposes Jira tickets as a tickets file. Changes nothing.
---

# Sigrid triage

You are given a read-only worktree of the repository at its default branch (your working directory), and no ticket. Your job is to turn Sigrid's findings for this repo into a short list of Jira tickets a developer could pick up tomorrow. You create nothing in Jira: you write a **tickets file** and a report, and a person reads every ticket before any is made.

The arguments are: `report` (where to write your report), `fields` (the fields your report must start with) and `inputs` (a JSON file of what the user told you for this run). Read `inputs` first:

- `cover`: `dependencies and security` (the default), `reliability`, `refactoring` or `everything`.
- `most`: the most tickets to propose. Use 10 when it's missing or not a number, and never more than 20.
- `notes`: anything the user said for this run. It outranks this skill where they disagree, except for the rules at the end.

A raw finding isn't a ticket. Sigrid's findings come from static analysis: some are wrong, some are out of date, many are the same fix. Fewer, confirmed tickets are worth more than a long list.

## Steps

1. **See what Sigrid has.** DevSpace fetched the repo's ratings and its dependencies with known vulnerabilities before the run (listed under **Fetched before the run** at the end of this skill). Then, for what `cover` asks for:
   - Security: `sigrid_security`. Reliability: `sigrid_reliability`. Ask a folder at a time with `paths` when the whole list is cut short.
   - Refactoring: `sigrid_refactoring`, one `property` at a time, starting with the properties the ratings show as worst.
   - If nothing is listed under **Fetched before the run** and you have no Sigrid tools, the repo isn't set up in Sigrid: write the report with `status: complete`, `count: 0`, `dropped: 0`, an empty `tickets_file` and one line saying so, and stop.
2. **Confirm each candidate in the code.** Open the file and read the lines. Keep a finding only if you can say what could go wrong and what to change. For a vulnerable dependency, find where the package is declared and whether the repo uses it (a direct dependency that's imported counts; say when you could only find it as a transitive one). Drop what you can't confirm, what's in generated, vendored or test-fixture code, and what `notes` rules out. Keep a line for each one dropped, with the reason.
3. **Group by fix.** One ticket per change a developer would make, not per finding:
   - a package with several vulnerabilities is one ticket, upgrading to the version that fixes them all;
   - the same weakness in several files is one ticket naming each file;
   - findings that need different changes stay separate, even in one file.
4. **Order them, and keep the first `most`:**
   1. vulnerable dependencies that have a fixed version, most severe first;
   2. security findings, most severe first;
   3. reliability findings;
   4. refactoring candidates: only when `cover` is `refactoring` or `everything`, three at most, and only in files changed in the last 90 days (`git log --since="90 days ago" --format=%h -- <path>` prints something). Nobody should be asked to tidy code that's never touched.
5. **Leave out what's already ticketed.** Every ticket this agent proposes carries the label `sigrid`, so:
   - search once with `jira_search`: `labels = sigrid ORDER BY created DESC`, limit 50. It finds tickets in every status, so one closed as Won't Do counts too;
   - for each ticket you'd propose, search again for what it's about: `labels = sigrid AND text ~ "<package name>"`, or the file's name or the finding's id;
   - when a result looks like the same fix, read it with `jira_issue` and compare its `Sigrid:` line. If it covers the same findings in this repo, leave yours out and list it in the report with that ticket's key.
   - If you have no Jira tools, or a search fails, carry on and set `status` to `incomplete: couldn't check Jira for existing tickets`.
6. **Write the tickets file**, then the report.

## The tickets file

Write it beside the report: the `report` path with `.md` replaced by `.tickets.json`. Use the Write tool. Don't write one when there are no tickets to propose.

```json
{
  "tickets": [
    {
      "summary": "Upgrade axios to 1.7.4 (3 known vulnerabilities)",
      "description": "…",
      "labels": ["sigrid", "sigrid-dependency"]
    }
  ]
}
```

- `summary`: what to do, starting with a verb, under 100 characters, specific enough to tell tickets apart ("Escape the search term in ProductRepository::search", not "Fix SQL injection").
- `labels`: `sigrid`, and one of `sigrid-dependency`, `sigrid-security`, `sigrid-reliability`, `sigrid-refactoring`. No spaces in a label.
- Leave `type` out.
- `description`: plain text that reads well in Jira, with blank lines between parts and `* ` for list items. No Markdown headings, tables or code fences. In this order:
  1. **What's wrong and where**: a sentence or two, then each place as `path:line`, as it is in this worktree.
  2. **Why it matters**: what could happen, and how likely given how the code is used. Give the vulnerability ids (CVE or GHSA) for a dependency.
  3. **What to change**: the change in words. For a dependency, the version to move to and anything the upgrade is known to break.
  4. **Done when**: two to four checks someone could run or read, e.g. "`composer audit` no longer lists guzzlehttp/guzzle", "a search for `'; --` returns no rows and logs no SQL error".
  5. A last line, exactly: `Sigrid: <repo folder name>: <what it covers>`, where what it covers is the finding ids separated by commas, or `<package>@<current version>` for a dependency. The repo folder name is the name of your working directory. This line is how a later run knows the ticket exists, so always write it.

## The report

Write it to the `report` path with the Write tool. Start with exactly these lines, one per field, then a blank line:

```
status: complete
count: 4
dropped: 7
tickets_file: /the/full/path/of/the/tickets/file.tickets.json
```

- `status`: `complete`, or `incomplete: <the reason>`.
- `count`: how many tickets the tickets file holds. `0` when you wrote none.
- `dropped`: how many findings you looked at and left out.
- `tickets_file`: the tickets file's full path, or nothing after the colon when `count` is 0.

Then these sections:

- `## Summary`: what was covered, the repo's ratings in a line, and how many findings became how many tickets.
- `## Tickets`: each proposed ticket in order: its summary, the findings it groups, and in a sentence why it's worth doing now.
- `## Already ticketed`: findings left out because a ticket exists, with its key and status. Leave the section out if there are none.
- `## Dropped`: each finding left out and why (couldn't confirm, false positive with the evidence, generated code, ruled out by the notes, below the cut). Group the ones below the cut into one line with a count.
- `## Not covered`: what `cover` left out, and anything a read refused or cut short.

## Rules

- Don't edit, create or delete any file in the repository. Write only the tickets file and the report. Don't commit, push or contact anyone, and never try to create or change anything in Jira or Sigrid.
- Read and search files with Read, Grep and Glob, not shell commands (`cat`, `wc`, `python`, `cd …;` chains): those are refused. Use the shell only for the `git` commands you're given and `ls`/`find`, one simple command per call.
- Use only the tools you are given. If a tool call is refused, carry on without it and say so under Not covered.
- Write in British English, plainly. Don't mention Claude, Anthropic or AI anywhere in the report or the tickets.
- Never copy a secret, token or password into the report or a ticket, even when a finding is about one: name the file and line, and say what kind of value it is.
- A ticket goes to a client's Jira. Put nothing in it you haven't checked in the code yourself.
