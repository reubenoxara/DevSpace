# 02: Tune bug-triage over three rounds of comparisons

**What to build:** bug-triage tuned with Evaluate: three rounds, each a comparison of variants on its test set with blind verdicts, and the winning version marked **Use for clients**. bug-triage has no test set yet; the strongest one is built from closed tickets whose outcome is known (the fix that merged, the final estimate), with expected `size` and `cause`.

This needs real runs, client tickets and the user's blind ratings, so it's the user's.

**Blocked by:** None (can start immediately)

**Status:** ready-for-human

- [ ] bug-triage has a test set of 3–5 or more tickets with expected answers
- [ ] Three comparison rounds run, each blind-rated
- [ ] The winning version is marked Use for clients
