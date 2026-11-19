# DevSpace owns client settings, as clients with repos

Client settings live in DevSpace's data folder (`clients/`, folder `700`, files `600`), not in each tool's `.env` files: `logins.env` for the user's own logins, a folder per **client** (a company, such as Chill) with what its repos share, and a file per **repo** in it. A repo always belongs to a client. Values resolve logins, then client, then repo. One store means one place to edit, one set of masking rules, and a folder every agent can be denied; the tools' own files were imported, never changed.

## Consequences

A run's, schedule's or test set's `client` field holds a **repo** name (`Chill_Frontend`), not a client's, because tools' `client` params always meant the repo. Flat files from the older layout are named as strays and never read.
