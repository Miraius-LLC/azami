## 1. Establish and verify the baseline

- [ ] 1.1 Build SQLite 0020 and PostgreSQL 0016. For each backend, create a clean database from the preceding chain and another from the baseline. Compare normalized tables, columns and defaults, constraints, indexes, triggers and functions, sequence behavior, and initial rows. Exercise Team name allocation and release and Event allocation after restore.
- [ ] 1.2 Replace the incremental startup planner for this cutover with locked classification and atomic initialization. Pin the effective PostgreSQL target for inspection and SQLx history access. Keep the SQLite remaining deadline, the PostgreSQL estimate check, and the existing timeout diagnostics. Report guidance for previous Ledgers.
- [ ] 1.3 On both backends and through startup and explicit migration, exercise empty initialization and matching reopen, and reject previous history, unrelated objects, incomplete history and schema, and checksum mismatch. Compare schema, rows, and history before and after every refusal. On PostgreSQL, place same-named objects in a second schema and verify an unsuitable or unresolvable intended schema cannot borrow them or change either schema.
- [ ] 1.4 On both backends, hold the lock and exercise a successful fresh startup after release within the permitted budget. Verify a lock wait beyond the deadline stays unready. Inject expiry after DDL starts and before commit, and verify the caller awaits rollback and a separate connection observes no partial schema, seed rows, or migration history. Preserve the PostgreSQL estimate-refusal case. Verify competing initializers produce one history entry.

## 2. Verify existing supported operations on the new baseline

- [ ] 2.1 On SQLite and PostgreSQL, reopen a Ledger after recording a representative command. Verify recovery with the original Command ID, actor, and intent, then check the same ID with changed actor, changed intent, and a deliberately missing result range. Assert refusal and unchanged Event count for each negative case.
- [ ] 2.2 Verify matching Worker connections in the existing Windows generation-only and no-observation modes. Confirm each retains its capability limits and the Server serves the normal matching workflow.
- [ ] 2.3 Align startup documentation and the cutover guide with the baseline contract. Use the existing refusal diagnostics, update the preceding startup guidance for the cutover, and run the workspace checks, PostgreSQL checks, and OpenSpec strict validation.

## 3. Decide daily deployment separately

- [ ] 3.1 Rehearse the cutover and rollback using isolated destinations and matching artifacts. Verify the old backup opens with the old build, the new target is empty before startup, and both deployments remain independently recoverable. Record verification separately from the mainline integration.
- [ ] 3.2 Obtain maintainer approval for the daily deployment window and target. Follow the migration plan to resolve uncertain work, stop writers, preserve and verify the old deployment, switch to the new baseline, and check the matching workflow before resuming work.
