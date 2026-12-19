## 1. Establish and verify the baseline

- [x] 1.1 Build SQLite 0020 and PostgreSQL 0016. On each backend compare normalized tables, types, defaults, constraints, indexes, triggers, function bindings, sequence behavior, and seed rows with a clean database created from the preceding chain. Exclude its old minimum-generation metadata table and retain the Event registry and Reader leases.
  For Stage 3 of `use-code-enrollment-only`, repeat this comparison on
  both backends using the [baseline design](design.md#compare-the-cutover-schema).
  Verify that `azami_enrollment_retired_static` starts empty. Perform
  consecutive backup resets that retire A and then B, reopen the Ledger,
  and verify that later resets reject both IDs. Drop the successful
  COMMIT response for a reset and confirm that retrying with its current
  replacement in the completed-reset state returns success without
  changing registrations or retirement history a second time.
- [x] 1.2 Replace the incremental startup planner with locked classification and atomic baseline initialization. Bind the effective PostgreSQL database and schema for migration, all runtime pool connections and reconnects, and trigger references. Keep the SQLite remaining deadline, PostgreSQL estimate check, existing timeout diagnostics and guidance for previous Ledgers.
- [x] 1.3 On both backends and both entry points, exercise empty initialization and matching reopen. Refuse previous history, unrelated objects, incomplete history and schema, checksum mismatch, and an otherwise matching history with broken trigger/function or required structure and missing seed rows. Include matching startup with legitimately changed seed values. Compare schema, rows, history, and sequence state before and after refusal. On each backend, start with valid matching history, omit the required runtime table `azami_report_content` from the fixture, and require unchanged refusal from startup and explicit migration.
- [x] 1.4 On PostgreSQL, test the default path with an accessible role-named schema containing a previous Ledger and an empty `public`. Startup and explicit migration refuse with both schemas unchanged. Also test a missing explicit schema with a valid Ledger later in the search path, conflicting history names in both `pg_temp` and another schema with the intended history present and with it missing from a nonempty intended schema, and new pool connections after startup including an unverified connection refusal. Run a normal Task write on a separate runtime connection and Team create, rename and end to exercise name reservation and release. Compare both schemas' DDL, rows, history and sequences. Only the intended schema receives the expected successful writes.
- [x] 1.5 On both backends, exercise a successful fresh startup after a lock wait within the budget. Verify expiry during the lock wait and after DDL starts and before commit. Require an awaited rollback and no partial schema, rows, or history from a separate connection. Preserve PostgreSQL estimate refusal. Verify competing initializers converge to one history entry. Exercise locked reclassification after an injected unconfirmed result with an empty and an already committed destination. These fixtures model outcomes without dropping a COMMIT reply on the transport.

## 2. Verify existing supported operations on the new baseline

- [x] 2.1 On both backends verify the current keyed writers commit Events and ranges atomically, including rollback. Reopen and retry an exact ID to obtain the original result and range without duplicating the Task or Report. Test eligible Task reoffer separately under its existing fences. For changed actor, changed intent, and a deliberately missing result range, assert refusal and unchanged Event count.
- [x] 2.2 Exercise Report v2 body and retention, including expiry while the Report metadata remains readable. Rebuild projections from Events and verify reconstructed state, Team create, rename and end, and the next Event allocation after restoring a backup.
- [x] 2.3 Verify matching Windows generation-only and no-observation Worker connections keep their capability limits. Exercise a supported non-Unix read such as authenticated Operator `team show`, and preserve refusals for unavailable seated operations.
- [x] 2.4 Align startup documentation and the cutover guide with the baseline contract. Apply the preceding startup guard's scope clarification and archive its qualified delta before applying and archiving this change's baseline and replay requirements. Run the workspace checks, PostgreSQL checks, and OpenSpec strict validation for the implementation.

The Worker generation-only and no-observation cases passed against the
Server router on both databases. An existing Windows CLI build reporting
`4a57e906` with a dirty source tree ran authenticated Operator `team show`
against the baseline Server `a83cc6ae` on both isolated databases.
The preceding startup guard was archived before the baseline requirements
and replay amendment were applied to the consolidated Run Ledger spec.
The implementation archive does not record approval to deploy.

## 3. Decide daily deployment separately

- [x] 3.1 Rehearse the cutover and rollback with isolated destinations. Verify the old backup opens and its history is readable with the original build, the new target is empty before startup, and both deployments remain independently recoverable. Record verification separately from mainline integration.
  The isolated rehearsal used the pre-baseline build `3758357f` and the
  baseline build `0d904a56`. On SQLite and PostgreSQL 19, both restored
  copies passed authenticated Team reads with their respective builds.
  A fresh initialization recorded exactly the baseline version, the new
  build refused the restored old Ledger, and the restored baseline allocated
  subsequent Event sequences. The rehearsal seeded synthetic Team history.

- [ ] 3.2 Obtain maintainer approval for the daily deployment window, effective destination, and rollback point. Follow the migration plan from stopping writes and resolving original IDs through backup verification, Ready, first Client code enrollment at the new origin with local administrator approval, Complete and saved credential selection, an authenticated Operator read, Worker registration, seating, and Task/Result and Message checks. Rehearse rollback in order. Stop new work, reconcile uncertain operations with the new build and original IDs, document any unresolved work and obtain acceptance under the [cutover guide](../../../../docs/operations/upgrade-v0-0-3.md#roll-back-deliberately), verify the new Workers, Server, and automatic restarts have stopped, preserve the new Ledger and client state separately, verify the original deployment and connections, then resume there.
