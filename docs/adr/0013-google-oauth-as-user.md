# Google reads use OAuth as the user, with a read-only token apart from the write token

Google Sheets and Docs are read with an OAuth client in Oxara's Google Cloud project, consented to by the user, so access is exactly the user's. Two tokens come from it: a **read-only** refresh token in DevSpace's logins for the connector (its test read refuses a token that can write), and a **write** token for the one sheet sync, kept in the Workflows scripts' own `.env`, which never reaches an agent or DevSpace's clients. Reads are limited to files the ticket links or the client lists; Drive search is left out because it would reach every client's files.

## Considered options

- **A service account**: Workspace may block its keys, and every sheet would have to be shared with a robot.
