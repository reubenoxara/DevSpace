# 05: The fixture repo's other six PRs

**What to build:** the rest of the planted PRs, each a test case:

| #   | Planted                                                              | Expected           |
| --- | -------------------------------------------------------------------- | ------------------ |
| 2   | Nothing: a large tidy refactor                                       | `approve`          |
| 5   | An acceptance criterion in the description not implemented           | `request-changes`  |
| 6   | A rule in `CODING_STANDARDS.md` broken                               | `request-changes`  |
| 7   | Fine in the diff, but breaks a caller in a file the PR doesn't touch | `request-changes`  |
| 8   | A test weakened so it passes                                         | `request-changes`  |
| 10  | Fine code, but the description leaves a product decision open        | `needs-discussion` |

**Blocked by:** 04

**Status:** ready-for-human

- [ ] All ten PRs are in the test set
- [ ] A comparison over the ten runs twice running, every PR reviewed both times, and its cost estimate is close to the real cost
