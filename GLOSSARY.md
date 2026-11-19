# DevSpace

DevSpace is a macOS app for running the developer's own scripts and coding agents for client work from one place: it finds them, runs them with guardrails, chains them into pipelines, schedules them, and shows what they did.

## The world

**Client**:
A company DevSpace does work for, such as Chill or FunkyPigeon, holding the settings its repos share.
_Avoid_: Customer, account

**Repo**:
One of a client's code repositories as DevSpace knows it (`Chill_Frontend`), with its own settings; it always belongs to one client.
_Avoid_: Client (see Flagged ambiguities), project

**Logins**:
The user's own credentials for outside services, shared by every client (Jira, Figma, Slack, Sigrid, Google).
_Avoid_: Shared settings, credentials file

**Connector**:
A service DevSpace reads from on a runner agent's behalf (Jira, GitHub, Figma, Confluence, Slack, a staging database, Sigrid, Google).
_Avoid_: Integration, MCP server

**Connected**:
A repo is connected to a connector when the user has added that service to it; a run on the repo uses only its connected services.

**Claude account**:
A Claude subscription login added to DevSpace with its token, default model and effort; runs are queued and paused per account.
_Avoid_: Login, API key

**Default account**:
The Claude account a runner agent uses when nothing more specific names one.

## What runs

