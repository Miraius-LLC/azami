# Tasks

## 1. Stage 1 — Recover commands across a short interruption

After Stage 1 review, implement and verify it independently of Stage 2.

- [ ] 1.1 Pass the original deadline through every Formation dispatch entry. Resume reads at the same pinned authority, target and first unconfirmed cursor. Exercise create/write/read entry, wait continuation and pending Result, list/show with multiple seats, and direct Operator show.
- [ ] 1.2 Reuse authorization under the same Ledger view for placement, operation scope and Task ownership before treating missing observation as transient. Verify known binding mismatches, revocation, and genuine denials win. Reprepare a shared Formation entry only with authenticated evidence of issuer change and non-execution. Test mismatched, missing and unknown proof.
- [ ] 1.3 Use existing create/write reconcile-only paths and remove blind Report retries on generic unavailability. Verify lost reply after COMMIT, matching and conflicting intent, pre-execution failure, and a lookup miss while the original write can still commit.
- [ ] 1.4 Test deadline expiry, cancel, silent short requests, exactly one interactive stderr notice for a response pending longer than one second, silence while only waiting for a Result, and one final JSON diagnostic.
- [ ] 1.5 Instrument Worker disconnect, reconnect, snapshot acceptance, seat re-verification, and durable Receipt convergence separately. Verify local hook acknowledgement within 900 ms while offline and one later Ledger Receipt. Compare one early reconnect attempt and parallel fresh snapshot acquisition without changing long-outage backoff or the new-generation input gate.
- [ ] 1.6 Preregister and execute the Stage 1 acceptance matrix on disposable PostgreSQL 19/SCRAM. Require zero failed commands, duplicate or missing effects, and manual recovery in routine local HTTP and remote TLS swaps. Record negative tests separately and run strict OpenSpec validation and the workspace check.
## 2. Stage 2 — Activate the first committed Event

Use sequential replacement with confirmed drain, reader retirement and process exit.

- [ ] 2.1 Move activation to the fenced append on both adapters. Keep the reader check, activation, Event and command result in the same transaction. Test rollback, uncertain COMMIT, and both reader-admission orderings.
- [ ] 2.2 Keep unresolved incompatible registrations blocking mandatory new versions after expiry. On both adapters, pause an admitted old RPC through expiry, attempt the first append, and resume it. Also test failed retirement, a first mandatory Role addition, and continued shared-format work without a writer-fence wait.
- [ ] 2.3 Separate side-effect-free append eligibility from activation for Worker Check/Seal and reoffers. Start from an unused Event pair. Verify the probe leaves the registry unchanged, recheck at fenced append, and retain the pause and admission checks.
- [ ] 2.4 Verify approved prior-reader admission after startup and shared writes, and refusal after the first incompatible Event. Re-run Stage 1 acceptance using the updated candidate and record the fallback boundary.

## Consolidated acceptance

- [ ] On matching current builds, verify Windows seated status and typed rejection of missing shared entry or status evidence, and qualify retained SQLite and PostgreSQL Ledgers with unchanged current records and Receipts, same-ID retries, and rollback to the corresponding build and backup.

## Shared entry qualification

- [ ] On matching builds, check losing a Prepare or execute reply, stale placement, lost commit reconciliation by Command ID, typed intent conflicts, and cancellation ordering before dispatch. Verify read scope and cursor continuity. After v0.0.3, use the supported previous stable build for cross-version acceptance.
