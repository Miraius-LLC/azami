# Tasks

## 1. Read authorized report metadata in groups

- [ ] 1.1 Advertise the batch visit limit in shared preparation and add the bounded metadata request and response to the prepared wait reader. Validate route, pinned Team, allowed targets, limits and response ordering. Regenerate and verify protocol bindings.
- [ ] 1.2 Implement one current storage snapshot, registration check and Team replay per group. Reuse per-Task report authorization and live placement checks. Test both backends, denied item prefixes, request-wide failure, revoked credentials, changed live observation, and a move away and back to the original Role. Confirm a batch never reads retained bodies and task read continues to return them.
- [ ] 1.3 Check one versus eight targets, early versus late Result, multiple groups and bounded-response handling. Before a new performance trial, preregister the fixture and measurement plan. Verify the expected PostgreSQL counts at the shared boundary and account for history rows, prepare and renewal separately.

## 2. Preserve the wait contract

- [ ] 2.1 Feed grouped pages into the ordered wait consumer. Exercise the final nonempty page, repeated empty tail polls, a newly appended report, and a verified reader replacement between pages. Check exact requested positions and ensure no consumed page is requested again within the wait.
- [ ] 2.2 Test first matching Result or Progress versus earlier and later failures, expired bodies, a supplied Progress cursor with an older Result, cancellation without a Result, and unadvanced suffix rows after a match or partial failure. Preserve the existing JSON and terminal outputs.
- [ ] 2.3 Run paused-clock checks for backoff, fairness, activity reset, overall deadline and interruption. Compare idle sleep for one, eight and more-than-eight targets with the current five-second sweep budget. Keep existing tests and update the wait guide with the distinction between consumed pages and authorization replay.
