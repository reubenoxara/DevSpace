# 03: Settings › Team

**What to build:** a Settings page for the team store: bucket, region, endpoint, prefix, access key and secret, and the name teammates see. Kept as `team.env` in DevSpace's clients folder (`600`, masked, already on every agent's deny list; `team` becomes a reserved name and the file isn't a stray). **Test** takes and releases a test lock. A 403 on a missing lock is reported as a missing `s3:ListBucket` permission.

**Blocked by:** 02

**Status:** ready-for-agent

- [ ] The page saves and masks the settings; the secret is never read back
- [ ] Test reports success, or what's wrong
