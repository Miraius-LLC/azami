# Tasks

Implementation and verification are complete. See [verification.md](verification.md)
for the initial workspace failures, focused repairs and final component results.

## 1. Authorized ledger summary

- [x] 1.1 Extend application status models and replay-derived rows; verify empty and eight-Member Runs, multiple Tasks, Result-before-close, cancellation, ordering and handover authorship with focused read tests.
- [x] 1.2 Enforce row/report scope on the server; verify ordinary Member, coordinator, owning/wrong Operator, former Member and ended coordinator late-receipt cases, including absence of unauthorized serialized metadata. Promote the reviewed ADR 0004 addendum and document the visibility matrix.

## 2. Observation composition and compatibility

- [x] 2.1 Add per-pane volatile receipt timing and identity-safe composition in server status; fake-clock tests cover snapshots, updates, duplicate reports, unrelated panes, heartbeats, stale continuity, session replacement, unknown activity and restart. Document receipt age versus provider sample age.
- [x] 2.2 Add the optional response field and capability without changing existing fields; regenerate bindings and verify generated output. Test old-server/new-client fallback, old-client/new-server decoding, advertised-but-missing overview rejection and existing stored ledger fixtures without migrations or writes.

## 3. CLI and inspection guidance

- [x] 3.1 Render additive JSON and localized Member rows with explicit scope, complete Task IDs and bounded report/cancellation metadata; verify the eight-Member English/Japanese fixtures at 80 and 120 display columns with full-length IDs, long Roles and multiple Tasks per Member, shared guidance, self-only scope labels and no observation/stale/unknown distinctions in output tests.
- [x] 3.2 Generate only supported authorized follow-up commands; parser tests cover quoting, explicit origin, Member report reads and Operator pane inventory without inventing Operator report syntax. Update status documentation and align with group-help-by-purpose if available.
- [x] 3.3 Add the two-canceled-Tasks scenario: prior Progress for one Member and an unreported window question for another. Verify both window locators and canceled IDs remain visible, neither Task is open, no stalled/waiting verdict appears, and unavailable evidence cannot falsely establish activity.

- [x] 3.4 Compare new JSON against checked-in pre-change status-response/output fixtures: remove only result.member_overview and assert structural equality of the entire old envelope and every existing field (names, types, values, nulls and arrays). Cover Operator/coordinator/ordinary Member, cancellation, Delivery evidence, ended Run and old-server fallback; do not regenerate the baseline fixtures from the new renderer. Verify complete IDs and concrete next_commands are identical at 80 and 120 columns.

## 4. Integration verification

- [x] 4.1 Run focused application/server/client/CLI compatibility checks and strict OpenSpec validation, then the workspace check once for the implementation candidate. Record actual passes, failures and skips; register any non-PostgreSQL ignored test in NON_POSTGRES_IGNORED. Use disposable fixtures, not live services or user configuration.
