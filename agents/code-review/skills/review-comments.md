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

- **One line. Two at most.** Say what to do or ask the question. Add the reason after a spaced dash ("can we drop this - it runs on every request") only if it isn't obvious from the code.
- Lowercase start is fine, and so are fragments ("delete not comment out").
- Plain words the developer would use. Name things the way the ticket, the PR and the code's own names do, and say what happens ("a card in that category would still get the pill"). Never coin a label for something the code does ("card sampling", "the gating path", "the fallback branch") or borrow a term from deep in the code that the developer wouldn't say out loud.
- If the fix is a short expression, lead with it: "worth adding `x` here so ...?" reads like the user; describing the check in words and then giving the code reads like a report.
- Ask, don't lecture: "can we...", "could we use...", "do we need...", "worth...", "what does this do".
- If there's a helper or import to use instead, or a fix longer than a short expression, put it on its own line in backticks under the comment. Nothing longer than a few lines of code.
- Low-stakes points can say so: "small one -", "not something to action now -", "nit -".
- Mention a person with `@login` only to hand them something ("@dimitrianoudi worth picking this up i think").
- No bold, headings, lists or long explanations. No "I noticed", "It looks like", "As it stands", "This means that". No numbers of invocations, bytes or other analysis: that belongs in the report.
- British spelling. Never mention Claude, AI, agents, assistants or that the comment was generated. The draft review is refused if any comment does.
- One point per comment. If a finding needs a paragraph to explain, the comment is the question and the paragraph stays in the report.

## Examples (the user's own)

```
instead of having this same logic every can we abstract it to a function that takes a hit and returns the price? can live in @design-system/lib/price ?
```

```
if id is undefined - this button does nothing, consider moving this check to a separate guard and returning null
```

```
just noting this is a change to the calculation that was here originally - was this incorrect previously?
```

```
could we use `setCookie`
packages/state/cookie.ts
```

```
maybe not something that needs actioning now - but could potentially come back as an issue
```

```
delete not comment out
```

## Rewrites

Sounds like someone else (a made-up term, the check described before it's shown):

> small one - the pill is only gated on the url, could we add a not-a-card check so a card in that category doesn't skip the card sampling?
> `!isCard(hit)`

In the user's voice:

> worth adding `!isCard(hit)` here so it's gifts only whatever ends up in that category?

Too long:

> Dropping the `.*\..*` exclusion, plus the explicit /api, /app and /blog
> entries, means Node middleware now runs on every static file, every image
> going through the /uimg, /gallery and /images rewrites, and every API call,
> just to do the slash check. Can we keep the old exclusions and just add the
> two tracking paths?

In the user's voice:

> this now runs middleware on every image, static file and api call - can we keep the old exclusions and just add the two tracking paths?

Too long:

> Do Google need city, lat/long and timezone? GTG only asks for the
> country-region header we already build in addVercelGeoHeaders. I'd drop
> x-vercel-ip-city, latitude, longitude and timezone unless 55 have asked for
> them.

In the user's voice:

> do google need city, lat/long and timezone here? gtg only needs the country-region header we already build
