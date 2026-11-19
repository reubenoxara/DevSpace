# DevSpace runs no services and loads no frames; a tool that needs a page is an App

Manifests could once declare long-running services (code-review's review UI) shown in an iframe. They were removed (2026-11-08), once the Code review App replaced the only service, and the window's CSP became `frame-src 'none'`. A tool that needs a UI of its own is now an **App**: React pages built into DevSpace, using the App kit to start its agents and tools through the normal run rules. A manifest with `services` is refused with a line saying so.

## Considered options

- **Keep services for future tools**: about 1,400 lines with nothing to run, and an iframe that needs the CSP opened to localhost.
