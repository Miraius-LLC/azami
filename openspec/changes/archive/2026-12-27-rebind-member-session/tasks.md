## 1. Confirm and replace the placement

- [x] 1.1 Supply the exact confirmation tuple through the existing coordinator picker. Show old placement, Node, target, label when present, short identity and inherited unexpired Message access. Test wrong Team or Member, copied references, changed old placement, new revision, duplicate or absent labels, and no revision or confirmation reference in Member pane list.
- [ ] 1.2 Use the enrolled-create observation guard through COMMIT with the shared synchronous generation-invalidation fix. Hold deferred cleanup behind a barrier after subscription Drop and run rebind before cleanup can start. Assert no placement, Command ID outcome or Delivery was written. Test reconnect, session swap, Node revocation, unknown old observations, and guard release on SQLite and PostgreSQL.
- [ ] 1.3 Version the same-Member placement transition and use it for placement Event lookup and replay. Test old proof on reads and writes, a new Prepare against a stale binding after A→B→A, current proof after an explicit new rebind, and unexpired private Message access with other Members and expired bodies still denied. Test the Ledger reader gate and any changed protocol bindings.

## 2. Continue open Tasks within the original lineage

- [ ] 2.1 Link a changed-destination successor only under explicit rebind. Verify a valid before-admission ancestor plus definitive non-submission for the head's exact admission succeeds, and a head without admission cannot change destination. Test malformed ancestry, old admission and cancellation races, SessionMismatch, abandonment, unresolved input and a Report before successor admission.
- [ ] 2.2 Run the ordinary recovery scan after A→B→A with an old head deferred before admission. Assert no successor, reoffer or admission for the retired head. Separately defer the rebind successor on the current placement and verify the ordinary scan recovers it on the same root. Cover same-ID replay and repeated rebind.
- [ ] 2.3 Test genuine original Receipts before and after rebind, including Worker reconnect, stale or mismatched correlation, and contradictions with recorded definitive non-submission. Require evidence to remain on its original Delivery ID.
- [x] 2.4 In disposable fixtures verify rebind after restart for real Codex and as a recipient for Claude Code. Run the core observation case with a provider that supplies no Herdr labels. Verify retained Member and Task IDs, expected Delivery dispositions, private Message access and refusal of unverified windows.
- [x] 2.5 Verify the existing Task projection omits retired offers from pending input and preserves Receipt and Operator guidance only for unresolved admissions. Confirm text and JSON rebind results report a restored seat and the `azami task list` continuation for every Task whose input was not resent.

## Verification recorded during implementation

- The SQLite and PostgreSQL process fixtures cover stale generation rollback,
  same-ID replay, the definitive non-submission successor, original Task
  reports, retained private Messages, and localized recovery guidance.
  The registry and domain tests cover disconnect before deferred cleanup,
  retirement across A→B→A, and original Receipt correlation.
- Disposable Herdr 0.9.5 fixtures used stock Codex 0.178.0 and Claude Code
  2.1.348 with loopback model stubs. Codex continued the original Task
  without replaying its input. Claude Code reported on the original Task
  and received a new Task through its native socket after rebind.
- Initial Claude launches stopped at the fixture API key confirmation.
  After confirmation, a run restored the seat and accepted its Report.
  Native Delivery deferred while the fixture inherited a custom runtime
  directory. The successful run used the default PID-named socket
  directory and pointed the Receipt hook at its disposable Worker.
- The unchecked items retain additional coverage cases, including cross-Node
  revocation during a placement write and old Receipt recovery across a
  real Worker reconnect.
- The review follow-up uses a PostgreSQL deferred trigger to park a real
  COMMIT, drop the requesting future, contend for the observation guard,
  and inspect the committed Command ID. Both backends exercise destination
  Node revocation on either side of the write and reject the original read
  and write placement after explicit A→B→A.
- The CLI fixture covers read-only reconciliation after a stale placement
  rollback and a lost committed reply. The Worker fixtures cover a new
  late intake after reconnect, refusal of wrong correlation and definitive
  non-submission, and a single Receipt on the original Delivery with no
  new input admission. The existing live runtime checks above describe
  the earlier implementation candidate.

## 3. Short confirmation references

- [x] 3.1 Persist eight-digit confirmation references. Verify expiry, authorization, non-reuse, changed placements, Server replacement, and reconciliation for both database adapters.