**Project**:
A folder of related scripts (and hand-written agents) described by one manifest, sharing clients, config files and outputs (jira-pickup, Workflows' `chill-cms`).
_Avoid_: Workspace, Jira project (see Flagged ambiguities)

**Manifest**:
The file describing a project and what it can run, kept in DevSpace's `manifests/` and pointing at the project's own folder.
_Avoid_: Config, devspace file

**Tool**:
Something that does one job when asked: a script, or an MCP tool. An agent is never a tool; it uses tools.
_Avoid_: Calling an agent a tool (see Flagged ambiguities)

**Script**:
A tool that is a program: one in a manifest, which the user or a pipeline runs with typed inputs, or one in the tool library or a plugin, which a runner agent can ask to run.
_Avoid_: Command, job

**MCP tool**:
A tool an agent calls over MCP, such as DevSpace's connector reads (`jira_issue`, `jira_search`).
_Avoid_: Connector call

**Agent**:
A model working through a task with tools, which can call MCP tools and ask for scripts to be run. Always a runner agent, a hand-written agent or a sub-agent.
_Avoid_: Tool, bot

**Runner agent**:
An agent that is a folder in DevSpace's `agents/` (`agent.json`, a skill, sub-agents), run by DevSpace's runner with every guardrail.
_Avoid_: DevSpace agent, custom agent

**Hand-written agent**:
An agent that is its own shell script in another repo (jira-pickup's `agent-pickup.sh`, code-review's `agent-review.sh`), listed in a manifest; being retired.
_Avoid_: Legacy agent, wrapped agent

**Sub-agent**:
A named helper a runner agent hands part of its work to, inside the same run.
_Avoid_: Helper, child agent

**Harness**:
The program that runs a runner agent's model loop: Claude Code by default, or pi.

**Plugin**:
A pinned GitHub repository of skills, sub-agents and commands that runner agents can tick and the user can switch on in their own Claude Code.

**App**:
An agent with a UI of its own, built into DevSpace, such as Code review.
_Avoid_: Service, plugin

**Variant**:
A copy of a runner agent beside it, changed to be compared with the original in Evaluate.

**Version**:
A snapshot of a runner agent's files, library scripts and plugin pins, recorded on every save and run.

## Running

**Run**:
One execution of a script or an agent, from any trigger, with its output, status and history.
_Avoid_: Job, execution

**Runner**:
The DevSpace binary started in the background to carry out one run, so the run outlives the window.
_Avoid_: Sidecar, worker

**Trigger**:
What started a run: manual, schedule or tray (the menu bar).

**Slot**:
A place for an agent run on a Claude account, within Settings' limits on runs at once.

**Queued**:
An agent run waiting for a slot, or for its account's rate-limit pause to end.

**Concurrency key**:
A value built from a run's inputs; runs sharing one never overlap, whatever started them.
_Avoid_: Lock (see Flagged ambiguities)

**Team lock**:
A concurrency key held in a store the team shares, so teammates' DevSpaces don't overlap.

**Worktree**:
A git worktree of a client repo that the runner makes for a runner agent's run, in DevSpace's data folder.

**Schedule**:
A script, agent or pipeline set to run at fixed times, written as a launchd LaunchAgent.

## Pipelines

**Pipeline**:
A chain of scripts and agents defined in a file, where each step is a whole run.
_Avoid_: Workflow, orchestration

**Pipeline run**:
One execution of a pipeline, with a status per step.

**Step**:
One script or agent in a pipeline, with inputs that can name the pipeline's inputs and earlier steps' fields.

**Gate**:
A pause after a step for the user: Continue, or review.

**Continue**:
The user's go-ahead for a step that publishes, given on the pipeline run's page after the preview.
_Avoid_: Approve (that's review)

**Review**:
A gate after a runner agent's step that waits for **Approve**, or **Request changes** with feedback, which resumes the agent's session.
_Avoid_: Code review (see Flagged ambiguities)

**Publishes**:
Said of a script that writes to a service (Jira, GitHub); its step always waits for Continue.

**Preview**:
What a publishing step would do, item by item, written by an earlier dry run and shown before Continue.
_Avoid_: Dry run (that's how it's made)

**Plan**:
The writes an agent proposes for a connector to carry out after Continue (ADR-0005, not yet built).

**For-each box**:
A frame in a pipeline whose steps run once for each item of a list.
_Avoid_: Loop, sub-pipeline

**Item**:
One value of a for-each box's list.

**Copy**:
One of a for-each box's steps for one item (`triage#2`).

**Lane**:
One of several pipeline runs started together, one per value of an input, sharing a batch.

## What a run leaves

**Report**:
The Markdown a runner agent writes at the end of its run, with fields at the top.

**Fields**:
A report's named values (`verdict`, `tickets_file`), which later pipeline steps can read.

**Refusals**:
The calls a runner agent was refused during its run, shown in its Refused tab.

**Reads**:
What a run's connectors fetched: **Before** the run, from what the ticket links, and **During** it, called by the agent.

**Report incomplete**:
A succeeded run whose report's status says it didn't finish its job.

## The app

**Needs you**:
Everything waiting on the user (a paused account, a failed run, a step at a gate, refused calls, an expiring token), shown on Home and in the menu bar.

**Private path**:
A folder DevSpace never opens, lists or indexes, such as Claude logins.

**Secret-looking key**:
A setting whose name marks its value as secret (`*TOKEN*`, `*KEY*`, `*SECRET*`, `*PASSWORD*`, `*DATABASE_URL*`, `*_DSN*`), always masked.

**Client data**:
Anything about a client's work (tickets, reports, PRs, run logs), shown in the app but never sent anywhere.

## Flagged ambiguities

- **"Client" in a run's `client` field means a repo.** Runs, schedules, pipelines and test sets store a repo's name (`Chill_Frontend`) as `client`, because tools' `client` params always meant the repo. In prose, say **repo** for that value and keep **client** for the company.
- **"Agent"** means a runner agent, a hand-written agent, a sub-agent, a manifest entry's `kind: agent`, or "coding agents" in general. Always qualify it.
- **Agents are not tools**, but the code still calls them that: a manifest's `tools` list holds hand-written agents (`kind: agent`), and runner agents are listed as tools of the Agents project. In prose say **script** or **agent**, and keep **tool** for scripts and MCP tools. (Whether `kind: agent` stays is `.scratch/retire-hand-written-agents/issues/05-kind-agent.md`.) Claude Code's own tools (Read, Bash) are **Claude Code's built-in tools**.
- **"Client"** is always a company. The run field is the only exception (above); don't rename it.
- **"Project"** means a manifest's project here, but a Jira project (CDC) in ticket work. Say **Jira project** for the second.
- **"Review"** means a pipeline gate, or reviewing a pull request (code-review, the Code review App). Say **code review** for the second.
- **"Lock"** means a concurrency key, a team lock, or the lock a PR review takes on its PR's name. Say which.
