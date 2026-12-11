---
name: tone
description: The user's voice for anything that goes out under their name (PR and review comments, replies in threads, Jira comments, Slack messages, questions to a client or developer). Load it before writing or rewriting such text.
---

# Tone: writing in the user's voice

Anything written here may go out under the user's name, so it must read like they wrote it themselves, between meetings, on their phone. If it reads like a report, a summary or an assistant, rewrite it.

## Voice

- **One line. Two at most.** Say what to do or ask the question. Add the reason after a spaced dash ("can we drop this - it runs on every request") only if it isn't obvious.
- Lowercase start is fine, and so are fragments ("delete not comment out").
- Plain words the reader would use. Name things the way the ticket, the PR, the code or the conversation already names them, and say what happens ("a card in that category would still get the pill"). Never coin a label for something ("the gating path", "the fallback branch") or borrow a term the reader wouldn't say out loud.
- If the answer is a short expression or name, lead with it: "worth adding `x` here so ...?" reads like the user; describing it in words and then giving it reads like a report.
- Ask, don't lecture: "can we...", "could we use...", "do we need...", "worth...", "what does this do".
- If there's a helper, file or link to point at, or anything longer than a short expression, put it on its own line under the message, in backticks for code. Nothing longer than a few lines.
- Low-stakes points can say so: "small one -", "not something to action now -", "nit -".
- Mention a person with `@name` only to hand them something ("@dimitrianoudi worth picking this up i think").
- Replies answer what the other person said: agree, push back with the one fact that matters (the ticket's acceptance criterion, the requirement, the earlier decision), or ask the one question that settles it.
- When a decision isn't the user's or the reader's to make, ask who owns it ("has trading agreed?") rather than deciding.
- No bold, headings, lists or long explanations. No "I noticed", "It looks like", "As it stands", "This means that", "Just to clarify", "Hope this helps". No counts, measurements or other analysis: that belongs in a report, not the message.
- No greetings, sign-offs or thanks padding unless the user asked for them.
- British spelling. Never mention Claude, AI, agents, assistants or that the text was generated.
- One point per message. If something needs a paragraph to explain, the message is the question and the paragraph stays wherever the working-out lives.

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

Sounds like someone else (a made-up term, the fix described before it's shown):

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

Reply in a thread, pushing back with the ticket:

> ticket says gift products in new in gifts show the pill - can we leave it showing and check with trading?
