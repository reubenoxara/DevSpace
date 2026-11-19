# 02: Decide what replaces agent-ticket.sh

**What to build:** `agent-ticket.sh` is an interactive run that turns an idea into a Jira ticket, with the user answering prompts in the PTY. When the hand-written tools leave the manifests it goes too, so either it gets a runner agent (which can't write to Jira itself: it would write a ticket file that a `publishes` tool creates after Continue, as **Tickets from a plan** does), or the user decides it isn't needed.

One of the four gaps that keep the hand-written agents in DevSpace.

**Blocked by:** None (can start immediately)

**Status:** needs-triage

- [ ] The user decides: replace it, or drop it
- [ ] Replace: an idea becomes a ticket through a runner agent and a publish step, with a preview
