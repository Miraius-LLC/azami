# Design

## Context

[ADR 0004](../../../docs/adr/0004-delivery-and-state.md) separates durable
acceptance, Worker handoff, and agent turn evidence. Task and cancellation
admission use Task state. A correspondence notice needs its own eligibility
predicate while using the same Delivery evidence and verified native adapters.
The [research](../../../docs/research/cross-team-message.md) records the
mailbox, native pointer, and native body options. The pointer combines an
addressed alert with a single private store for the text.

## Goals / Non-Goals

Keep correspondence separate from Task lifecycle and seat control. The initial
interface has one recipient, one plain-text body, and two verbs. Replies are
explicit writes. Threads, attachments, broadcasts, automatic replies, read
receipts, and federation are outside this change.

## Decisions

### Command surface and addressing

| Form | Meaning |
| --- | --- |
| `azami message write coordinator` | Address the current coordinator of the sender's Team. |
| `azami message write TEAM-NAME-OR-ID` | Address the current coordinator of an explicitly selected Team. A cross-Team sender must be a coordinator. |
| `azami message write member --member MEMBER-ID` | Address another seated Member in the sender's active Team. The coordinator can also address their own seat. |
| `azami message read [MESSAGE-ID]` | Read the current Member's received Messages. An exact ID can also read a Message the current Member sent. |
| `azami message write --team SOURCE-TEAM-ID --command-id ID` | Check an earlier write's outcome. This form accepts neither a destination nor a body. |

A fresh write reads UTF-8 text only from stdin. Help shows a pipeline or
file redirection and explains the limit. The Server issues the fresh write's
Command ID as part of preparing its pinned destination. The read accepts
the standard page options for inbox reads. Both verbs support `--team NAME-OR-ID` to select the **acting**
seat and `--json` for output. Omission uses the single verified active Team
for the caller. If the caller has several verified Teams, require an explicit
source before testing the destination or the requested send permission.
Never resolve an acting seat from the destination. The verbs use Member
authentication only. `--member` on a fresh write selects the recipient.
Reject extra or conflicting selectors before dispatch. For an explicit
`--command-id`, reject a positional destination, `--member`, and a supplied
redirected or piped body. Lookup accepts terminal stdin or the OS null
device. Reject pipe and file input without reading from it, including a
pipe whose producer has yet to write. Show `</dev/null` in shell guidance
so automated callers can use the lookup regardless of inherited stdin.

Reuse the Team naming design in `openspec/changes/archive/2026-12-17-name-teams/design.md`
(`name-teams` at `c1cd5e39`). A name is an exact active address within the
sender's stored Operator on the current Server. `coordinator` and `member`
are route words for this positional argument. Teams may still bear those
names. Their immutable IDs, available in the authorized `team list`, address
them here without ambiguity. Help shows the ID form and recommends it when
using a saved address. Immutable ID lookup applies the same authorization
as name lookup. No new address book or name registry is needed.

The seated `member list --team TEAM` requests an ID-only projection of the
explicit active Team from the status read. The read checks the existing
Member binding in its ledger snapshot. Recipient IDs come from the current
bound occupants and follow the same self-address rule as Message writes.

Each preparation resolves the source and destination Teams and Members,
their roles, and their placement epochs. If the CLI does not receive the
preparation response, it can prepare again within the original invocation
deadline and use the newly resolved destination. Once the CLI receives
the preparation it will use to submit, submission, retries, and lookup
keep its pinned intent and Command ID. If the caller used a name, pin its
allocation Event ID from the active-name projection alongside the Team ID.
Populate that projection field on creation and every rename, including a
rename back to a previous name. Inside the shared naming fence compare both the
Team ID and allocation Event ID. A release, reassignment, or return to the
same Team invalidates the pinned name. An immutable Team ID address needs
only the endpoint and authority checks. A verified source seat
and durable recipient seat can exist while the recipient's native route is
offline. Native route liveness is unnecessary for a durable write. An absent,
vacant, revoked, closed, or unauthorized destination fails with the same
outward classification. A known placement change produces a stale-target
diagnostic only after the Server establishes authority to see that target.
A new explicit send can resolve a new occupant.

