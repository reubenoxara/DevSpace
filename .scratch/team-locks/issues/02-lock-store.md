# 02: The team lock store

**What to build:** a lock store behind a trait (take, renew, release, read), with a fake for tests, and the S3 implementation:

- One object per key, `locks/<sha256 of the key>.json`: holder, pipeline name, key, taken, renewed, expires, pipeline run id. Nothing else.
- Take: `PUT` with `If-None-Match: *`; an existing released or expired lock is taken with `If-Match: <ETag>`, so only one teammate wins.
- Renew and release: `PUT` with `If-Match`. Release writes `released: true` rather than deleting.
- Calls through curl with `--aws-sigv4` and the key on stdin, as the connectors do: no AWS SDK or new crates. `expires` is compared with S3's `Date` header, not the Mac's clock.

**Blocked by:** 01

**Status:** ready-for-agent

- [ ] The trait, the fake and the S3 store, with tests on the fake (two takers, expired takeover, lost ETag)
- [ ] An ignored test against a real bucket
