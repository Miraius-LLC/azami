# Notify the coordinator when work stops progressing

## Stage 1: Confirmed window loss and visibility of notices

### Confirm the loss

Keep the existing Herdr path. Compare complete layouts in a continuous
Worker generation, after the deltas of a layout change have settled.
Window IDs distinguish moves and reused pane numbers. An unidentified
pane leaves the candidate open. An initial snapshot, an observation
gap, and Worker or Server replacement establish a new baseline.

For an ordinary terminal, use positive closure evidence from a
verified native window attachment while its observer remains live.
Match the previous window identity and its lifetime. Process or
conversation exit alone, a broken relay, a Worker disconnect and a
reattachment supply insufficient evidence. Keep native window-loss
notices disabled where the attachment cannot distinguish these cases.
Require an ordinary-terminal positive case and a disconnect/recovery
negative case before declaring this stage complete.
[Worker observation](../../../apps/worker/src/host.rs#L330-L357),
[optional host contract](../../../packages/plugin/src/worker.rs#L688-L692),
[ADR 0018](../../../docs/adr/0018-keep-azami-independent-of-host-plugins.md).

Under the existing writer, recheck the current Member placement, active
Team and unfinished Tasks. A window move or a completed rebind, vacate
or Team end makes the old candidate ineligible. A confirmed close can
be recorded before a planned rebind. Key it by Team, Member, placement
and window. Use the Team language and include the Member, Task count,
first five Task IDs, remaining count and the existing rebind command.
The line describes the window loss and leaves the status of the work
open.

### Retain the outcome independently of the recipient and body

Today the window-loss writer skips the Message when the coordinator has
no placement, and the caller releases the candidate even after a write
error. Make the write distinguish a committed or already-known incident,
source evidence that no longer qualifies, and a failed commit. In the
last case the live observation retains the candidate for the next
ordinary observation or recovery wake while the proof remains current.
On an ambiguous commit, resolve the original identity before any
further write. A restart before a commit can lose an in-memory
observation.
[Writer](../../../packages/storage/src/ledger/messages/direct.rs#L605-L686),
[observation caller](../../../apps/server/src/workers/direct_delivery.rs#L74-L137).

Use one durable, compact Team-scoped record per qualifying incident,
keyed by its stable notice identity. Keep the incident kind, affected
work references, observation time, routing outcome and any Message
reference. This record bridges the cases where an addressed Message
cannot yet exist or its body has expired. An addressed Message and its
Delivery still use the existing storage, Command ID and dispatch.
Write the incident and any immediately addressable Message together
through the existing Ledger writer. Define and verify storage and
migration for both backends in stage 1. Keep routing state with this
record and reuse existing Delivery evidence for addressed outcomes.

| Coordinator state at the write or wake | Record and next step |
| --- | --- |
| No current authorized coordinator can be addressed | Record the Team incident as waiting for a coordinator. The Team Operator can inspect it without a coordinator seat. Recheck after a committed seating change. |
| Coordinator identified, placement missing | Record waiting for placement, distinct from an unreachable placement. When the seat is committed, resolve the current coordinator and create an addressed Message if the incident is still within ordinary notice retention. |
| Current placement exists, verified route temporarily unavailable | Commit the Message and original Delivery, and show the route wait. Wake the existing queue on verified placement or connection evidence. |
| Coordinator changes before handoff | Recheck the role and placement before any further input. If existing Delivery evidence establishes no input was admitted, retire the stale route and allow one addressed rendering for the current coordinator from the same incident and a recipient-scoped Command ID. Preserve the old private Message and its recipient. With admitted or unresolved input, preserve the outcome and expose it to the successor through Team status. |
| Notice body or pending rendering expires | Keep the routing outcome and minimal incident facts as long as the underlying Team record is retained. Show expiry before input if proven, and keep an unresolved outcome unresolved. The expiry cannot create another notice or recreate the expired body. |

Use the authorized `azami team show --team <TEAM>` coordinator view and
`azami team show --operator --team <TEAM>` Team Operator view for these
facts, including absence of a seat, expiry, and unknown input. A later
coordinator sees the minimal incident facts through current Team
authorization, including after a long vacancy. Limit regular authors
to their own committed Reports and Messages and existing result and
history views. Keep their original Delivery and recipient while blocked
and wake it on verified placement. An incident never transfers a
private Report or Message to another recipient.

After a Server restart, committed incident and Delivery outcomes are
visible in the same authorized reads. Existing seating, reconnect and
dispatch recovery entry points resume eligible work from the durable
incident or its addressed Message. A lost wake after COMMIT cannot lose
the incident. Apply existing handoff and unknown-input rules and use
the original identities for lookup. Suppress delivery-failure notices
about any automated notice. Keep the existing bounded dispatch and
expiry paths without a periodic scan of Teams or windows.

## Stage 2: An unanswered Task recovery check

The display schedule gives eligibility for a check. A subscription
that has not been polled, an unbound seat and an unarmed schedule after
restart can all leave work waiting without publishing a check.
[Recovery selection](../../../apps/server/src/workers/registry/recovery.rs#L310-L399).
The first version covers an explicit, read-only `CheckRecovery` offer
published on the current Worker subscription for an open Task. Publishing
establishes that the Server offered the check, even if the Worker never
received it. An allocation, an in-memory schedule time or a waiting
row alone establishes no check.

At publication, arm the existing check-response budget on the current
Node, generation, check ID and Delivery head. The wake can run even if
the stream is no longer polled. Reuse the in-flight check slot and at
the decision recheck that the deadline passed with no matching response
and that the check, current Delivery head and Task still qualify. A
matching response, including capacity or placement waiting, resolves
this check. Remove a wake for a superseded head or retired generation.
Recovery after restart can issue a fresh check. It cannot infer that a
previous check was published from a scheduled time alone.

Use stage 1's record and ordinary notice dispatch. Key by the original
Delivery intent. Include the Task, assignee and missed response time.
This notice describes a check and grants no further input. Capacity
backoff, seat waits and uncertain input retain their established
recovery. The variant of G9 in which recovery never publishes a check
remains outside the initial notice predicate. Preserve or diagnose that
wait in existing delivery state until there is evidence for a specific
missed recovery action. No full-queue or per-window scan is needed.

## Stage 3: A verified turn completes without a Report

Start with owned Codex. Observe native App Server `turn/started` and
`turn/completed` for the same verified attachment and turn. The
existing parser identifies the turn. For a notice also require the
final `completed` status, the same placement and Worker generation,
and one unambiguous open Task. A provider `Stop` hook can precede
continuation through another hook, including when `stop_hook_active`
is set. It alone cannot prove completion. Interrupted, failed,
unmatched or overlapping turns yield no notice. Keep ordinary Claude
Code and unowned Codex configurations disabled until equivalent final
evidence is demonstrated.
[Owned Codex turn events](../../../apps/azami/src/owned_codex.rs#L1145-L1179).

Observe only attachment and turn identifiers and structured state.
Establish the Report boundary through an existing or asynchronous
ordered observation that can distinguish Reports from before this
turn from those committed during it. Under the existing writer,
recheck the same Team, Task, assignment and placement and any committed
Progress or Result from that Member through the write decision. If
ordering is ambiguous, leave the notice disabled for that path. Keep
one live candidate per eligible attachment and clear it on completion,
replacement or lost continuity. The first version has no synchronous
Server request on the start or end hook. Any future proposal for that
round trip must first measure input latency on the actual prompt path,
including against a slow or unavailable Server, and return for review.
Reuse the native App Server path without changing existing Codex hook
files or trust settings.

Suppress the notice for known structured approval, pending input,
background work, scheduled continuation, or a turn started by a notice.
Plain chat questions and detached work can be indistinguishable from
ordinary completion. For an otherwise qualifying turn, send one line
with the Member, Task, observed completion time and absence of a new
Report. Use the stage 1 notice record and key by Team, Task and latest
committed Report, or its absence. Example: “Azami · member-6 ·
task:build · 14:03 UTC — turn ended with no new Report.”
