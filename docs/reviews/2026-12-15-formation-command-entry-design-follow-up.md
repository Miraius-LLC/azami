# Shared Formation command entry design re-review

**Proceed with the design.** The changes in `050dcb0` and `b9bfab0`
resolve both P1 findings from the [first review](2026-12-15-formation-command-entry-design-review.md).
The planned race cases cover the authority decisions in the revised
two-lock path. This review inspected the design and current code.
It did not run application tests or database measurements.

| Previous finding | Re-review |
| --- | --- |
| Seat moves away and returns | Resolved. The proof binds the committed placement Event for each eligible Team/Member, independently of the Worker observation revision. Returning to the same tuple changes the placement identity. Withdrawal clears it and unrelated Events leave it unchanged. Task 2.1 covers the circle before write admission and before the read decision, with old histories, full and suffix replay, and both engines. Write admission and write authority now share a fence, so a competing seating change cannot commit between them. [Placement rules](../../openspec/changes/archive/2026-12-28-share-formation-command-entry/design.md#1-prepare-then-admit-and-dispatch), [task 2.1](../../openspec/changes/archive/2026-12-28-share-formation-command-entry/tasks.md#2-storage-proof-and-write-boundary) |
| Original target on uncertain retry | Resolved. Prepare returns pinned selectors before dispatch. A surviving invocation retains them and the normalized intent. After process loss, a caller-supplied Command ID with an omitted target and no retained context is reconciliation-only. An authorized matching range can recover the original target. Insufficient evidence returns an unknown outcome, without re-inference or append. Task 3.2 covers both outcomes after restarting both processes, the original explicit inputs, changed intent and legacy replay. Keep the explicit-target requirement for a fresh, caller-supplied ID visible in CLI guidance and exercise it in the route matrix. [Reconciliation](../../openspec/changes/archive/2026-12-28-share-formation-command-entry/design.md#2-normalize-intent-and-reconcile-an-uncertain-write), [task 3.2](../../openspec/changes/archive/2026-12-28-share-formation-command-entry/tasks.md#3-reads-writes-and-recovery) |
| Node revocation across the authority decision | Covered. Task 3.1 revokes on another Server before the snapshot for a fresh read or initialized reader page, or while the proof-bearing write awaits the lock. It requires denial with the local observation still present and no Team Event. For a read with separate body fetch, the specification also needs the release-time check in the design to stay in force for that fetch. After write admission, a concurrent durable revocation takes the same writer fence and is ordered after the write. [Read authority](../../openspec/changes/archive/2026-12-28-share-formation-command-entry/design.md#1-prepare-then-admit-and-dispatch), [task 3.1](../../openspec/changes/archive/2026-12-28-share-formation-command-entry/tasks.md#3-reads-writes-and-recovery), [current revocation transaction](../../packages/storage/src/workers.rs#L192) |
| Task cancellation across the authority decision | Covered. Task 3.3 commits cancellation before the waiting report writer acquires the lock and asserts that the closed Task receives no new Report. A cancellation competing after write admission is ordered behind the write by the same fence. Worker input admission stays separate, with both orders tested and uncertain input evidence preserved. [Task 3.3](../../openspec/changes/archive/2026-12-28-share-formation-command-entry/tasks.md#3-reads-writes-and-recovery), [current cancellation transition](../../domain/formation/src/run.rs#L811) |

## Storage boundary

The proposed `admit_member_write_in_transaction` borrows the already
locked transaction. On PostgreSQL the authoritative statement follows
the advisory lock acquisition at `READ COMMITTED`. SQLite uses
`BEGIN IMMEDIATE`. The storage helper verifies durable registration and
the relevant placement set. The synchronous Server callback validates
live observation, scope and expiry and consumes the proof once. The
same transaction owns intent validation, replay, Event activation,
append and completion. Storage keeps the handle and the final live veto
stays before commit. The proof remains spent after rollback, and a
lost acknowledgement still requires durable reconciliation. Tasks
2.3–2.4 cover the lock count, veto and distinct outcomes.
[Boundary design](../../openspec/changes/archive/2026-12-28-share-formation-command-entry/design.md#3-admit-member-writes-inside-the-write-transaction),
[ADR 0012](../adr/0012-shared-formation-command-entry.md#trusted-inputs-and-revocation),
[writer transaction](../../packages/storage/src/ledger.rs#L120).

Keep the existing lock order when wiring the callback and final veto.
Current Worker revocation holds the Server's Worker-admission mutex
while awaiting the ledger writer. A write already holding the ledger
fence can inspect the live registry and proof state synchronously, as
the current credential flow does. It must finish without waiting for
that Worker-admission mutex. In the planned two-engine race fixture,
also exercise the write-first ordering with revocation queued and
verify both operations finish in writer order. This is an implementation
check for the stated bounded callback within the two acquisitions.
[Worker revocation](../../apps/server/src/workers.rs#L269),
[current synchronous callback](../../apps/server/src/workers.rs#L335).