The write and read show immutable endpoint IDs. A name shown as send-time
context can become stale. Use `message write member --member MEMBER-ID` to
reply within a Team or the originating Team's immutable ID for coordinator
contact across Teams. A fresh cross-Team write addresses that Team's
**current** coordinator. Help makes clear that this can be a different
person from the Message author. There is no automatic forwarding or
automatic reply on coordinator transfer.

### Atomic write and recovery

The versioned `message_recorded` Event records acceptance by the sender at
its ledger sequence. It contains no body and does not reconstruct the
mailbox. The versioned row in `azami_messages` is the durable authority
for the original source and recipient, scoped intent (including placements,
route and protected body digest), acceptance time and expiry. Use its
command and sequence indexes for reconciliation and its recipient index
for inbox reads. The private bytes live in `azami_message_bodies` at the
same sequence. Only `azami_messages` stores the expiry. Store the metadata,
bytes, ledger Event, command result and notice disposition atomically.
Only the dedicated read can retrieve the private body.

Select at most 128 sweep candidates from a partial index on
`azami_messages (expires_ms, sequence)` for rows with `body_swept = 0`.
Select candidates before looking up their bodies. Refund retained bytes,
delete the bodies and mark the whole batch swept in one ledger writer
transaction. A rollback leaves the batch eligible. An expired Message
whose body is already absent can leave the index without any refund.
Swept metadata stays available for receipts and inbox reads.

Verify the operational SQL with `EXPLAIN QUERY PLAN` on SQLite and
`EXPLAIN` on PostgreSQL. With 512 retained bodies and 0 or 100,000 swept
receipts, both engines use the partial expiry index for the candidate
range at an empty cutoff and at a cutoff that fills the 128-row batch.
With 100,000 swept receipts, neither engine scans the Message table
for the refund or marker update. PostgreSQL can choose sequential joins
on the small fixture. This check covers plan shape without measuring latency.

#### Migration and restore handoff

Land the Team-name migrations (PostgreSQL 0004, SQLite 0008) before the
Message migrations (PostgreSQL 0005 and 0006, SQLite 0009 and 0010). A disposable database
created with only the Message branch has skipped the Team-name migration.
Recreate it from the integrated branch. Once the branches are combined,
exercise an explicit upgrade on each backend starting from the exact
production migration prefix through Team names, with a saved Team name,
before registering a new reader and sending a Message. Keep the original
migration checksums and verify the existing name and new Message survive.
For the integration fixture, follow the partial `Migrator` and
`migrate_with` pattern in the storage migration tests. Use production
migration entries through PostgreSQL 0004 or SQLite 0008 to initialize the
empty database, save a Team name, then run the full explicit migrator.
Compare the applied version and checksum prefix before and after, and
assert that only the Message tables and the separate notice migration were added.
Read the original name and run a Message write and exact read using the
same fixture.

In the startup guard's versioned logical snapshot, cover all rows and
columns of `azami_messages`, `azami_message_bodies`, and
`azami_message_notices` on both backends.
Bind them to the same cutoff and locked pre-write recheck as the Event
and command result. Verify that no swept Message retains a body and that
Messages whose expiry was after the backup cutoff have a body. Omit row
values from evidence. Refuse a restore that loses or changes any of these
rows while preserving the ledger Events and command results. An expired Message may already lack its body in the
captured source. The restore still has to match that captured state.

The recommended recovery policy is to rebuild
`azami_message_body_usage` under the writer lock from all physically
retained bytes (including expired rows awaiting cleanup), with both
recipient totals and the Server total. Close every open preparation on
actual restore admission by deleting `azami_message_preparations` without
touching committed receipts. Do both in the admission transaction after
verification, before serving reads or writes. Ordinary restarts leave open
preparations intact. The startup guard owns this integration.

