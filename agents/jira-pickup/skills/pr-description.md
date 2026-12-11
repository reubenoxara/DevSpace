---
name: pr-description
description: The format and the user's voice for a pull request's description. Read when writing the PR description in step 7.
---

# PR description: format and voice

The PR goes out under the user's name, so it must read like the user wrote it.
Write the body to the `prFile` path (step 7 of the skill) in exactly this
shape. Don't write a title or the ticket link: the publish step adds the title
(`<branch> - <prTitle>`) and the `Link to Ticket:` line above it.

```
<cause of the issue: 1–3 short sentences, no heading>

### Whats changed
- <change>
- <change>
```

- **First paragraph:** for a bug, the real cause in plain words. For a feature,
  one or two lines on what it adds and why. No heading.
- **Whats changed:** short bullets, one per change. Name a file or function only
  when it helps the reviewer find it.
- **Only what this PR does.** No "not fixed here", follow-ups, open questions or
  parts of the ticket you didn't do. Either fix it in this PR or leave it out of
  the description; put it in the report for the user instead.
- **No screenshot or recording section.** You can't capture one; the user adds
  it if they have one.

Keep the heading exactly `### Whats changed`, including the spelling.

## Voice

Load `devspace-agent:tone` first: it's the user's voice. A PR description follows it, with these differences for its format:

- Short and plain. A dev talking to other devs on the team, not a write-up.
- Lowercase bullets are fine, and so are fragments ("pass country id header").
- No intro, no sign-off, no "This PR…".
- No test evidence, risk analysis, "Door" or "Blast Radius" sections. Those go
  in the report for the user, not the PR.
- No bold, tables or diff blocks. Inline `code` for names is fine, sparingly.
- British spelling.
- Never mention Claude, AI, agents, assistants, or that anything was generated.

## Examples (the user's own)

```
Blank cards added from the PDP have no saved editor state. Going to the editor from the basket used the edit flow, which passed an undefined `stateKey` to Printess as the template so it failed to load

### Whats changed
- edit flow only uses the saved `stateKey` if the item has one, otherwise loads the product template like a new card
- digital gift card fields still get passed through on the template path
- added a test for `generateAttachParams` covering blank basket cards
```

```
Sign Out returned 200 OK but never cleared the session, so users couldn't sign out or create a second account

### Whats changed
- Sign Out was being statically prerendered so the cached response was stale, made it dynamic
```

```
Editor dialogs each had their own overlay handling, so they couldn't stack or be opened from non react code

### Whats changed
- editor dialogs (confirmation, calendar hook, size upgrade, upload progress) now use the shared dialog stack
- moved the dialog store logic out of `useDialog` into a wrapper hook so non react code (printess) can use the same system
```
