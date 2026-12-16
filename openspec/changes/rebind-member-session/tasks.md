## 1. Confirm and replace the placement

- [ ] 1.1 Supply the exact confirmation tuple through the existing coordinator picker. Show old placement, Node, target, label when present, short identity and inherited unexpired Message access. Test wrong Team or Member, copied references, changed old placement, new revision, duplicate or absent labels, and no revision or confirmation reference in Member pane list.
- [ ] 1.2 Use the enrolled-create observation guard through COMMIT and verify coordinator, enrollment, old absence and new binding under the writer. Test reconnect and session swap at the final check, Node revocation in both orders, incomplete or unknown old observations, and guard release after commit or rollback, on SQLite and PostgreSQL.
- [ ] 1.3 Version the same-Member placement transition and use it for placement Event lookup and replay. Test old proof on reads and writes, a new Prepare against a stale binding after A→B→A, current proof after an explicit new rebind, and unexpired private Message access with other Members and expired bodies still denied. Test the Ledger reader gate and any changed protocol bindings.

## 2. Continue open Tasks within the original lineage

- [ ] 2.1 Link a changed-destination successor only under explicit rebind, using the existing root and evidence checks. Test atomic old-offer fencing versus admission and cancellation, no-admission or legacy evidence, exact definitive non-submission, SessionMismatch, abandonment, unresolved input, and a Report before successor admission.
- [ ] 2.2 Verify same-ID replay, repeated rebind, replacement deferral followed by ordinary same-destination recovery, and a return to an earlier target. Require one current lineage head, no separate root and no new admission on retired offers.
- [ ] 2.3 Test genuine original Receipts before and after rebind, including Worker reconnect, stale or mismatched correlation, and contradictions with recorded definitive non-submission. Require evidence to remain on its original Delivery ID.
- [ ] 2.4 In disposable fixtures verify rebind after restart for real Codex and as a recipient for Claude Code. Run the core observation case with a provider that supplies no Herdr labels. Verify retained Member and Task IDs, expected Delivery dispositions, private Message access and refusal of unverified windows.
