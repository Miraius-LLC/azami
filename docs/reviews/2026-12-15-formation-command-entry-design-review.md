# Shared Formation command entry design review

**Proceed with this design: No.** The two-step entry is worth pursuing.
Define how it detects a seat that changes and returns to the same binding,
and how an omitted target remains pinned through uncertain commit recovery
after CLI or Server loss. Both are conditions for implementation.

Reviewed the proposal, design, spec, tasks and ADR 0012 at `e97447a`
against the `f7d7ef8` code and the preceding need review at `8bc0837`.
Findings are from static inspection. No application tests or database
measurements were run.

## Findings to resolve

1. **P1 — A seat that changes and returns can look current to the proof.**
   The spec requires rejection when a seat moves. The ADR binds proof to
   eligible contexts, generation and local binding revision. The design
   compares the entire eligible set for implicit selection and checks it
   again at admission. That catches a second seat that stays present.
   A Member can move away and back within the expiry window while keeping
   the same Member and session. The current credential checks compare the
   live tuple and local observation revision, which do not identify a
   ledger placement. Comparing the same tuple and Role after both moves
   could accept the old proof. State what distinguishes a new placement
   from the old one, and which checks use it at preparation, admission
   and the command decision. Cover moves away and back both before and
   after admission, with the Worker and local observation unchanged.
   A replay of unrelated Events should still be eligible. [Proof scope](../adr/0012-shared-formation-command-entry.md#lifetime-and-command-identity),
   [spec](../../openspec/changes/archive/2026-12-28-share-formation-command-entry/specs/formation-command-entry/spec.md#requirement-admit-only-current-single-use-proof),
   [current binding](../../apps/server/src/worker_access.rs#L59),
   [seating updates](../../domain/formation/src/run/seating.rs#L383).

2. **P1 — The retry rule needs an explicit source for the original target.**
   The design pins the inferred Task during preparation and requires the
   CLI to retain it. The preparation response describes an opaque proof
   and capabilities, with proof state local to the issuer. There is no
   contract for which resolved inputs the CLI can retain before dispatch
   or recover once either process exits. A matching authorized committed
   range can provide evidence. After a lost response and an absent range,
   the same Command ID alone cannot identify the old inferred Task.
   Define what is available to reconciliation before any new inference
   and how recovery distinguishes a possibly dispatched command from a
   fresh write. Require the unknown-outcome path when the original
   intent is unavailable. Test both a committed range and no range
   after issuer replacement and a fresh CLI invocation with the original
   implicit selectors, plus recovery with the original explicit inputs.
   The test should check the new Task has gained no Report. Keep the
   same actor, authorization and canonical intent checks on replay.
   [Prepare and recovery rules](../../openspec/changes/archive/2026-12-28-share-formation-command-entry/design.md#1-prepare-then-admit-and-dispatch),
   [command guards](../../openspec/changes/archive/2026-12-28-share-formation-command-entry/design.md#3-admit-member-writes-inside-the-write-transaction),
   [planned concurrency tests](../../openspec/changes/archive/2026-12-28-share-formation-command-entry/tasks.md#3-reads-writes-and-recovery),
   [current Task inference](../../apps/azami/src/main.rs#L361).

## Other conditions from the need review

| Condition | Judgment |
| --- | --- |
| Implicit selection and scoped reads | Comparing all eligible contexts for omitted selectors is concrete, including a new second match. The modes preserve explicit Team selection, target versus actor, multiple own contexts, the ended-coordinator view and Operator separation. Clarify the read authority point and which registry and live checks happen there after admission. A seat-only read can miss a Node revocation already committed by another Server. Include revocation after admission and before a read, write or initialized-reader page, with no Team Event and with the local observation still present. [Entry modes and guards](../../openspec/changes/archive/2026-12-28-share-formation-command-entry/design.md#1-prepare-then-admit-and-dispatch), [durable revocation](../../packages/storage/src/workers.rs#L192) |
| Post-lock validation and commit | The same PostgreSQL transaction-scoped advisory lock, a separate post-lock statement at `READ COMMITTED`, SQLite `BEGIN IMMEDIATE`, and the Event activation check are spelled out. Task 2.1 exercises a competing writer and safe fallback. The design requires confirmed commit, or authorized reconciliation, and keeps any Rust veto before commit. With the recovery gap above resolved, this preserves the boundary. [Guards](../../openspec/changes/archive/2026-12-28-share-formation-command-entry/design.md#3-admit-member-writes-inside-the-write-transaction), [current writer transaction](../../packages/storage/src/ledger.rs#L120) |
| Cancellation and delivery | The proof grants authority for the operation. Current Task and Delivery state still decides whether the operation is allowed. Create commits the reservation before dispatch, rechecks the live binding, and leaves input admission separate. Both cancellation orders, seat movement, uncertainty, replacement and crash before dispatch or notice reservation have explicit verification tasks. Include a Task cancelled between admission and the write decision in the proof-bearing test so the TTL cannot revive an operation against closed work. [Delivery spec](../../openspec/changes/archive/2026-12-28-share-formation-command-entry/specs/formation-command-entry/spec.md#requirement-preserve-delivery-admission-and-cancellation-order), [task 3.3](../../openspec/changes/archive/2026-12-28-share-formation-command-entry/tasks.md#3-reads-writes-and-recovery), [current dispatch](../../apps/server/src/workers/registry.rs#L489) |
| Expiry and revocation | The ADR sets a monotonic, issuer-local, single-use expiry capped at the smaller of 30 seconds and the configured Member credential TTL. Durable Node revocation and current Worker generation/revision take effect independently of expiry. Put the numerical cap in the acceptance criteria and exercise TTLs on both sides of 30 seconds. Clarify the outcome if a proof is consumed before expiry and the handler crosses expiry waiting for the command lock. The scoped report reader has its own lifetime and current-authority checks. [ADR 0012](../adr/0012-shared-formation-command-entry.md#lifetime-and-command-identity) |
| Mixed versions and stored compatibility | Old CLI/new Server retains legacy routes. New CLI/old Server uses legacy only after confirmed feature absence before dispatch. Wrong issuer, expiry, authority rejection and uncertain execution already preclude downgrade. Tasks 2.3 and 3.4 cover the matrix and rollback with old clients and Workers. Keeping schema, Event codecs, reader gates, Command IDs and report retention under the same body handlers gives the right compatibility boundary. [Migration](../../openspec/changes/archive/2026-12-28-share-formation-command-entry/design.md#migration-plan), [mixed-version tasks](../../openspec/changes/archive/2026-12-28-share-formation-command-entry/tasks.md#2-storage-proof-and-write-boundary) |

## Count regression and maintenance

The counting test is feasible once it observes the real synchronous
command path. The current discovery test counts history reads and adds
fixed operations from a static audit. It cannot detect an extra
authentication, transaction or body query. Tasks 1.1 and 4.1 ask for
entry/body reconciliation and a deliberate extra-query check. Make the
per-invocation count and its assertion part of that acceptance test,
including both proof RPCs, authority rechecks, commits and the actual
command body. Confirm that the extra-query check detects a regression
outside history loading. Compare one versus ten Teams, explicit and
implicit selection, and initialized wait per page. Record fallback
separately and retain row/byte, replay and lock occupancy evidence.
Eight operations remains conditional on one clear set read per check.
The remote experiment is on hold and its first A/B factor is Event
activation batching. Its attribution rules are reusable, while a
shared-entry latency claim requires its own preregistered comparison.
[Current count test](../../packages/storage/src/ledger/member_discovery_tests.rs#L408),
[count tasks](../../openspec/changes/archive/2026-12-28-share-formation-command-entry/tasks.md#4-mixed-versions-rollback-and-count-verification),
[remote measurement plan](../experiments/storage/postgres-cli-round-trips.md#preregistration).

Typed route policies and shared body handlers give new commands a way to
inherit common entry without another authorization flow. Task 1.2 tests
unregistered and mismatched routes. Verify the command matrix also
catches accidental use of independent legacy negotiation or credential
issuance on the shared path. Command-specific rechecks and writes retain
their own cost. Keep the named storage operations and accept an extra
query when necessary to preserve their contract.
[Design goals](../../openspec/changes/archive/2026-12-28-share-formation-command-entry/design.md#goals--non-goals),
[policy task](../../openspec/changes/archive/2026-12-28-share-formation-command-entry/tasks.md#1-baseline-and-shared-policy).
