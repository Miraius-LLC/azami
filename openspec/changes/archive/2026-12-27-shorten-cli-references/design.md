# Design

## Context

The clean `0.0.3-dev` binary at `9f2d146d` was inspected with
`message read --help`, `message write --help`, `task read --help`,
`task write --help`, `task wait --help`, `task create --help`, and
`team show --help`. A read-only seated Message inbox call succeeded without
`--team` and returned an 86-character canonical Message ID in JSON. A Team
scoped Task list returned custom `task:` IDs. The installed help exposes the
positional Task and Task-creation Member selectors alongside their flags.
Message write help requires an explicit destination form and shows both source
scope and a full Command ID for reconciliation. Team show already accepts a
positional name or immutable ID.

The [command length survey](../../../../docs/research/command-length.md) supplies
the synthetic values used below. Counts are ASCII characters for a complete
invocation, excluding the newline. Candidate commands describe this proposal.

| Surface | Current shape | Proposed routine shape | Survey example |
| --- | --- | --- | --- |
| Worker Message notice · exact read | `azami message read 'message:message-write-…' --team='run:…'` | `azami message read 1a2b3c4d` | 141 → 27 |
| Same-Team Message reply | `azami message write member --member 'member-8' --team 'run:…'` | `azami message write member member-8` | 80 → 35 |
| Sender recovery · Message receipt lookup | `azami message write --team='run:…' --command-id='message-write-…' </dev/null` | `azami message write --team='run:…' -c 'message-write-…' </dev/null` | 158 → 148 |
| Task exact report read | `azami task read 'task:assign-…' --team='run:…'` | `azami task read 1234abcd` | 96 → 24 |
| Worker Task Delivery · Result instruction | `azami task write --team='run:…' --task='task:assign-…' --kind result` | `azami task write 1234abcd -k result` | 118 → 35 |
| Worker Task Delivery · scope and acceptance | `azami task list --team='run:…' --json` | `azami task list --json` | 56 → 22 |
| Report recovery · retry with the original Result input | `azami task write --team='run:…' --task='task:assign-…' --kind=result --command-id='report-…'` | `azami task write 'task:assign-…' --team='run:…' -k result -c 'report-…'` | 173 → 152 |
| Interactive Team status | `azami team show --team='run:…'` | `azami team show` or `azami team show example` | 49 → 15 with an inferred seat |

