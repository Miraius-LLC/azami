## 1. Seated reads (E1)

- [x] 1.1 Audit each covered operation by actor and platform. Remove the
  missing-Prepare fallback for shared seated Task/Team reads on Unix.
  Verify matching-peer reads with limited scope, a missing-capability or
  unimplemented Prepare with no standalone RPC, and matching Operator and
  supported non-Unix paths. Retain the live retired RPC tombstone tests.

## 2. Seated writes (E2)

- [x] 2.1 Coordinate with the mixed-version fixture replacement so it no
  longer requires retired success. If E1 changes the same selector, land
  E1 first. Exercise the real shared entry with matching peers and verify
  the independent Operator paths.
- [x] 2.2 Replace old-success assertions with RPC traces showing zero
  mutation calls after Prepare refusal. Check one stdin read, outcome
  unknown with the original ID, and same-ID replay with unchanged body.
  Assert no Event growth for a wrong seat or changed intent on SQLite and
  PostgreSQL. Keep the old assertion until its replacement is effective.

## 3. Task wait (E3)

- [x] 3.1 Use the shared selection from E1. Remove Unix old-peer
  explicit-wait success and retire handling of the old unsupported-scope
  response as a fallback signal. Keep the standalone reader if a
  current supported caller still uses it, or move that caller first.
- [x] 3.2 Verify specified and all-open wait on current peers. Cover
  missing support in each mode, authority changing after Report selection,
  the original deadline and cursor, disconnect/resume, timeout and
  interruption, a closed Team, and a WAL commit racing the wait. Check
  the existing continuation and failure guidance in the CLI and wait guide.

## 4. Team overview (F)

- [x] 4.1 Replace the pre-overview display fixture with a current overview
  fixture before removing old full-status success. Preserve the opaque
  ID, deferral, abandonment, and late Receipt assertions in terminal and
  JSON output and assert their omission from limited views where required.
- [x] 4.2 Test matching-build Unix seated Team and Member full status
  through Prepare/Execute without a separate overview capability in
  Prepare or an added Handshake. Assert typed incompatibility when the
  Execute result omits the overview. Keep limited visibility, missing
  and stale observations, closed Team, and actor/Team scope covered.
- [ ] 4.3 Test matching-build non-Unix seated full status and Operator
  full status separately. In each independent path, assert typed
  incompatibility for missing Handshake capability and for an omitted
  overview field despite advertisement. Test recipient-only status
  with only the recipient field and valid and mismatched Operator Team
  name-to-ID replies without an overview. Keep Member authentication
  discovery in the code-enrollment change.

## 5. Seating intent (G)

- [x] 5.1 Check supplied intents from every current CLI, picker, and RPC
  caller before accepting only version 2 for ordinary plans. Preserve the
  distinct version 3 Role-add path and calls without supplied intent.
  Test valid first use, successful same-ID replay, and refusal of
  version 1 on first use and replay.
  Check wrong-actor and changed-intent refusal with stable Event and
  Member counts and the original digest still usable. Leave legacy
  rebind retirement to the code-enrollment change.

## 6. Native capability negotiation (H1)

- [x] 6.1 After the handshake fixture replacement (C), keep the wire
  decode tests separate from authenticated Server router coverage.
  Move the shared C/H1 router fixtures on SQLite and PostgreSQL from
  pairing to current enrollment before code-enrollment stage 3 removes
  pairing. Match the positive and negative assertions before and after
  switching fixture credentials.
- [x] 6.2 Check the common Subscribe against the authenticated Node and
  current generation with existing readiness rules. Check the
  negotiated capabilities for each actual native input route before
  reservation or dispatch, including Receipt capability for routes that
  Bind. Test matching native success and each required capability
  missing in either direction. On the Server, assert typed refusal or
  reasoned deferral, zero new native reservations and input-capable
  offers for the refused route, and an otherwise usable common stream.
- [x] 6.3 Use one fixture to reconnect an authenticated Unix Worker
  without native input capability and forward a late Receipt with its
  original command ID. Assert that the Receipt is recorded for the
  original attempt and that new fenced reservations, input-capable
  offers, and input permissions are all zero. Exercise the Unix
  observation-only and no-observation Subscribe paths and confirm
  heartbeat and applicable observation still work. Keep Windows
  generation-only without Subscribe, manual seating, and provider-absent
  cases covered.

## 7. Fenced offers (H2)

- [x] 7.1 After H1, inject an unfenced offer at the Worker boundary and
  assert zero Bind and BeginDeliveryInput calls, zero Ledger admissions,
  and zero provider dispatches. Distinguish this fixture from the H1
  Server test that prevents reserving or sending the offer.
- [x] 7.2 Verify a matching fenced first offer and reoffer across
  generations, no provider dispatch before committed admission, a
  valid late Receipt on the original attempt, and no duplicate input
  for unknown outcome. Cover the closed-Task reservation and manual
  continuation before removing the old success assertions.

## 8. Recovery, cancellation, and size (H3)

- [x] 8.1 After H1, verify native recovery, cancellation, and oversized
  behavior in a separate implementation branch from H2. Replace
  old-capability success tests with refusal where support is required.
  For missing route capability, assert no new native reservation,
  input-capable offer, or admission for the affected route. Test current
  destinations, reasoned deferral, oversized payload, reoffer, and a
  correlated late Receipt. Keep current simple deferral readable and
  test manual and missing-observation cases.

## 9. Ledger writers (K)

- [x] 9.1 After H2/H3, inventory the remaining native writer substitutions.
  Remove only those used solely for older readers. Verify Registry and
  Reader lease enforcement, reoffer on activation, committed evidence
  before input permission, current deferrals, and delayed Receipt
  correlation.
- [x] 9.2 Reopen populated SQLite and PostgreSQL fixtures with record
  shapes already produced by the baseline. Verify decoding and the same
  observable outcomes. Preserve the decoders and the separate
  Report/seating/Delivery/observation codec follow-up.

## 10. Release-candidate integration

- [ ] 10.1 Record which candidate bundles were accepted or deferred.
  Run current entry paths with matching builds and isolated Ledgers
  on both backends. Confirm permanent incompatibilities, temporary
  startup/drain refusals, and same-ID outcome and body assertions.
  Verify that each backup reopens with its corresponding build and that
  rollback uses the old build and old backup as a pair. Apply the
  cutover procedure separately from these checks.

## 11. First-deployment Report and seating replay (L2)

- [x] 11.1 Remove the retired Report and seating codecs from the current
  runtime Ledger. Refuse each retired form without rewriting rows.
  Keep Report v2 facts, named starts, current seating and handover,
  and the existing Delivery record formats.
- [x] 11.2 Read populated SQLite and PostgreSQL baseline Ledgers produced
  by the first fresh-Ledger build. Compare Report facts and bodies, both
  seating plan versions, Role-add and attributed handover, and unchanged
  command ranges. Start and stop the actual first-deployment Server,
  then verify candidate readiness on the same Ledger, including its
  activation metadata, enrolled creation, and continuation rebind.
  Compare raw rows on both backends after rejection of retired rows or
  current rows with mismatched attribution. Document replacement and
  how to read archived Ledgers.

## Workflow follow-up

- When archiving, apply the overview delta after its originating
  [status change](../2026-12-21-show-run-member-status/proposal.md) so the old
  unsupported-peer success requirement is replaced.
- Apply the shared-entry delta after the originating
  [shared-entry change](../2026-12-28-share-formation-command-entry/proposal.md)
  so the mixed-peer requirement reflects the retired routes.