Use the same authority fences as seating, naming, and Team closure. Follow
the established ordering between Worker revocation, binding and Team
fences. Within that ordering, take the affected Team fences in stable
Team-ID order (one fence when they match), then the bounded quota keys in
stable order. Recheck the source credential, recorded ownership, recipient
identity, applicable roles, and placement epochs inside the transaction.
Epochs must distinguish movement away and back. Include the content write,
metadata, quota charge, receipt, inbox entry, and notice disposition in the
same commit. The dispatch path opens only after commit. This also keeps the
recipient's inbox independent of provider state.

A same-invocation repeat of a submission uses the identical pinned intent
and Command ID. Check a stored receipt after verifying and matching the
original acting endpoint and before current destination lookup or quota
checks, then compare the recorded intent. Mismatched intent conflicts.
A match uses the original receipt, even when the destination has changed
or the body has expired. Verify current original-source authority before
returning that result. Include the original source placement epoch in the
command scope so replacement and move-back cannot claim the result.
An unentitled caller sees the same failure as a caller without a visible
outcome. A Command ID is global to the Server and cannot claim a second
outcome across verbs.

Use a bounded preparation record in the storage adapter when resolving
the destination. It contains the minted Command ID, original source
scope, pinned destination and intent digest, and a Server deadline two
minutes after preparation. It contains no body. Return the ID to the CLI
before it submits the body. Submission requires that exact open record
and cannot create or reopen one. A committed write consumes the
preparation in the same transaction as its receipt. The minting path
must never intentionally reuse an ID.

### Shared Formation transport

Use Prepare and Execute on one transport for inbox
reads, exact reads and explicit Command ID lookup. Preparation selects
the verified active seat and binds the read intent. Execution calls the
existing authorized read snapshot. Explicit lookup never submits a
Message.

Prepare and Execute use one transport for fresh sends. Prepare
selects the acting seat and creates the existing durable Message
preparation in one writer transaction. It verifies the Worker
registration, placement Event and live observation in that transaction.
Reuse the existing destination resolution and quota checks on that
transaction. Roll back the preparation if proof cannot be issued.
The CLI rechecks the local pane and session after the reply and before
sending the body. If it stops here, the unused reservation expires under
the existing caps, deadline and sweep. No cancellation RPC is needed.

Execute classifies Submit as a write and consumes its proof inside the
submission transaction at the authorization boundary. Pin the first
received Command ID. All subsequent operations use that ID and the
existing preparation or receipt. Reissuing proof cannot insert a
reservation, extend its deadline or resolve the destination again. After
possible dispatch, reconcile by lookup. A pending lookup permits at
most one resubmission by the invocation holding the original body.
Pending is not proof of non-dispatch. The existing writer fence and
intent check make resubmitting that ID safe. Missing or expired rows and
lost seat authority stop recovery. Before receiving an ID, the CLI may
retry the fresh preparation within the original invocation deadline.

Proof preparation does not fetch the body or disclose a receipt. Message
uses the shared Worker bearer and Formation proof. Preserve Message's
typed refusals and redaction. The shared Connect transport caps the
request envelope at 4 MiB, including JSON escaping and metadata. After
decoding the request, Execute checks the 16 KiB Message body limit
before calling storage. Task Reports retain their 64 KiB body limit.

Reuse bounded Server maintenance to close expired preparations by removing
their open records. Run the sweep on startup and at least every 30 seconds
while the Server is healthy. Scan by earliest deadline. Closure and submission
take the same per-command fence in the storage transaction. Inside that
fence, a fresh submission requires the original open record and an unexpired
deadline. A submission that has passed these checks under the fence may
commit across the deadline. Closure removes the preparation under that same
fence without touching any committed receipt. A definitive refusal can close
its preparation likewise. A removed preparation cannot admit a delayed
submission, including after restart or clock rollback. A matching receipt
can still reconcile a previously committed submission without writing again.

Limit open preparations to 4,096 per Server and 64 per source Member.
Consuming or closing a preparation releases its slot in the same transaction.
Reject a full open quota before issuing a Command ID. Preparation reserves no
body capacity. Retain only committed receipts for historical reconciliation.

If submission becomes uncertain, show this command:

```sh
azami message write --team SOURCE-TEAM-ID --command-id ID </dev/null
```

