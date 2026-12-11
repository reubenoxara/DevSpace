# Shared skills

Each `<name>.md` here is a skill every runner agent gets, as `devspace-agent:<name>`, unless the agent has its own `skills/<name>.md`, which wins. Only lowercase names with dashes are skills, so this README isn't one.

## `tone.md`: your voice

`tone.md` is how anything an agent drafts for you should sound: review comments and replies (code-review), PR replies and commit messages (pr-fix), PR titles and descriptions (jira-pickup) and Jira comments (backlog-groom). They load it before writing anything that goes out under your name.

The one here is one person's voice, written from their own messages. To make yours, ask Claude to read what you've actually written and describe it. In a Claude chat with your Gmail and Slack connected, and with `gh` signed in (in Claude Code) for GitHub:

> Read what I've written myself over the last few months: emails I sent, my Slack messages (channels and DMs), and my review comments and replies on pull requests (`gh search prs --commenter=@me`, then each PR's review comments). Leave out anything I forwarded, pasted or quoted from someone else.
>
> Then write `tone.md`, a skill named `tone` that an agent loads before writing anything that goes out under my name. Describe how I write, not how I should write: how long my messages are, how I start them, how I ask for things, the words and fillers I use and never use, how I push back, spelling and punctuation. Add 6 to 10 of my real messages as examples, with any client names, people and private details changed, and 3 or 4 rewrites showing a message that doesn't sound like me next to how I'd say it. Keep it under 150 lines.

Check it reads like you, trim anything that's really a one-off, then save it as `tone.md` here, keeping the front matter (`name: tone` and the description).

This folder is shared through git, so `tone.md` is everyone's who uses this copy of DevSpace. If you share it with someone, agree whose voice it holds, or keep yours on a branch of your own.
