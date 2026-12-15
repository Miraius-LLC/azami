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
| `azami message write member --member MEMBER-ID` | Address a specific Member in the sender's Team. The sender must be that Team's coordinator. |
| `azami message read [MESSAGE-ID]` | Read the current Member's received Messages. An exact ID can also read a Message the current Member sent. |
| `azami message write --team SOURCE-TEAM-ID --command-id ID` | Check an earlier write's outcome. This form accepts neither a destination nor a body. |

A fresh write reads UTF-8 text only from stdin. Help shows a pipeline or
file redirection and explains the limit. The fresh write allocates a
Command ID before dispatch. The read accepts the standard page options for
inbox reads. Both verbs support `--team NAME-OR-ID` to select the **acting**
seat and `--json` for output. Omission uses the single verified active Team
for the caller. If the caller has several verified Teams, require an explicit
source before testing the destination or the requested send permission.
Never resolve an acting seat from the destination. The verbs use Member
authentication only. `--member` on a fresh write selects the recipient.
Reject extra or conflicting selectors before dispatch.

Reuse the Team naming design in `openspec/changes/name-teams/design.md`
(`name-teams` at `c1cd5e39`). A name is an exact active address within the
sender's stored Operator on the current Server. `coordinator` and `member`
are route words for this positional argument. Teams may still bear those
names. Their immutable IDs, available in the authorized `team list`, address
them here without ambiguity. Help shows the ID form and recommends it when
using a saved address. Immutable ID lookup applies the same authorization
as name lookup. No new address book or name registry is needed.

The Server resolves once to the source Team and Member, the destination Team
and Member, the applicable roles, and placement epochs. A fresh submission
carries that pinned intent. If the caller used a name, the Server also checks
that the name still denotes the same Team at commit. A verified source seat
and durable recipient seat can exist while the recipient's native route is
offline. Native route liveness is unnecessary for a durable write. An absent,
vacant, revoked, closed, or unauthorized destination fails with the same
outward classification. A known placement change produces a stale-target
diagnostic only after the Server establishes authority to see that target.
A new explicit send can resolve a new occupant. An earlier attempt cannot.

The write and read show immutable endpoint IDs. A name shown as send-time
context can become stale. Use `message write member --member MEMBER-ID` to
reply within a Team or the originating Team's immutable ID for coordinator
contact across Teams. A fresh cross-Team write addresses that Team's
**current** coordinator. Help makes clear that this can be a different
person from the Message author. There is no automatic forwarding or
automatic reply on coordinator transfer.

### Atomic write and recovery

Append a versioned Message fact with the Message ID, server sequence and
time, original Command ID, verified source and resolved recipient, pinned
placement epochs, routing purpose, and private content reference. Store
a protected intent digest bound to the command namespace and body.
Use the existing versioned ledger, shared write fences, per-command result,
and private content cleanup. Persist one inbox projection keyed by
recipient Team and Member, one exact Message index, and the optional
notice registration or skip reason. Derive discovery from the committed
state only. Only the dedicated read can retrieve the private body.

Use the same authority fences as seating, naming, and Team closure. Follow
the established ordering between Worker revocation, binding and Team
fences. Within that ordering, take the affected Team fences in stable
Team-ID order (one fence when they match), then the bounded quota keys in
stable order. Recheck the
source credential, recorded ownership, recipient identity and applicable
roles, and original placement epochs inside the write transaction.
Epochs must distinguish movement away and back. Include the content write,
metadata, quota charge, receipt, inbox entry, and notice disposition in the
same commit. The dispatch path opens only after commit. This also keeps the
recipient's inbox independent of provider state.

A same-invocation repeat of a submission uses the identical pinned intent
and Command ID. Check a stored receipt after verifying and matching the
original acting endpoint and before current destination lookup or quota
checks, then compare the recorded intent. Mismatched intent conflicts.
A match returns the original metadata, even when the destination has changed
or the body has expired. Verify current original-source authority before
returning that result. Include the original source placement epoch in the
command scope so replacement and move-back cannot claim the result.
An unentitled caller sees the same failure as a caller without a visible
outcome. A Command ID is global to the Server and cannot claim a second
outcome across verbs.

If the CLI cannot prove the result, it supplies the exact scoped
`message write --team SOURCE-TEAM-ID --command-id ID` command. That form
uses a read-only receipt lookup by original source and Command ID. It does
not consume stdin, resolve a destination, or fall through to submission.
An absent visible receipt cannot prove non-commit while a request is in
flight or authorization is unavailable. Continue to report unknown and
offer the same lookup. A definitively rejected write can be submitted
anew after acting on its diagnostic. This recovery form needs no local
outbox, body copy, or address that could have been reassigned.