This form checks authority, the preparation and any receipt in one read
snapshot. For an authorized matching receipt, report `recorded`, the original
Message and endpoint IDs, and the current durable notice state from the same
snapshot. Read that state from the notice disposition or Delivery, including
suppression and expiry, rather than replaying the state returned at first
write. For a still-open preparation, report `pending` and offer the same lookup.
For a missing or out-of-scope outcome, including after closure, return one
unavailable result. Explain that a commit remains possible, stop automatic
recovery, and tell the caller to confirm with the intended recipient through
an existing authorized channel before deciding whether a new send is needed.
Supply no resend or destination-resolution command. This path needs no local
outbox or retained body.

### Private inbox and attention

Read using the original Member endpoint and current verified seat authority.
Read the active Team, stable Member identity, current binding, Node
revocation state, and requested body from one authorization snapshot per
read. Establish that snapshot under the existing authority fences for any
relevant state outside it. The instant the snapshot is established is the
revocation cutoff for the read. A seat or Node invalidation effective by
that instant denies the request. A later invalidation applies to subsequent
reads, including the next page. Materialize the body from that same snapshot.
Page tokens establish a traversal position only. A reseat of the same verified
original Member may use the inbox. A successor gets their own inbox, even
on the same pane. The owner credential and Worker credential have no body-read
route. A revoked seat cannot use a previously issued page token to read.
Keep read authorization independent of native adapter availability or an
open notification lease. A successful read establishes that the authorized
read was served. Keep the read side effect free and do not publish read or
unread status to either endpoint. Native receipts describe handoff or turn
evidence only.

Use the Server sequence for deterministic paging, with an opaque token
bound to the endpoint, snapshot high-water mark, and last sequence.
List first pages from newest to oldest. A refresh starts a new snapshot.
Read at most 20 rows by default and 50 at most. An exact read can use the
ID in the notice, scoped to the immutable recipient Team ID in the
command. Missing and unauthorized exact IDs have one outward failure.
Terminal mode safely renders body text and any displayed labels. JSON uses
normal string encoding. Apart from authorized read output, omit submitted
text from instrumentation, errors, command arguments and diagnostics,
including unknown-outcome guidance. Reuse the ledger credential detector
on the body before persisting it to private content storage. Apply the
30-day boundary at read time and reuse bounded content cleanup. Before that boundary, a missing
body for an authorized Message is a storage-integrity error. The expiry
applies to the Server-managed body only. Help for `message read` explains
that authorized output can remain in tool transcripts, agent conversation
histories, or saved files after Server expiry. Keep deduplication metadata
without the body after expiry. No body digest is public.

### Notice recovery, admission and load

When a native notice is registered, commit its Message ID, original Delivery
ID, pinned endpoint and deadline with the Message. The Server's storage-backed
Message notice scanner discovers committed, never-reserved notices at startup
and on Worker reconnection, then follows normal dispatch wakeups and periodic
pending scans. Discovery includes registrations before any prior scan cursor
and does not use the Task-specific reoffer predicate. Temporary Worker absence
or capacity leaves an eligible notice pending until its deadline. A full
Worker notice slot reports capacity before input admission so the Server can
reoffer that attempt on the same connection.

Normal dispatch and recovery share the same conditional reservation under
the serialized storage write. Recheck that there is no prior reservation,
admission, input evidence or terminal disposition, and verify the current
Worker connection generation before committing exactly one initial reservation
for the original Delivery ID. Send the offer only after that reservation
commits. If the immediate observation check fails after commit, return the
unpublished notice to the existing pre-input retry path under the current
generation. Keep the Worker stream open after retry is confirmed or the
notice is already ineligible. If retry cannot be confirmed, fail the stream
so the next generation can recover the same Delivery ID.
If the reservation exists, use fenced reoffer for the same ID only
when eligible and before admission. Expiry or invalidation of the pinned Team,
role, seat or Node terminalizes the unadmitted notice as expired or suppressed,
including when its Worker is offline. Terminal state is durable and releases
pending capacity. Use existing admission fences, correlation and Receipts.
On dispatch and admission check the same
recipient and captured placement, valid Node, active recipient Team, and
current authority for the originally addressed role. A coordinator notice
cannot follow a successor or a role transfer back to an old occupant.
A committed Message remains readable by eligible endpoints independently
of the sender's later seat changes or notice outcome. The Worker verifies
the local binding immediately before native input, using its existing
Codex queue or Claude socket adapter. Include the original sender’s Team and
Member IDs from the Message record in the existing notice candidate query.
Render the IDs and a command such as `azami message read MESSAGE-ID --team TEAM-ID`
with the existing Delivery correlation frame. No body or user-entered label
travels in any Worker-bound notice RPC. The notice gives one scoped command
to read the Message, then tells the recipient when to continue, reply, and
write a Task Result. The installed skills show how to read the inbox from a
verified seat when an expected notice has not arrived.

