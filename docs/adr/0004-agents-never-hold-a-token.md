# Agents never hold a token

A runner agent never sees a Jira, GitHub, Figma, Slack, Sigrid, Google or database credential. The runner fetches what the ticket or PR links before the run, and during it the agent's only MCP server is DevSpace's connector process (`__connector`), which reads the token from the client's settings for one request and offers the agent **read calls only**. Every secret-looking variable is scrubbed from the commands an agent runs, and DevSpace's clients folder and the home folder's logins are on every agent's deny list.

Agents read untrusted text all the time (ticket descriptions, PR bodies, review threads), so an agent must be assumed steerable; one with a token or a write call could be steered into using it. Writes are made only by DevSpace after the user approves them (ADR-0005).