### Private inbox and attention

Read using the original Member endpoint and current verified seat authority.
Check the active Team, stable Member identity, and current binding before
returning a page or single body. A reseat of the same verified original
Member may use the inbox. A successor gets their own inbox, even on the
same pane. The owner credential and Worker credential have no body-read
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
30-day boundary at read time and reuse bounded content cleanup. Keep
deduplication metadata without the body after expiry. No body digest is
public.

### Notice admission and load

Register one Message-purpose native notice linked by Message ID, using
existing durable reservations, admission fences, generation checks,
correlation and Receipts. On dispatch and admission check the same
recipient and captured placement, valid Node, active recipient Team, and
current authority for the originally addressed role. A coordinator notice
cannot follow a successor or a role transfer back to an old occupant.
A committed Message remains readable by eligible endpoints independently
of the sender's later seat changes or notice outcome. The Worker verifies
the local binding immediately before native input, using its existing
Codex queue or Claude socket adapter. Render only an opaque reference
and a command such as `azami message read MESSAGE-ID --team TEAM-ID`
with the existing Delivery correlation frame. No body or user-entered label
travels with the notice. A notice requests no Task work or action from
the agent beyond reading if appropriate.

Use at most one native submission after admission. Recovery before
admission keeps the same Delivery ID and existing generation fences.
Uncertain input stays fenced and can only be reconciled by evidence.
Retire stale or expired unadmitted notices explicitly. A pending notice
may expire without touching its Message. Use the existing Delivery
transition for any outstanding admission so native uncertainty remains
recorded. This change uses verified native routes only.

| Limit | Initial policy |
| --- | --- |
| Body | 16 KiB UTF-8, nonblank. Enforce at stdin and Server ingress before buffering beyond the bound. |
| Accepted writes | Up to 20 per sender and 60 per recipient in a rolling minute per Server, using immutable Team and Member keys and Server time. |
| Read pages | 20 by default, 50 maximum, scoped to one authenticated inbox. |
| Native notice backlog | At most eight notices awaiting a native attempt per recipient and 256 per Server, with a five-minute queue deadline for unadmitted notices. |

Quotas count only new committed writes and are shared across Nodes.
Check and charge them atomically against the Server clock, using bounded
indexes or counters. Quota state does not reveal recipient activity to
unauthorized callers. Enforce the native backlog caps atomically with
registration. At capacity, record the Message and a skipped notice.
Give Message notices their own pending budget, keep ordinary Task offers
ahead of them, and never let a full Message backlog occupy Task queue
capacity. Reconciliation of admitted input can continue after the queue
deadline without sending new input. Once dispatch records uncertainty, it
releases the queue slot and keeps the durable input fence. Limits are
initial release policy with no new configuration surface.

### Diagnostics and release

Typed failures drive the code, exit status, retry safety, and scoped next
commands. Terminal prose is localized in English and Japanese. JSON prose
is English. Echo only verified identifiers required for recovery.

| Situation | Guidance |
| --- | --- |
| Missing or conflicting address, invalid text, or a recognized credential | Say the write was rejected and why. Show `azami message write --help` for the supported form. Omit the submitted body and any secret match. |
| No eligible or one of several verified seats | Explain that one current seat is required. Show `azami member self` or the authorized source Team choices and how to select one. |
| Destination unavailable or changed | Explain that the write records nothing. Offer `azami team list` to a verified coordinator choosing a Team, `azami member list --team SOURCE-TEAM-ID` to a coordinator choosing a same-Team Member, or `azami member self` for an own-coordinator address. |
| Throttled | Confirm no commit, show a retry-after interval computed from the applicable bounds, and direct the caller to repeat the intended write after the interval. |
| Write result unknown | Show the Command ID and the scoped receipt lookup. Do not claim the request was rejected. |
| Notice skipped, pending, or uncertain | Confirm the Message ID was recorded and describe the known notice state without claiming the recipient saw it. The recipient can use `message read`. |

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
- Read-only reconciliation leaves some writes unknown until a receipt is
  visible. It avoids another submission based on a mutable name or seat.
- Rate and retention limits bound body and notice load. The ledger keeps
  compact command metadata so an expired body cannot make an old send new.
