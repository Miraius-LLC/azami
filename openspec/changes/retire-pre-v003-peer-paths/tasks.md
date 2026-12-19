## 1. Seated reads (E1)

- [ ] 1.1 Audit each covered operation by actor and platform. Remove the
  missing-Prepare fallback for shared seated Task/Team reads on Unix.
  Verify matching-peer reads with limited scope, a missing-capability or
  unimplemented Prepare with no standalone RPC, and matching Operator and
  supported non-Unix paths. Retain the live retired RPC tombstone tests.

## 2. Seated writes (E2)

- [ ] 2.1 Coordinate with the mixed-version fixture replacement so it no
  longer requires retired success. If E1 changes the same selector, land
  E1 first. Exercise the real shared entry with matching peers and verify
  the independent Operator paths.
- [ ] 2.2 Replace old-success assertions with RPC traces showing zero
  mutation calls after Prepare refusal. Check one stdin read, outcome
  unknown with the original ID, and same-ID replay with unchanged body.
  Assert no Event growth for a wrong seat or changed intent on SQLite and
  PostgreSQL. Keep the old assertion until its replacement is effective.

## 3. Task wait (E3)

- [ ] 3.1 Use the shared selection from E1. Remove Unix old-peer
  explicit-wait success and retire handling of the old unsupported-scope
  response as a fallback signal. Keep the standalone reader if a
  current supported caller still uses it, or move that caller first.
- [ ] 3.2 Verify specified and all-open wait on current peers. Cover
  missing support in each mode, authority changing after Report selection,
  the original deadline and cursor, disconnect/resume, timeout and
  interruption, a closed Team, and a WAL commit racing the wait. Check
  the existing continuation and failure guidance in the CLI and wait guide.

## 4. Team overview (F)

- [ ] 4.1 Replace the pre-overview display fixture with a current overview
  fixture before removing old full-status success. Preserve the opaque
  ID, deferral, abandonment, and late Receipt assertions in terminal and
  JSON output and assert their omission from limited views where required.
- [ ] 4.2 Test full-status incompatibility for both unadvertised support
  and an advertised but omitted overview. Keep positive recipient-only
  and limited-view fixtures, including missing and stale observations
  and a closed Team. Check that status continues to honor the selected
  actor and Team. Keep Member authentication discovery in the
  code-enrollment change.

## 5. Seating intent (G)

- [ ] 5.1 Check supplied intents from every current CLI, picker, and RPC
  caller before accepting only version 2. Test valid first use, successful
  same-ID replay, and refusal of version 1 on first use and replay.
  Check wrong-actor and changed-intent refusal with stable Event and
  Member counts and the original digest still usable. Leave legacy
  rebind retirement to the code-enrollment change.

## 6. Native capability negotiation (H1)

- [ ] 6.1 Replace the old handshake fixture with a current message missing
  a required capability. Keep wire-decoding and authenticated Server
  refusal assertions separate. Keep generation-only, missing observation,
  and reconnect with the original Receipt ID covered.
- [ ] 6.2 Check each native route's current capability set at negotiate and
  Subscribe. Verify missing required support in either direction refuses
  native input before offer or input. Test same-version generation-only
  Windows, observation-only or missing observation, manual seating, and
  absent provider without input permission.

## 7. Fenced offers (H2)

- [ ] 7.1 After H1, replace native unfenced-success assertions with
  refusal before input. Verify fenced first offer and reoffer across
  generations, no input before recorded admission, a valid late Receipt,
  and no duplicate input for unknown outcome. Cover the closed-Task
  reservation and manual continuation.

## 8. Recovery, cancellation, and size (H3)

- [ ] 8.1 After H1, verify native recovery, cancellation, and oversized
  behavior in a separate implementation branch from H2. Replace
  old-capability success tests with refusal where support is required.
  Test current destinations, reasoned deferral, oversized payload,
  reoffer, and a correlated late Receipt. Keep current simple deferral
  readable and test manual and missing-observation cases.

## 9. Ledger writers (K)

- [ ] 9.1 After H2/H3, inventory the remaining native writer substitutions.
  Remove only those used solely for older readers. Verify Registry and
  Reader lease enforcement, reoffer on activation, committed evidence
  before input permission, current deferrals, and delayed Receipt
  correlation.
- [ ] 9.2 Reopen populated SQLite and PostgreSQL fixtures with record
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

## Workflow follow-up

- When archiving, apply the overview delta after its originating
  [status change](../show-run-member-status/proposal.md) so the old
  unsupported-peer success requirement is replaced.
- Apply the shared-entry delta after the originating
  [shared-entry change](../share-formation-command-entry/proposal.md)
  so the mixed-peer requirement reflects the retired routes.
