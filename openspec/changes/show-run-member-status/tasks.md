# Tasks

Design only: none of these implementation tasks has run.

## 1. Authorized ledger summary

- [ ] 1.1 Extend application status models and replay-derived rows; verify empty and eight-Member Runs, multiple Tasks, Result-before-close, cancellation, ordering and handover authorship with focused read tests.
- [ ] 1.2 Enforce row/report scope on the server; verify ordinary Member, coordinator, owning/wrong Operator, former Member and ended coordinator late-receipt cases, including absence of unauthorized serialized metadata. Promote the reviewed ADR 0004 addendum and document the visibility matrix.

## 2. Observation composition and compatibility

- [ ] 2.1 Add per-pane volatile receipt timing and identity-safe composition in server status; fake-clock tests cover snapshots, updates, duplicate reports, unrelated panes, heartbeats, stale continuity, session replacement, unknown activity and restart. Document receipt age versus provider sample age.
- [ ] 2.2 Add the optional response field and capability without changing existing fields; regenerate bindings and verify generated output. Test old-server/new-client fallback, old-client/new-server decoding, advertised-but-missing overview rejection and existing stored ledger fixtures without migrations or writes.

## 3. CLI and inspection guidance

- [ ] 3.1 Render additive JSON and localized Member rows with explicit scope, complete Task IDs and bounded report/cancellation metadata; verify the eight-Member English/Japanese fixtures, Task overflow and no observation/stale/unknown distinctions in output tests.
- [ ] 3.2 Generate only supported authorized follow-up commands; parser tests cover quoting, explicit origin, Member report reads and Operator pane inventory without inventing Operator report syntax. Update status documentation and align with group-help-by-purpose if available.
- [ ] 3.3 Add the two-canceled-Tasks scenario: prior Progress for one Member and an unreported window question for another. Verify both window locators and canceled IDs remain visible, neither Task is open, no stalled/waiting verdict appears, and unavailable evidence cannot falsely establish activity.

## 4. Integration verification

- [ ] 4.1 Run focused application/server/client/CLI compatibility checks and strict OpenSpec validation, then the workspace check once for the implementation candidate. Record actual passes, failures and skips; register any non-PostgreSQL ignored test in NON_POSTGRES_IGNORED. Use disposable fixtures, not live services or user configuration.
