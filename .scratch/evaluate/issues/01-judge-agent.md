# 01: A judge agent that grades test tickets' expectations

**What to build:** Evaluate scores comparisons automatically (cost, turns, time, refusals, report fields against the expected answer) and by the user's blind ratings. A test ticket can already carry `expectations` ("names the component", "doesn't propose a schema change"), but nothing grades them. Add an optional judge agent that grades each finished run against its test's expectations and shows the grade per version beside the other scores.

Design points already settled:

- It's optional and asked for per comparison, because it costs money; it supports the blind verdict, never replaces it.
- It grades from the run's `stream-json` log and report, in skill-creator's `evals.json` / `grading.json` shape (as `addyosmani/agent-skills` grades its skills).
- The log is fenced as untrusted data in the judge's prompt.
- A run that didn't finish cleanly gets no grade.

Still to design: how the judge's grades map back to versions in the results, and how its cost is shown before the comparison starts.

**Blocked by:** None (can start immediately)

**Status:** needs-triage

- [ ] A comparison can be started with the judge on or off, with its estimated extra cost shown first
- [ ] Each cleanly finished run is graded per expectation (met / not met, with a reason)
- [ ] The comparison's results show the judge's grade per version beside the automatic scores and the blind ratings
- [ ] The log reaches the judge fenced as untrusted data; a test checks it