Use at most one native submission after admission. Recovery before
admission keeps the same Delivery ID and existing generation fences.
Uncertain input stays fenced and can only be reconciled by evidence.
A pending notice may expire without touching its Message. Use the existing
Delivery transition for any outstanding admission so native uncertainty remains
recorded. This change uses verified native routes only.

| Limit | Initial policy |
| --- | --- |
| Shared request envelope | 4 MiB at the Connect transport. |
| Message body | 16 KiB UTF-8, nonblank. The CLI bounds stdin and the Server checks decoded bytes before calling storage. |
| Stored bodies | At most 1 GiB per Server and 64 MiB per recipient Team and Member. Count persisted UTF-8 bytes, including expired bodies until deletion. These are logical body limits, independent of database overhead. |
| Accepted writes | Up to 20 per sender and 60 per recipient in a rolling minute per Server, using immutable Team and Member keys and Server time. |
| Read pages | 20 by default, 50 maximum, scoped to one authenticated inbox. |
| Native notice backlog | At most eight notices awaiting a native attempt per recipient and 256 per Server, with a five-minute queue deadline for unadmitted notices. |

Quotas count only new committed writes and are shared across Nodes.
Check and charge them atomically against the Server clock, using bounded
indexes or counters. Charge body bytes in the same transaction as the
Message and release them in the deletion transaction. Sweep at most 128
bodies per transaction with set-based deletion and quota refunds. Refund only
the selected recipients and Server totals. Roll the batch back on any failure
and leave completed batches intact. The Server budget
limits aggregate retention independently of the send rate. The recipient
budget keeps one inbox from consuming the deployment budget. When either
budget is full, reject the new write without a Message or a notice. Keep
existing bodies until their normal expiry and cleanup. Do not evict earlier
Messages or queue the rejected write. Show one capacity diagnostic without
revealing storage use, the exhausted budget, or a guaranteed retry time.
Quota state does not reveal recipient activity to unauthorized callers.
Enforce the native backlog caps atomically with registration. At capacity, record the Message and a skipped notice.
Give the Worker a FIFO of three pending Message notices. Keep ordinary Task
offers ahead of this FIFO and keep their queue capacity separate. Reconciliation of admitted input can continue after the queue
deadline without sending new input. Once dispatch records uncertainty, it
releases the queue slot and keeps the durable input fence. Limits are
initial release policy with no new configuration surface.

### Diagnostics and release

Typed failures drive the code, exit status, retry safety, and scoped next
commands. Terminal prose is localized in English and Japanese. JSON prose
is English. Echo only verified identifiers required for recovery.

In this table, **lookup** is the exact command with the original source
Team ID and Command ID. An empty command list ends automatic recovery.
A retry-safe lookup repeats only the lookup. All write failures below
leave automatic submission disabled once control returns to the caller.

