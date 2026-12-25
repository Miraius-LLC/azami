# Tasks

## 1. Read authorized report metadata in groups

- [x] 1.1 Use a fixed eight-target limit for version 1 and add the bounded metadata request and response to the prepared wait reader. Validate route, pinned Team, allowed targets, limits and response ordering. Regenerate and verify protocol bindings.
- [ ] 1.2 Implement one current storage snapshot, registration check and Team replay per group. Reuse per-Task report authorization and live placement checks. Test both backends, denied item prefixes, request-wide failure, revoked credentials, changed live observation, and a move away and back to the original Role. On each backend commit revocation after the current snapshot is established, then verify the next snapshot rejects it. Confirm a batch never reads retained bodies and task read continues to return them.
- [ ] 1.3 Check one versus eight targets, early versus late Result, multiple groups and bounded-response handling. Before a new performance trial, preregister the fixture and measurement plan. Verify the expected PostgreSQL counts at the shared boundary and account for history rows, prepare and renewal separately.

## 2. Preserve the wait contract

- [ ] 2.1 Feed grouped pages into the ordered wait consumer. Exercise the final nonempty page, repeated empty tail polls, a newly appended report, and a verified reader replacement between pages. Check exact requested positions and ensure no consumed page is requested again within the wait.
- [ ] 2.2 Test first matching Result or Progress versus earlier and later failures, expired bodies, a supplied Progress cursor with an older Result, cancellation without a Result, and unadvanced suffix rows after a match or partial failure. Preserve the existing JSON and terminal outputs.
- [ ] 2.3 Run paused-clock checks for backoff, fairness, activity reset, overall deadline and interruption. Compare idle sleep for one, eight and more-than-eight targets with the current five-second sweep budget. Keep existing tests and update the wait guide with the distinction between consumed pages and authorization replay.
- [x] 2.4 Check the production batch loop under a paused clock with nine or more idle targets. Execute the rejection guidance in the CLI fixture and verify that Result mode suppresses consumed Progress.

## Verification evidence

The SQLite and PostgreSQL storage fixtures commit both Team closure and
Worker revocation while the initial authorization snapshot remains open.
The original read succeeds and the next rejects. The CLI fixture exercises
ordered Progress before a refusal, the rejected Task and consumed cursor,
and an early match before a later refusal. The PostgreSQL budget checks
first and continued pages. The [count record](../../../../docs/experiments/storage/task-wait-batch-counts.md)
preserves the one- and eight-target before and after counts. The
batch loop's paused-clock regression checks idle sweeps over one, eight,
nine, and seventeen Tasks. The CLI fixture executes the suggested command
after the denied Task is removed, observes the Result, and checks that
the consumed Progress is absent from both output streams. The PostgreSQL
budget rerun produced the same eight lines as the recorded fixture.

The checklist retains separate coverage for batch-specific reader renewal
between pages, encoded response truncation, the full paused-clock matrix,
and row-volume attribution. The SQL budget does not measure row volume.
