## 1. Admission and development reuse

- [ ] 1.1 Share the read-only admission decision and locked pre-write recheck between startup and explicit migration for SQLite and PostgreSQL. Persist admission with successful initialization or migration.
- [ ] 1.2 Add read-only inspection and validation of scoped Operator approvals. Document backup verification, development provenance, approval storage, and the reuse procedure.
- [ ] 1.3 Add typed, localized refusal messages and safe next commands for startup and explicit migration.

## 2. Verification

- [ ] 2.1 On both backends verify empty bootstrap, same-build restart, approved development reuse, and read-only inspection.
- [ ] 2.2 Verify an unapproved v0.0.2 fixture, an empty-but-initialized old Ledger, missing or mismatched approval, and a target or snapshot change before write. Compare records, migration metadata, and admission state before and after refusal.
- [ ] 2.3 Verify migration failure preserves the previous marker, refusal stays unready, and CLI diagnostics omit sensitive details. Run the workspace check and both backend suites before removing compatibility coverage.