| Situation | Code | Exit | `retry_safe` | `next_commands` and guidance |
| --- | --- | ---: | --- | --- |
| Missing or conflicting destination, invalid text, or body supplied to lookup | `invalid_arguments` | 2 | false | `azami message write --help`. Explain the supported input without echoing it. |
| Recognized credential in the body | `ledger_contains_secret` | 2 | false | `azami message write --help`. Explain that the supplied text was rejected without quoting it. |
| No verified active source seat or several eligible source seats | `message_source_seat_required` | 6 | false | `azami member show`. Explain how to select a verified seat. |
| A sender without the coordinator Role addresses a different Team | `message_cross_team_coordinator_required` | 5 | false | Base the refusal on the verified source seat and selector. Suggest `azami message write coordinator` to request a relay. |
| Destination missing, unseated, inactive or unavailable to this caller | `message_destination_unavailable` | 5 | false | Keep hidden targets opaque. Use `azami team list` for authorized cross-Team discovery and `azami member list --team SOURCE-TEAM-ID` to find peers. |
| Authorized destination or name allocation changed | `message_destination_changed` | 5 | false | Use the same scoped inspection commands. Explain that the pinned write was rejected. |
| Pinned command conflicts with recorded intent | `ledger_command_conflict` | 5 | false | Lookup for the original verified actor, without suggesting a new write. |
| Write rate exceeded | `message_rate_limited` | 5 | false | Empty. Explain that nothing was sent and give the Server's retry-after interval for a new, deliberate action. |
| Stored body or open preparation budget exhausted | `message_capacity_exhausted` | 5 | false | Empty. Explain that nothing was sent and that maintenance can free capacity. |
| Write reply lost and outcome unknown | `client_outcome_unknown` | 9 | false | Lookup. Explain that sending again may duplicate the Message. |
| Lookup sees an open preparation | `message_outcome_pending` | 9 | true | Lookup. Explain that the write is unsettled and give the remaining time to the preparation deadline if known. |
| Lookup temporarily cannot reach the Server or times out | `client_unavailable` or `client_deadline_exceeded` | 8 or 7 | true | Lookup. Explain the transport failure without implying a write outcome. |
| Lookup cannot verify the original outcome | `message_outcome_unavailable` | 9 | false | Empty. Explain that a commit remains possible and ask the caller to confirm with the intended recipient through an existing authorized channel before deciding whether to send again. |

Prepare emits the cross-Team refusal as Connect `FailedPrecondition`
before destination resolution or reservation. With a newer Server and a
CLI predating this code, Prepare stops the invocation at
`client_server_error_unknown` (exit 14). Upgrade the CLI for the relay
guidance and exit 5.
| Exact read missing or not visible | `message_not_found` | 5 | false | `azami message read --team SOURCE-TEAM-ID` for the verified reader's inbox. |

A recorded write or authorized receipt lookup succeeds independently of the
notice state. Return the Message ID and report the notice status separately.
For a pending notice, use the pinned binding from the existing write or read
snapshot and the Server's current Worker observation to distinguish a
temporarily unusable seat from a queued notice. Apply the same interpretation
to each announcement recipient. Keep durable terminal outcomes and uncertain
input ahead of live observation. Use the existing read-only Command ID lookup
for later checks. If a seat is withdrawn or now has a different pinned
binding, the old notice remains suppressed. Restoring the original
observation before expiration leaves the existing offer path eligible.
Tell the sender that the recipient can use `message read` in their
private inbox, subject to normal authorization and body retention. Notice
evidence does not establish that the recipient read or replied.

Use the fresh v0.0.3 ledger with matching CLI, Server, and Worker. Land
`name-teams` before enabling name addresses. Update the storage
compatibility declaration and generated protocol bindings in the
implementation. ADR 0004 already owns private content, Delivery evidence,
and Worker boundaries. This change specifies a new use of those contracts.

## Risks / Trade-offs

- An alert can be deferred, queued behind a runtime question, or lost.
  Keep the mailbox readable and distinguish known notice evidence from
  attention.
- Endpoint-scoped privacy means a successor cannot recover private messages
  from a predecessor. A new sender can explicitly address the newly
  authorized occupant when appropriate.
- Defer the 24-hour history of uncommitted attempts and its per-Member and
  per-Server eviction rules. Revisit if unavailable lookups repeatedly require
  manual confirmation after lost submissions or responses.
- Rate and retention limits bound body and notice load. The ledger keeps
  compact command metadata so an expired body cannot make an old send new.
