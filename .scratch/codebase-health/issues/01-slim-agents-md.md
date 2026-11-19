# 01: Slim AGENTS.md

**What to build:** `AGENTS.md` is about 67 KB and loaded on every turn. Its long feature paragraphs (the Code review App, pull request reviews, Pipelines, for-each boxes, Home, Config and secrets' detail) belong in module doc comments next to the code they describe. Keep the rules, stack, commands, layout, design system, testing and conventions, with one line per feature pointing at its module.

**Blocked by:** None (can start immediately)

**Status:** done

- [x] `AGENTS.md` is a fraction of its size and still states every rule
- [x] Nothing removed from it is lost: each paragraph is now a module doc comment, an ADR or the glossary

## Comments

Done 2026-11-19: `AGENTS.md` cut from 68 KB to 22 KB. Every rule kept (wording tightened, `*PASSWD*` added to match the masking code). Detail moved into module doc comments in 54 files (comments only, checked line by line), each area's section now a few lines naming its modules. Stale comments fixed on the way: `apps::mod` (UI folder), `runs::runner` (launchd), `lib.rs` (embedded service), `schedule::launchd` (repair).
