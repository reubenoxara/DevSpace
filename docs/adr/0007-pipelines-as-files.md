# Pipeline definitions are files in the repo; their runs are in SQLite

A pipeline is a JSON file in `pipelines/`, committed and shared like agents and manifests, and edited by the Pipelines page with a version check (a file changed since it was opened is a conflict). Pipelines were first stored in SQLite; they moved to files (2026-11-05) so they're reviewed, versioned and shared with the code. Pipeline runs and their steps stay in SQLite, each with a copy of the definition it ran.
