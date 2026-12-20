# Coordinator announcements

Source reviewed at `6e8eb417`. Source and specification review only.

## What exists

- The first proposal excluded broadcast. Today `message write` accepts a
  Team name or ID, `coordinator`, or `member --member ID`; the source is a
  verified seat chosen independently. A cross-Team write already requires a
  coordinator and the same Operator. [Original scope](cross-team-message.md#three-small-alternatives) ·
  [CLI parser](../../apps/cli/src/team_messages.rs#L18) ·
  [Destination checks](../../packages/storage/src/ledger/messages.rs#L380)
- Team listing scopes the owner and excludes ended Teams, but can list a
  Team without a coordinator Node. Message addressing also needs the current
  coordinator occupant, seat binding, and an unrevoked Worker registration.
  The address check does not require a live Worker connection. [Team directory](../../packages/application/src/team_directory.rs#L44) ·
  [Message destination](../../packages/storage/src/ledger/messages.rs#L414)
- Prepare stores one pinned source, recipient, digest and deadline in one
  row under a Server-generated Command ID. Execute rechecks the endpoints
  and uses one writer transaction for the Message event, command result,
  Message and body rows, and notice. A notice can be skipped at capacity
  even when the Message is stored. Lookup reports current notice state and
  can distinguish receipt, deferral, expiry and uncertain input.
  [Prepare](../../packages/storage/src/ledger/messages.rs#L475) ·
  [Commit](../../packages/storage/src/ledger/messages.rs#L751) ·
  [Notice states](../../packages/storage/src/ledger/message_notices.rs#L183)
- Operator sends need a real extension. Message RPCs currently derive
  `MessageScope` from one verified Member placement, the Message event has a
  Member author, and the mailbox stores separate source Team and Member
  columns. The current native notice includes reply guidance.
  [RPC](../../apps/server/src/workers/team_messages.rs#L45) ·
  [Replay](../../domain/formation/src/run.rs#L825) ·
  [Storage](../../packages/storage/tests/fixtures/pre-baseline/postgres/0005_team_messages.sql#L11) ·
  [Notice test](../../apps/worker/src/delivery.rs#L3019)

## Proposed minimum

Add an explicit `--all-coordinators` destination to `message write`.
A positional `all-coordinators` could already mean a Team name. Use the
existing `--operator` authority switch and the existing read-only
`--command-id` lookup. A seated coordinator can address the same owner's
other active, seated coordinators on the same Server. An Operator targets
all eligible coordinators of the Teams they own. Ended Teams, vacant
coordinator roles, and seats on revoked registrations are excluded. An
offline Worker with a valid registration can still have a Message waiting
in the mailbox.

Resolve and pin the recipient set once inside Prepare. Execute records all
selected Messages atomically, then the existing Delivery path can make
independent progress for each recipient. With **N** recipients, expect one
preparation and one submission transaction, **N** Message events, command
result rows, Message rows, body rows and notice dispositions, and up to
**N** initial Delivery registration events. The existing two body
accounting updates per copy and later Delivery events are additional.
These are counts from the code and proposed cardinalities, not measured
SQL round trips. Keeping per-recipient copies avoids redesigning body
retention and private reads. Reconsider shared body storage only if
copying becomes a measured cost.

Reuse the first Message's intent for the frozen internal child IDs and
authorize lookup from the original sender, even after the first recipient
leaves. Use the existing ledger actor fields for Operator attribution.
The design caps the indexed selection at 64 active candidates and 32
eligible recipients. SQL count, writer hold time and response size
have trial targets. Existing deadlines and transport limits govern
execution. Calling the single-recipient CLI in a loop leaves partial
commits and can retarget after a lost response.
See [the design](../../openspec/changes/archive/2026-12-21-announce-to-coordinators/design.md)
for authority, retry, and partial-notice behavior.
