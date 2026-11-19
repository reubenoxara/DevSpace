# 02: Split the connectors module and the runner agent's run function

**What to build:** two large pieces of the runner are hard to work on. The connectors module (about 3,500 lines) holds every service's reads in one file; split it into one file per service, the way Google's and Sigrid's already are. The runner agent's main run function is one function of about 800 lines; split it into named steps (load the client, prepare the workspace, fetch Before reads, build the command, run, collect the report, refusals and reads, clean up). Behaviour doesn't change.

**Blocked by:** None (can start immediately)

**Status:** needs-triage

- [ ] One file per connector service
- [ ] The run function reads as a list of named steps
- [ ] `cargo test` and `cargo clippy -- -D warnings` pass unchanged
