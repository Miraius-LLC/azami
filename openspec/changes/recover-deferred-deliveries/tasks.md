# Tasks

Implementation is authorized after design review. Recovery checks persist only
classified state changes; restart rebuilds conservative backoff.

## 1. Proof and intent invariants

- [ ] 1.1 Add the typed recovery classification and preserve replayed post-admission proof separately from ordinary deferral; verify tests for all six broad reasons, definitive adapter evidence, unknown reasons and each false proof (missing Receipt, timeout, disconnect, expiry, abandonment).
- [ ] 1.2 Add original-intent lineage, successor registration and head-aware admission; verify one successor per predecessor, deterministic retry identity, competing registrations, stale admission, unrelated Message intents, and report/cancel/handover/Run-end races with bounded replay tests.
- [x] 1.3 Update ADR 0004 with the successor-versus-reoffer policy and preserved admission boundary; verify every stated invariant against the domain tests and this change's specification.

## 2. Durable recovery and compatibility

- [ ] 2.1 Add versioned recovery-state and successor events with exact evidence references, command idempotency and replay projections; verify historical fixtures, ambiguous multiple registrations and proof retention on SQLite and disposable PostgreSQL.
- [ ] 2.2 Add atomic application/storage successor-and-offer reservation and bounded due-candidate reads independent of the old-generation cursor; verify two scheduler races, same-connection recovery, restart before/after commit and pagination beyond one batch on both storage backends.
- [x] 2.3 Gate new event writes through the reader registry and document activation/downgrade behavior; verify mixed-reader rejection and old-data recovery eligibility. If a schema migration becomes necessary, add its explicit compatibility policy and migration tests before activation.

## 3. Worker diagnostics and native recovery checks

- [ ] 3.1 Add the negotiated recovery capability, read-only check action and typed result contract with generation/head/check identity; regenerate committed protocol bindings and run the generated binding check plus unsupported-peer tests.
- [ ] 3.2 Reuse native route selection for non-submitting readiness checks and typed unavailable/unsupported/session/payload diagnostics; verify executable-PATH recovery, Claude socket recovery, invalid frames, oversized rendered text, stale results and unknown enum values without binding, admission or input side effects.
- [ ] 3.3 Keep definitive post-admission non-submission validation tied to exact admission/Delivery/Node/generation; verify rejected mismatches and lost responses while preserving native-only input and existing unknown-outcome reconciliation. Document the proof categories at the Worker boundary.

## 4. Scheduling and visibility

- [x] 4.1 Extend the subscription recovery loop with reconstructed due times, bounded backoff, fair ordering, one outstanding recovery item per Node and periodic scans; verify with deterministic clocks that seven Tasks with two capacity deferrals drain on the same connection, missed wakes recover and unavailable endpoints do not starve other Tasks.
- [ ] 4.2 Add current intent summaries/counts and inspectable attempt history to status/inbox while retaining historical deferred-count semantics; verify waiting-to-recovered transitions, blocked/uncertain states, explicit pagination and authorization in API/CLI tests.
- [ ] 4.3 Add English/Japanese/JSON recovery guidance and operational documentation using existing commands; verify snapshots distinguish queue insertion from turn-start Receipts, no retry command is introduced, and inbox continuation/reporting is explained.

## 5. Integrated acceptance

- [ ] 5.1 Exercise the full recovery path with disposable server/Worker/native fixtures, including capacity, route repair, disconnect after admission, conflicting/late evidence, duplicate schedule wakes and process restarts; assert original Task/Message preservation and input-attempt counts, and record actual outcomes without claiming tests that were skipped.
- [x] 5.2 Run `mise exec -- .config/openspec-ci validate --all --strict`, protocol regeneration verification and `mise run check`; record exit results, backend coverage and skips. Keep performance/latency trials out of correctness claims unless separately recorded through the experiment contract.

## Workflow follow-up

- Design reviews by member-6 and member-12 accepted the approach; apply their state-change-only persistence correction.
- Archive `add-message-delivery` before this dependent capability delta; inspect archive eligibility separately from strict validation.

## Implementation verification status

The implementation is present across the domain, storage, protocol, Worker,
subscription scheduler and existing read/CLI surfaces. The workspace check
passed (770 tests, 37 skipped). Unchecked items retain their full planned
acceptance coverage: they are not claims that the corresponding code is absent.
PostgreSQL and the remaining combined fault-injection/native fixture cases are
unexecuted, as detailed in [the verification record](../../../docs/reviews/deferred-delivery-recovery-verification.md).
