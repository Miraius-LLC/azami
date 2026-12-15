# Compatibility cleanup Stage 3 implementation plan

v0.0.3 starts on a fresh Ledger with matching binaries. At Team naming,
move the regular server to a separate empty database. Keep the pre-naming
database intact with its original configuration, exact executable and
verified backup for rollback. The new Ledger starts without historical
Events or backfilled names. Source references use shared-entry baseline
`67cc2684` unless a feature checkpoint is named.

## Sequence

1. **Ship the Stage 1 startup guard.** Shared Formation entry is already
   integrated in the starting point. Require the guard implementation to
   pass on SQLite and PostgreSQL before cleanup. Keep actual-target
   inspection and revalidation, checksum and admission checks, reader
   registration under the writer fence, and exact-build recovery
   (`guard-ledger-startup/design.md:83–111,200–218` at `cfa6b51e`).
2. **Pass the Stage 2 replacement checks.** Use the same-build coverage and
   typed unsupported-peer refusal from the Stage 2 plan
   (`c5e06fb4:docs/reviews/compat-cleanup-stage-2-plan.md`).
3. **Freeze the cutover build and schema.** Confirm the migration list,
   checksums and active Event pairs for the features actually shipping.
   Team naming at `6359fbd3` adds
   `packages/storage/migrations/sqlite/0008_active_team_names.sql:1–38` and
   `packages/storage/migrations/postgres/0004_active_team_names.sql:1–28`.
   If Message storage ships later, append its migrations and preserve
   the applied checksums. Recheck guard snapshot and restore coverage
   for the name projection and, when present, private Message content,
   inbox state and saved command metadata
   (`add-team-messages/design.md:84–93,298–302` at `dbdbc5dc`).
4. **Switch to the new database**, then remove obsolete paths in the order
   below. Keep all protection and replay checks green on both adapters.

## Bootstrap choice

- **Keep the existing migration chain (recommended).** It preserves known checksums and uses the existing initialization and recovery path, at the cost of redundant steps on an empty database.
- **Squash to one migration per adapter.** It gives one schema starting point. Startup benefit is unmeasured, and rewriting an applied prefix changes checksums.
- **Deadline and proof for a squash.** Finalize it before creating the first retained new database. On both adapters compare the final schema against the chain, including constraints, indexes, triggers driven by Team name allocation Events, and Event sequence allocation.

## Remove, retain, and verify before removing

| Action | Source and gate |
| --- | --- |
| Remove old-reader writer downgrades | `packages/storage/src/ledger.rs:1937–1955,2658–2738`, `apps/worker/src/delivery.rs:79–110`. Remove only branches that weaken detailed deferrals or bypass fenced offers for old readers. A missing required gate still blocks input. Keep valid simple deferrals, reservation cleanup and the safe recorded-result path. |
| Remove legacy migration admission branches | `packages/storage/src/compatibility.rs:271–311`. Replace metadata-less upgrade and permissive later-history acceptance after the guard proves equivalent refusal. Keep proven fresh initialization, exact applied history and checksum checks, explicit policy per migration, dirty-schema refusal and exact-build restore. |
| Require a Command result range before removing the legacy single-Event replay | `packages/storage/src/ledger.rs:2098–2135,2516–2565,2806–2844`. First prove every current writer commits the range with its Events on both adapters. Keep a test that a previously recorded ID with a missing range is refused without a write. A missing range must never turn that ID into a new command. |
| Retain active codecs and prune only obsolete encode/decode branches | `packages/storage/src/ledger/v1.rs:19–31,474–630,716–945`, `packages/storage/src/ledger/event_registry.rs:50–137,450–511,546–623`. Current writes still use v1, including nested facts. Inventory the pairs emitted and activated by the cutover build and preserve their replay. Keep Event kind/version pairs stable, preserve gaps, and allocate a new version for changed semantics. Event versions and migration numbers stay independent. |

## Cutover and rollback

Prepare the matching binaries and separate database target before the
maintenance window. Rehearse on disposable databases with the planned
build and schema. Use the rehearsal to set the outage budget and
rollback deadline.

Pause new work, reconcile uncertain Command and Delivery outcomes, and
stop the old server and writers. Take a consistent backup and complete
its verification with the original executable before switching. Keep
that executable, the original configuration and the original database
together with the backup. Use the startup guard to verify the actual
new empty target, initialize it, then start the server and matching
clients. Check readiness, Team naming, and Task delivery and reporting
before reopening work. The outage runs from stopping the old server
until those checks pass or rollback restores service.

If a check fails or the deadline is reached, stop the new writers and
server. Start the original build with the original configuration and
database. Use the verified backup with the same build if recovery is
needed. Keep the new database separate. Work recorded there after
cutover does not appear in the original database.

## Acceptance

- On disposable SQLite and PostgreSQL, pass guarded initialization,
  restart, current Event replay and exact-build backup restoration on
  the new schema. Verify name uniqueness, Message inbox where present,
  and that the next Event sequence exceeds the restored maximum. Exercise
  a restored allocator that starts behind that maximum.
- Pass same-ID/same-input replay, conflicting input and missing-range
  refusal, seat or Node revocation, response loss after commit, and
  the ban on re-entering input when Delivery is uncertain. Preserve
  current Report contents and receipt behavior.
- Refuse the pre-naming database when selected by mistake, an incorrect
  checksum, an unknown Event pair, an incomplete migration, and an
  ambiguous PostgreSQL target. Compare before and after state for zero
  persistent changes, including admission, reader leases, Events and
  migration history. Rehearse switching back to the original database
  and configuration. Preserve the existing rollback and fault tests.
- Record focused checks and run `mise run check:shared` for the
  implementation candidate.

This revision was reviewed against source. No database or executable
checks were run.
