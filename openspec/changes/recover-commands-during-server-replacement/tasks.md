# Tasks

## 1. Stage 1 — Recover commands across a short interruption

After Stage 1 review, implement and verify it independently of Stage 2.

- [x] 1.1 Pass the original deadline through every Formation dispatch entry. Resume reads at the same pinned authority, target and first unconfirmed cursor. Exercise create/write/read entry, wait continuation and pending Result, list/show with multiple seats, and direct Operator show.
- [x] 1.2 Reuse authorization under the same Ledger view for placement, operation scope and Task ownership before treating missing observation as transient. Verify known binding mismatches, revocation, and genuine denials win. Reprepare a shared Formation entry only with authenticated evidence of issuer change and non-execution. Test mismatched, missing and unknown proof.
- [x] 1.3 Use existing create/write reconcile-only paths and remove blind Report retries on generic unavailability. Verify lost reply after COMMIT, matching and conflicting intent, pre-execution failure, and a lookup miss while the original write can still commit.
- [x] 1.4 Test deadline expiry, cancel, silent short requests, exactly one interactive stderr notice for a response pending longer than one second, silence while only waiting for a Result, and one final JSON diagnostic.
- [x] 1.5 Verify that the local hook durably acknowledges a Receipt during Server loss and that reconnect, snapshot and seat re-verification lead to one Ledger Receipt without duplicate input. Keep the existing long-outage backoff and new-generation input gate.
- [ ] 1.6 Preregister and execute the Stage 1 acceptance matrix on disposable PostgreSQL 19/SCRAM. Run at least five same-build Server swaps on local HTTP and five on remote verified HTTPS. Require zero failed commands, duplicate or missing effects, and manual recovery in the routine swaps. Record negative tests separately and run strict OpenSpec validation and the workspace check.

See the [acceptance inventory](../../../docs/reviews/v0-0-3-acceptance-evidence.md#remaining-rows-for-v003)
for the recorded Receipt, permit, and swap evidence and the remaining matrix checks.

## 2. Matching-build backup and restore

Cross-version Event activation is tracked in [next-release verification](../../../docs/roadmap/v0-0-3.md#next-release-verification).

- [x] Verify recovery of a disposable Ledger backup with its matching build. For rollback to the preceding deployment, use the backup made for that deployment. Compare the original Command IDs, work, and Receipts after restore.

## Consolidated acceptance

- [ ] On matching current builds, verify Windows seated status and typed rejection of missing shared entry or status evidence, and qualify retained SQLite and PostgreSQL Ledgers with unchanged current records and Receipts, same-ID retries, and rollback to the corresponding build and backup.

## Shared entry qualification

- [x] On matching builds, check losing a Prepare or execute reply, stale placement, lost commit reconciliation by Command ID, typed intent conflicts, and cancellation ordering before dispatch. Verify read scope and cursor continuity. After v0.0.3, use the supported previous stable build for cross-version acceptance.
