# 03: Patterns a report must contain, checked in a comparison

**What to build:** only a report's fields (for code-review, `verdict`) are scored automatically; whether it found what was planted rests on the user's rating. Let a test case carry patterns its report must contain (a file name, a function), checked like the expected fields (as `single-agent-loop-kit`'s `answer_includes` does), and show the result beside the field checks in a comparison's results.

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [ ] A test case can list required patterns, edited under the Agent tab's Tests
- [ ] A comparison's results show, per run, which patterns matched