The existing single-eligible-Task form `azami task write --kind result` is
already 30 characters. A short explicit Task selector serves a different case.
The notice and Task Delivery reductions apply only when the short output is
eligible. Collision fallback, inbox paging, saved targets, and Machine
trailers are excluded from these savings. The Task Delivery counts cover its
two command lines and exclude labels, header IDs and the body.
The reference shape comes from
[Message ID construction](../../../../packages/storage/src/ledger/messages.rs#L254)
and [Task ID construction](../../../../apps/server/src/run_commands.rs#L785).
The [Worker renderer](../../../../apps/worker/src/delivery.rs#L1461) currently
includes the full Message ID and recipient Team. The [receipt lookup
formatter](../../../../apps/azami/src/team_messages.rs#L312) pins the source Team
and Command ID.

## Goals / Non-Goals

- Shorten repeated human and agent commands from a verified seat and give
  saved, automated, or recovery commands a canonical form.
- Preserve exact-ID lookup, authorization, idempotency, replay, and delivery
  correlation. Keep opaque paging and wait cursors byte-for-byte.
- Keep Team naming, release compatibility policy, and destructive operations'
  target requirements. Leave short Delivery/Receipt IDs and cursor encodings
  to a separate proposal.

## Decisions

### Parse shorthand at typed entry points

Accept exactly eight ASCII hexadecimal digits, with either input case.
Render lowercase and omit the object prefix. A Message reference is the
first eight digits of the 64-digit generated suffix of
`message:message-write-<hex>`. A Task reference is the first eight digits
of the 32-digit suffix of `task:assign-<hex>`. Only canonical IDs with these
known shapes participate. A custom Task ID with another shape and any
noncanonical legacy Message ID remain usable by their exact full IDs. The
object and parameter determine which ID kind the parser accepts.

For the initial release use the full canonical ID as the collision fallback.
This avoids a second family of abbreviated lengths, while keeping previously
copied long IDs and all JSON identity fields usable. Never derive a Command
ID, correlate a Receipt, or address a Team by stripping prefixes or matching
the last eight characters.

### Resolve Messages inside the authorized read snapshot

Resolve the source Team through the ordinary verified-seat selection before
looking up the Message, with explicit `--team` available when seats are
ambiguous. Preserve the exact read's sender-or-recipient filter, body
retention, and final live authorization check. A reference is eligible only
when it identifies one canonical Message in this Ledger, including metadata
for expired bodies. Choosing uniqueness across the Ledger prevents an old
unscoped notice from addressing an unrelated Message after a seat change.
That check selects an identity only. The read still requires authority for
that specific Message in the chosen Team.

If the reference has no authorized match, return the existing generic
not-found response. If there are two authorized matches, a typed ambiguity
may direct the caller to copy a full ID from an authorized record. If a
collision cannot be established from authorized results, use the same generic
refusal and recovery hint as an unavailable reference. Return no hidden IDs,
counts, Team names, or content. A caller who already knows a visible reference
may infer that another matching record exists if the short lookup later
refuses while the full ID still works. This is an accepted limit of
Ledger-wide uniqueness in the single-Operator deployment. Expired bodies
still reserve their references through retained Message metadata
([read and retention paths](../../../../packages/storage/src/ledger/messages.rs#L1258)).
Do not enable abbreviated reads in a future design that removes this metadata
unless it preserves the non-redirection rule.

Use an indexed prefix range or a derived indexed column over the current
canonical keys. Check uniqueness and authorization in the current read
transaction. Check eligibility in a read-only snapshot for the selected offer before handoff.
Reuse the enrolled seating search to replay only active candidate Teams for
the recipient Node and pane outside the reservation writer. If the recipient
binding cannot be verified through that search, use full commands. Emit a short Message
notice only when the recipient's window and session select the intended
Team uniquely. The Worker and the CLI in its windows use the same installed
azami executable. Replacing it is followed by restarting the Worker, so
the Worker needs no separate check of the receiving CLI version. If the
reference or recipient Team is ambiguous or unavailable, use the full Message
ID and explicit immutable Team in the notice. The offer retains its full ID. The hook reconstructs the full Delivery ID
from the trailer.

After a seat change or later collision, select the original Team and open its
authorized inbox. If the notice omitted the destination Team and it is unclear,
ask the sender which Team to use. Open the inbox with
`azami message read --team='run:…' --json`, follow the returned page token
with `--page-token`, and copy the full
`message_id` for an exact read. The sender can look up the recorded outcome
with the original immutable Team, full Command ID, and `</dev/null`.
This is a receipt lookup and does not send another Message.

### Keep native notices compact

Use one localized address line with current Team names where available and
immutable Team IDs as display fallback. Omit the recipient address when
the scoped short command can be used. For Tasks, keep the Task selector,
the Result and scope commands, and the supplied body. Keep repeated work
and reply instructions in the Agent skills. Explicit commands keep
immutable Team IDs. A text read of one exact Message prints its body or
expiry notice without a repeated identity heading. Inbox listings still
show the full Message ID and sender for selection and replies.

Emit a final `[azami-delivery:v3 1234abcd]` trailer. Draw four bytes of OS
randomness for each native bind and encode them as eight hexadecimal digits.
The Server registers its SHA-256 digest and canonical Delivery ID atomically
with the bind. A digest previously assigned to another bind is never reused.
On collision, use the canonical Delivery ID encoded in the version 2 frame
with its independent 128-bit challenge. The hook can read version 1 and 2
frames already in flight.

The continuation classifier recognizes the shared `[azami-delivery:` prefix,
including malformed versions. Receipt acceptance also requires the
authenticated Worker, its original verified native session, a durable input
admission, the bound challenge, and the existing receipt fence. The writer
checks admission for the exact registered bind regardless of whether the
receipt uses the short or complete Delivery ID. Continuation classification
excludes every marked prompt even when receipt forwarding fails.

Admission
precedes submission. A matching marker in the same session can establish a
receipt before the genuine input is consumed if it was copied or guessed.
With one eligible bind and `q` blind guesses, the success probability is
at most `q / 2^32`. It scales with the number of eligible binds if there
are several. The eight-digit reference is an explicit trade-off for shorter
routine notices. A visible marker can be copied in the same session, and
hashing the reference does not make its 32 bits stronger.

On every verified native route, include the live private Message after
admission, up to the Message size limit. It can persist in that agent's
conversation history. An unavailable body keeps the scoped read command.
A read command alone needs another Server round trip, so a recipient could be
notified and still fail to read the Message. The private input permit ends at the earliest of the input lease,
notice deadline, and body expiry. Before sending bytes, the Worker checks
that deadline again and reports definitive non-submission if it elapsed. The Codex adapter sends JSON-RPC directly to the protected local
App Server WebSocket on Unix and verifies the socket peer's user. If the
default control socket is absent, an App Server on stdio queues the input
for a standalone session using the same thread ID and persisted queue.
Neither Codex transport puts bodies in argv. An invalid socket never triggers
a second route. [Codex queue implementation](https://github.com/openai/codex/blob/rust-v0.178.0/codex-rs/tui/src/session_queue_commands.rs).
An enqueue acknowledgement does not record a receipt. The native TurnStarted
hook still establishes the receipt.

The Message sender label abbreviates generated `member-` IDs with 64
lowercase hexadecimal digits to the first eight digits followed by an
ellipsis. Replies use the full sender ID returned by `message read --json`.

With the rendered Japanese fixtures, a Message pointer falls from 144 to
85 Unicode characters, or 56 when the nine-character sample body is
included. A Task notice with the same body falls from 174 to 136. The
counts include line breaks and the trailer.

The original seated sender can look up a recorded send with `message
write -c SHORT </dev/null`. Explicit Operator mode supports the same
lookup for a recorded announcement by that Operator. The lookup shares
the Message prefix query and original sender check. Announcement children
still count toward prefix collisions, but only the root can return the
announcement receipt. The receipt carries the canonical root Command ID
so a short lookup returns the full ID in text and JSON. The lookup cannot
submit a Message or return a pending preparation by its short reference. Recovery instructions for uncertain
operations keep the immutable Team and complete Command ID. Task commands
that can write still require the complete original Command ID. Owner rebind
uses a signed target carrying the original placement, native session, and
generation and keeps that signed value.

### Resolve Tasks across the Ledger and pin the selected Team

Use the same Ledger-wide uniqueness rule for Task references, with the
retained Task identity consisting of the immutable Team and the full Task
ID. Count closed, canceled, and expired records as well as open Tasks.
If a full Task ID occurs in two Teams, they count as two identities.
The lookup is independent of list filters and pages. A unique candidate
is usable only in the already selected Team and under its ordinary
authority. The conflict diagnostic and its inference limit are the same
as for Messages.

For reads, an initial wait, and a first Report, one applicable verified
seat can supply the Team. Several applicable seats need explicit selection.
Resolve the first Report or wait targets in Prepare and carry the full
IDs and immutable Team into Execute, continuations and reconciliation. Apply
ordinary Report or ReadReports authority to resolved short targets before
issuing a proof. Use the same error for unauthorized and unavailable short
references.
Deduplicate wait targets under the existing rules and revalidate authority
and state before writing. A retry or result recovery command uses the
original full Task and Command IDs, Team, kind, and input as applicable.
Task close and cancel keep their explicit full targets. A Task Delivery can
shorten its routine Result and scope commands only with a unique Task
reference, and an unambiguous recipient Team.
Otherwise, use full scoped commands.

### Shorten commands without changing their meaning

Existing scope rules already allow a seated Message sender to omit the
source Team. Use that in everyday help, skill, and reply examples. Add
`message write member MEMBER` alongside the flagged spelling, with the same
explicit recipient requirement and conflict handling for simultaneous forms.
Use exact active Team names for interactive targets when the name is
unambiguous. Preserve `run:` for recovery, saved cross-Team addresses,
close and other operations requiring immutable targets, and name-like
reserved words such as `member` or `coordinator`.
Never infer an explicit destination or strip `run:` into a reusable name.

Keep `--command-id` and add `-c` where Message and Task guidance repeats the
full flag. Command IDs can name an operation that never reached storage.
Do not shorten the value or infer a source Team for a seated Message
reconciliation. Use the original immutable source Team, same full Command ID
and `</dev/null`. Operator announcement reconciliation keeps
`--operator` and its existing scope. An initial Message send still takes
the body on stdin. Add `-k` for explicit Report kind and `-p` for
`task wait --progress`. Preserve long options, cursor state, and any
nondefault value. Use existing positional selectors and omit repeated
defaults in human-facing examples where the resulting command is equivalent.

### Keep canonical output available

Human rows and routine instructions may prefer a short reference. Use a
full ID for ambiguous or noneligible references and for copyable commands
that must be stable beyond the current seat or preserve an earlier intent.
JSON keeps `message_id`, `task_id`, `team_id`, and `command_id` as full
identities. A field named `message_ref` or `task_ref` may be added only
where a usable short reference is known. Existing Machine-facing frames,
indexes exposed as IDs, and stored events keep their durable values.

## Risks / Trade-offs

An eight-digit namespace can collide even for uniform IDs. The
[CLI conventions](../../../../docs/conventions/cli.md#short-references) accept that
risk and rule out further safeguards. Keeping the full
fallback avoids an allocation registry, and retaining expired identity
metadata prevents reuse after expiry. Ledger-wide collision checks have
a broader index range than Team or endpoint checks. Use bounded lookups
and compare SQL statement and row counts on both backends. Index the retained Task issuance Events by Task ID and Team, with the same
bytewise ordering in SQLite and PostgreSQL. Create the partial index in a
normal migration. Existing Ledgers require explicit migration because index
creation scans stored Events. Fresh installations and restarts after that
migration use the ordinary startup path. Run `azami server migrate` with
the server's database settings before replacing a Server on an existing Ledger.
Continue using the scoped projection
for authorization and command execution. The index changes neither persisted
Event formats nor the minimum compatible generation.
