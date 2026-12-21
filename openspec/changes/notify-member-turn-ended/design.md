# Notify the coordinator when work stops progressing

## Stage 1: Confirmed window loss and visibility of notices

### Confirm the loss

Read the Node's occupied windows when a complete layout can have lost a
previously tracked window. A baseline or a layout that still contains all
tracked windows needs no seat read. If a pane has no window ID, retain missing windows with seats
until all panes are identified. Clearing continuity discards candidates.
An initial snapshot, a snapshot that restores continuity, and a Worker
or Server replacement establish a baseline. A Worker that reports only
deltas cannot confirm a disappearance until it supplies a complete
snapshot.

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
[Worker and provider responsibilities](../../../docs/adr/0002-layout-and-boundaries.md#worker-modules).

The first native observer is the Linux ordinary-terminal Claude Code
route. While the route is verified, the Worker holds the matching PTY
slave without reading it or acquiring a controlling terminal. The
existing observation refresh can report a verified hangup on that
descriptor. A lost Claude process or messaging socket can remove its
route without producing a hangup. The Worker adds this evidence to the
existing pane-removal report; the Server uses it only for a native
window seen during the same continuous observation. Other native
configurations stay disabled until they can supply equivalent evidence.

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

Use the existing Message, Command ID and Delivery for an addressed
notice. While the existing records show its routing or input
outcome, they are authoritative, including after body expiry. Reuse the existing Message transaction and
dispatch. Store a supplemental fact only when a verified incident has
no addressable coordinator or a required outcome would otherwise be
lost when notice content is removed. Commit it under the existing
writer before releasing a verified candidate or deleting the last
copy of the evidence. [Message retention](../../../packages/storage/src/ledger/messages.rs#L23).

| Supplemental fact | Fields and lifetime |
| --- | --- |
| Confirmed incident awaiting a recipient | Team and stable notice identity, incident type, observation time, affected Member, total Task count and at most the first five Task IDs, and a reason distinguishing no coordinator from missing placement. Apply the existing 30-day Message body retention from observation. When addressed, consume the pending fact and write the normal Message and Delivery in the same transaction, with expiry no later than that original cutoff. |
| Outcome without surviving Delivery evidence | Keep the same identity and minimal references, a Message or Delivery ID if one existed, and the terminal reason or unresolved input classification from the last authoritative evidence. Do not copy the body, a live route, or the full Delivery state. |
| No longer eligible to send | When the dispatch window expires or the Team ends, a pending fact becomes a read-only marker of expiry or Team end before addressing. Preserve existing evidence for any addressed attempt, including unresolved input. Retain exceptional facts only with the underlying Team history. |

An identified and seated coordinator whose route is temporarily
unavailable already has an addressed notice. Leave its original
Delivery waiting and wake the existing queue on verified placement
or connection evidence. When the current coordinator changes, use
the existing Role retarget operation under the seating writer and
input fence. Retarget a notice only if existing evidence proves
non-submission, which includes a reservation definitively withdrawn
before admission. Check this predicate before either clearing its
direct reference or changing its recipient. A `waiting` row alone
does not prove non-submission. Preserve recipient, identity,
`input_unknown` and the matching evidence for an admission without proof of non-submission or an
unresolved attempt. Apply the same predicate on replay and after
reconnect. A successor can see the existing outcome in Team status.
[Role retargeting](../../../packages/storage/src/ledger/messages/direct.rs#L435-L480).

Keep the reason observed when an incident could not be addressed.
Later seating can make the incident eligible for delivery without
rewriting that original reason. Use the existing legacy Message
admission and Receipt evidence even after notice body expiry.

Read the authoritative Delivery or the supplemental fact through
`azami team show --team <TEAM>` as the current coordinator and through
`azami team show --operator --team <TEAM>` as the authorized Team
Operator, including after Team end where applicable. Read authorization,
Team state, and notice evidence from the same Ledger snapshot. Keep the views
limited to notice facts. Authors still use the existing result and
history views for their own Reports and Messages. Preserve that
private content's existing recipient rules.

On restart, use existing seating, reconnect and dispatch recovery
entry points to wake eligible work. An ambiguous write or a lost wake
after COMMIT is resolved through the original identity. Suppress
delivery-failure notices about automated notices. The supplemental
facts add neither a separate queue nor a scan of Teams or windows.

SQLite 0024 and PostgreSQL 0020 add the empty pending-fact table and
its Team index. Message and Delivery require a recipient, so they cannot
store a verified loss while the coordinator has no addressable seat.
The addressed path keeps the existing Operator Message
Event and payload version. Sweeping a body leaves the addressed
Message and Delivery evidence available to Team status, so that path
does not write supplemental rows.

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

At publication, arm the existing check-response deadline on the Node,
generation, check ID and Delivery head in the current `recovery_checks`
entry. Route both subscription expiry and the independent notification
wake through the same expiry claim under the existing lock. The
matching response claims the same entry under that lock before any
database wait. Reuse the existing processing flag and slot ownership.
Release the lock before any storage operation.

| First eligible claim | Result |
| --- | --- |
| Subscription reaches the deadline before the wake | The subscription consumes the expired entry and hands its identity to the existing notice writer. The later wake finds no matching entry to claim. Ordinary check recovery proceeds. |
| Notification wake reaches the deadline first | The wake consumes the same expired entry and makes the same recovery release and notice candidate. The subscription cannot expire it again and can continue recovery. |
| Matching response claims before the deadline and waits on storage | The entry stays processing across both expiry attempts. Let the existing response path finish or retire the generation on ambiguous cancellation. A response such as capacity or placement waiting counts as a response. Neither expiry path records a missed check. |

Expiry requires a published, current, still-unclaimed check. A response
that has not claimed it by the deadline cannot resolve that expired
check. A stale wake must not remove a replacement check. Before writing
a notice, recheck the active generation, same Delivery head and open
Task through the existing write path. Discard the candidate if the
head, handoff or eligibility supersedes it before the write. Key the
notice by the original Delivery intent so repeated expiry or a lost
acknowledgement keeps one Message. Release the existing recovery slot
and let normal read-only retries proceed regardless of notice delivery.

A restart may issue a fresh check through ordinary recovery. A forecast
alone cannot establish a prior publication. The known cases of a
capacity retry that never publishes a check and input whose outcome
is unknown are outside this notice. Keep their existing reason and
next-check or input-outcome display and their established recovery
paths. No full-queue or per-window scan is needed.
[Response claim and subscription expiry](../../../apps/server/src/workers/registry/recovery.rs#L88-L255).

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
[Owned Codex turn observations](../../../docs/experiments/worker/codex-owned-turn.md#results).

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
Report. The coordinator may receive this notice even when no
intervention is needed. Accept that case because a final turn and
missing Report are useful facts and ordinary reply waits have no
reliable structured signal. Use the stage 1 Message and Delivery rules
and key by Team, Task and latest committed Report, or its absence. Example: “Azami · member-6 ·
task:build · 14:03 UTC — turn ended with no new Report.”

### Alternatives

| Approach | Report interval and cost |
| --- | --- |
| Start hook plus verified completion | A start hook can provide an exact lower bound if its Ledger watermark is ordered before turn execution. It adds a provider hook, correlation and one Ledger read per eligible start. A synchronous capture also adds a Server round trip on the input path. An asynchronous capture can race a fast Report, so it needs evidence of ordering or must suppress the notice. |
| Previous verified completion to current completion | Keep the latest completion identity and Report boundary per verified attachment, placement and Task on the Server. At each valid completion, compare committed Reports after the previous boundary under the existing writer. Advance the boundary even when a Report suppresses the notice. This eliminates the start hook, start watermark read and start candidate, but still needs a completion observation and Ledger comparison for eligible completions. Losing continuity makes the first completion a new baseline. Preserving that boundary across restart would require recoverable ordered evidence. |
| Existing owned Codex start and final completion | Reuse the two native events to identify the turn and correlate its Report interval. Keep one live candidate per eligible attachment and use an existing or asynchronous ordered boundary. This retains start correlation without installing a start hook or adding a synchronous Server round trip to input. |

Keep the existing native pair for the first implementation. The
completion-to-completion interval can include a Report committed
between turns, including a delayed Report from the previous turn. It
could then suppress the notice for a completed turn that produced no
Report. A Task or seat change between completions also makes the older
boundary inapplicable. Losing that boundary on every reconnect would
skip the first completion even when the verified native pair was
available. Revisit the smaller alternative if the first version can
accept the interval semantics explicitly and a fixture covers
inter-turn Reports, changed assignments, repeated or delayed
completion and observation gaps. Counting every departure from
working as final is a separate behavior change. An approval wait,
interruption, clear, process exit and verified completion convey
different facts in Azami.

An end-only variant can suppress startup noise by treating a newly
delivered Task as busy through its first **correlated** turn. A
Delivery handoff alone does not establish that the next observed
completion belongs to it. An old or empty completion leaves that
initial wait in place. Where the provider exposes reliable Task
input-to-turn evidence, the first matching completion can be
evaluated normally. This variant would reuse Delivery and turn
evidence or need an additional correlation signal. It does not
change coordinator Task-wait semantics in the first implementation.

A transition into a verified approval or input wait could separately
produce one notice per request, including outside turn completion.
A pure decision can consume that edge alongside the completion
edge, but it still needs a provider request identity and evidence the
request remains current. Repeated observations would use the same
notice identity. Keep this outside the first implementation, where
the structured wait only suppresses a completion notice.
[Codex approval-wait observations](../../../docs/experiments/worker/codex-active-turn-attention.md#results),
[Delivery evidence](../../../docs/adr/0004-delivery-and-state.md#worker-and-delivery).
