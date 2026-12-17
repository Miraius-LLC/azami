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

The [command length survey](../../../docs/research/command-length.md) supplies
the synthetic values used below. Counts are ASCII characters for a complete
invocation, excluding the newline. Candidate commands describe this proposal.

| Surface | Current shape | Proposed routine shape | Survey example |
| --- | --- | --- | --- |
| Message notice and exact read | `azami message read 'message:message-write-…' --team='run:…'` | `azami message read 1a2b3c4d` | 141 → 27 |
| Same-Team Message reply | `azami message write member --member 'member-8' --team 'run:…'` | `azami message write member member-8` | 80 → 35 |
| Message receipt lookup | `azami message write --team='run:…' --command-id='message-write-…' </dev/null` | Use `-c` with the same full values and stdin guard | 158 → 148 |
| Task exact report read | `azami task read 'task:assign-…' --team='run:…'` | `azami task read 1234abcd` | 96 → 24 |
| Task Report with an explicit target | `azami task write --team='run:…' --task='task:assign-…' --kind result` | `azami task write 1234abcd --team='run:…' -k result` | 118 → 69 |
| Interactive Team status | `azami team show --team='run:…'` | `azami team show` or `azami team show example` | 49 → 15 with an inferred seat |

The existing single-eligible-Task form `azami task write --kind result` is
already 30 characters. A short explicit Task selector serves a different case.
The reference shape comes from
[Message ID construction](../../../packages/storage/src/ledger/messages.rs#L254)
and [Task ID construction](../../../apps/server/src/run_commands.rs#L785).
The [Worker renderer](../../../apps/worker/src/delivery.rs#L1461) currently
includes the full Message ID and recipient Team. The [receipt lookup
formatter](../../../apps/azami/src/team_messages.rs#L312) pins the source Team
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
conflict includes a hidden Message, use the same generic refusal and recovery
hint as an unavailable reference. Return no hidden IDs, counts, or Team
names. The short form never selects the newest matching row. Expired bodies
still reserve their references through retained Message metadata
([read and retention paths](../../../packages/storage/src/ledger/messages.rs#L1258)).
Do not enable abbreviated reads in a future design that removes this metadata
unless it preserves the non-redirection rule.

Use an indexed prefix range or a derived indexed column over the current
canonical keys. Check uniqueness and authorization in the current read
transaction. A notification may carry a short reference only when its
eligibility has been checked in the existing recovery scan snapshot, using
a set-based lookup for the scanned batch. A later collision can make an
already-issued reference fail safely. Keep the full-ID scoped notice command
as the fallback when an abbreviated command cannot be emitted, including
when the existing compatibility policy calls for the previous output. The
offer and handoff trailer retain their full IDs and tokens.

### Resolve Tasks against the selected Team's history

Task references are scoped by immutable Team identity and use the full
retained Task history, independent of the open list, page size, cancellation,
or closure. Check the operation's actual visibility and authority. A
conflict with a hidden Task produces a generic refusal without revealing it.
Resolve all explicit wait targets before starting the Reader, deduplicate
canonical targets under the existing rules, and build continuations from
the resolved full IDs and original Team. An omitted Team can use one
applicable verified seat for read and initial wait. Multiple seats never
trigger an across-Team prefix search.

For a first Report with a short explicit Task target, require
`--team run:…`. Carry the full resolved target through shared entry, pin it
to the prepared operation, and revalidate its authority and state before
writing. Do not resolve it a second time to a different Task. Any retry or
result recovery advice uses the original Team, full Task and Command IDs,
kind, and input as applicable. Task close and cancel keep their current
explicit full target requirement in this change. Generated Task notices
that must remain useful after a seat change retain full scoped commands.
Human Task lists and status can prefer a unique eight-digit reference with
the full identity still available in JSON.

### Shorten commands without changing their meaning

Existing scope rules already allow a seated Message sender to omit the
source Team. Use that in everyday help, skill, and reply examples. Add
`message write member MEMBER` alongside the flagged spelling, with the same
explicit recipient requirement and conflict handling for simultaneous forms.
Use exact active Team names for interactive targets when the name is
unambiguous. Preserve `run:` for immutable identifiers, saved cross-Team
addresses and name-like reserved words such as `member` or `coordinator`.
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

An eight-digit namespace can collide even for uniform IDs. Keeping the full
fallback avoids an allocation registry, and retaining expired identity
metadata prevents reuse after body expiry. Global Message collision checks
have a broader index range than endpoint checks. Measure SQL statement and
row counts on both backends before selecting the index. Use bounded exact
range lookups, avoid replaying histories to answer Message references, and
do not add a separate client round trip. For Tasks reuse the scoped
projection already needed by the relevant command. An index or additive wire
field should follow existing migration and compatibility policy if needed.
