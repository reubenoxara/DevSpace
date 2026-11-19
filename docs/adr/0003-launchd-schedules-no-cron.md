# Schedules are launchd LaunchAgents with fixed shapes, and there is no cron parser

Schedules are written as LaunchAgents and loaded with `launchctl`, so they fire with DevSpace closed and after a restart, with no daemon of DevSpace's own. Only the shapes launchd expresses directly are offered: every N minutes, hourly at :MM, daily, weekdays, and chosen weekdays. A cron parser was left out on purpose: it would offer expressions launchd can't represent and add a translation layer to get wrong.

## Consequences

macOS behaviour applies: calendar jobs missed while the Mac sleeps run once on wake, interval jobs don't catch up. Plists carry only `HOME`, `PATH` and `SHELL`, never secrets.
