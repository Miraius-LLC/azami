## 1. Admission and development reuse

- [ ] 1.1 Share admission between startup and explicit migration. Inspect the effective PostgreSQL search path, pin Ledger SQL to the selected schema, and verify the same scope under the writer lock before writing.
- [ ] 1.2 Bind the Ledger marker and external deployment record to the storage instance and exact build. Verify pending record recovery and preserve the previous pair on an unsuccessful commit.
- [ ] 1.3 Fence marker advancement and reader registration with the same writer lock and database-clock lease checks.
- [ ] 1.4 Add structured read-only inspection and validation of scoped development approvals. Document the repeatable backup, restore, and approval-draft procedure, including record invalidation for an in-place restore.
- [ ] 1.5 Add typed, localized refusals with reason-specific next commands, including read-only inspection with the same configuration.
- [ ] 1.6 Use the read-only check to capture evidence during a normal backup of an admitted source and to accept the archived record and artifact explicitly during restore verification. Require the original executable digest, restored snapshot and approved destination for same-build recovery. Record new admission without rewriting Events, command results, or migration history.
- [ ] 1.7 Use the protected durable state supplied by the reference Compose override for start and one-off migrate. Verify that missing or inaccessible state refuses an existing Ledger.

## 2. Verification

- [ ] 2.1 On both backends verify empty bootstrap, same-build restart without manual work, approved development reuse, structured inspection, and refusal of release or RC adoption of a development Ledger.
- [ ] 2.2 Verify rejection of an old Ledger behind an empty first PostgreSQL schema, a same-build copy to a different destination, a replaced file or recreated schema at the original target, and an identity-preserving restore after record invalidation. Also exercise an unapproved v0.0.2 fixture and stale target, snapshot, and approval evidence. Compare Ledger records, migration metadata, and admission state before and after refusal.
- [ ] 2.3 Exercise both race orderings between marker advancement and registration, including explicit migration. Confirm a live reader blocks the change and a stale process stays unready without adding reader or activation records.
- [ ] 2.4 Verify migration failure preserves the previous admission, no reset path exists, and diagnostics omit sensitive details. Run the workspace check and both backend suites before removing compatibility coverage.
- [ ] 2.5 On SQLite and PostgreSQL, start from an admitted RC or stable deployment and run the documented backup procedure, including record capture and disposable restore verification. Discard serving state, pass the archived artifact and generated record to the documented recovery check, then approve and start the original executable. Cover separate and in-place restore targets. Verify capture fails without source admission. Reject a different executable, stale target, changed artifact or snapshot, and missing backup evidence before writing.
- [ ] 2.6 In a disposable reference deployment, initialize with `compose run --rm server migrate`, then start and recreate the server container with that exact image and the same persistent state and database. Check owner-only permissions, readiness, and unchanged admission and Ledger records across recreation.
