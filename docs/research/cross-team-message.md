# Cross-team Messages

**Date:** 2026-12-15. **Azami source:** `99277feb`.

Research and alternatives for `message write` and `message read`. The first
scope is coordination between machines on one Azami Server, including
questions to a Member's own coordinator and replies to that Member.
The December 15 decision sets a fresh ledger and a coordinated upgrade for
v0.0.3. This lets the alternatives use one format and one command surface.

## What the current workflow costs

The coordinator reported forming a temporary liaison Team, sending the
coordinators of three other projects Tasks, and collecting their answers as
Results. This gives each exchange an address and an audit trail. It also
requires a shared Team and seats, turns a courtesy update into work with
acceptance criteria, and splits communication from the participants' own
Teams. A one-way update can look like unfinished work. A Member can ask a
question in Task progress, but a coordinator cannot write a Report as that
Member. A follow-up Task creates another ID, and a manual relay loses Azami's
authorship and delivery evidence. These costs follow from the workflow and
the code. No transcript, frequency, or elapsed time was measured.
[Earlier discovery research](cross-team-discovery.md) ·
[Same-Task questions and replies](task-questions-and-replies.md) ·
[Task and Report authorization](../../packages/application/src/authorization.rs#L108)

| Need | Current behavior and gap |
| --- | --- |
| Send without requiring a reply | A Task has an assignee, state and an acceptance lifecycle. Progress and Results belong to a Task. The current CLI has no general Message command. [CLI commands](../../apps/cli/src/lib.rs#L100) · [Task wait result selection](../../apps/cli/src/task_wait.rs#L181) |
| Address a recipient | A Member credential is scoped to the acting Team. Task creation checks the current coordinator and a seated assignee in that Team. Current Team directory code can discover same-owner active Teams for a verified coordinator across Nodes. That discovery grants no right to inspect another Team's Tasks or send as its Members. [Authorization](../../packages/application/src/authorization.rs#L64) · [Team directory](../../packages/application/src/team_directory.rs#L38) |
| Know what happened | The existing inbox is scoped to its recipient. Delivery Receipts distinguish evidence at different transport stages. Even a matching turn-start hook establishes an observed runtime event, with no evidence that anyone understood or answered the Message. Reading a CLI page is stronger evidence of retrieval only if that retrieval is explicitly recorded. [Inbox](../../packages/application/src/run_reads.rs#L340) · [Receipt contract](../adr/0004-delivery-and-state.md#native-hook-receipts) |
| Handle an unreachable recipient | Delivery already tracks an offer, input admission, confirmed non-submission and uncertain input. Automatic successor recovery needs durable proof of non-submission and fresh binding checks. Most of the domain path needs an open Task and its current assignee. A Message needs its own durable retrieval and status when the destination Worker or runtime is offline, busy, or replaced. [Task-bound registration](../../domain/formation/src/run.rs#L839) · [Delivery recovery](../adr/0004-delivery-and-state.md#worker-and-delivery) |

## Comparable tools and native input

- **Island agent-room.** The operations guide distinguishes `say`, a room
  post that starts no agent, from an addressed `post --to`, which normally
  wakes the target's headless poller. An opt-in session bridge changes the
  latter behavior. Timeline and reply retrieval are separate operations.
  The displayed `--from` voice differs from authenticated authorship.
  Azami can likewise record a Message without starting work and track a
  native alert as a separate outcome. The
  source was the island's `develop-meta/docs/agent-room-cli.md` at
  `d11d34738` (basic commands, posting and session bridge). No commands or
  live room were used.
- **Codex.** The CLI documents `queue` for an existing session ID or exact
  name. Azami already uses a verified session ID. Its adapter passes text
  as a process argument and treats completion after launch as uncertain
  pending evidence. The documented App Server can start a turn on a
  thread or steer an active turn with a matching turn ID. Those operations
  have different timing and lifecycle semantics from queuing a notice.
  [Codex queue](https://learn.chatgpt.com/docs/developer-commands?surface=cli#codex-queue) ·
  [Codex App Server](https://learn.chatgpt.com/docs/app-server#steer-an-active-turn) ·
  [Azami Codex adapter](../../apps/worker/src/delivery.rs#L1310)
- **Claude Code.** Azami uses the locally verified session socket. The
  macOS adapter checks the peer and reconciles once input may have been
  written. Anthropic's public Channels feature is a separate native
  integration in which an enabled MCP server can push events to a running
  session and offer a reply tool. A closed session cannot receive a channel
  event. The Channels documentation does not establish the behavior of
  Azami's socket path. The existing Azami attention experiment has no
  completed samples for question and approval waits, so neither path
  promises that a waiting agent will notice immediately.
  [Azami Claude adapter](../../apps/worker/src/delivery.rs#L1482) ·
  [Claude Code Channels](https://code.claude.com/docs/en/channels) ·
  [Channels reference](https://code.claude.com/docs/en/channels-reference) ·
  [Attention experiment](../experiments/worker/cancellation-notice-attention.md)

## Three small alternatives

All three use one destination per write and one durable Message. Record its
ID, original command ID and intent digest, verified source Team/Member,
resolved destination Team/Member and placement, server time/sequence, and
a body reference plus digest. Store the body separately with a bounded
retention policy and read it only through authorized views. Use one
transaction for the Message and its discoverability at both ends. A reply
is another Message addressed to the original sender. A Task reference can
provide context without granting authority or changing Task scope. Omit
threads, attachments, broadcast, and automatic replies from the first slice.

| Alternative | Additional ledger facts and Delivery reuse | What the recipient gets |
| --- | --- | --- |
| **A. Mailbox only** | Message fact and body suffice. A recipient-side index or projection supports cursor-based reads. No Delivery registration or hook Receipt. | Durable text on the next `message read`, including after an offline interval. This is the smallest durable improvement and cannot prompt a waiting agent. |
| **B. Mailbox with a native pointer** | Register a Message-notice Delivery in the same commit. Reuse offer reservation, generation/placement fences, one native attempt per admission, correlation, and Receipts. The envelope carries a Message ID and a scoped read command. | A prompt to read when the verified session can receive input, with the body still behind the read authorization boundary. Reading is an extra step. The notification naturally has no Task-result instruction. |
| **C. Mailbox with native body handoff** | Register a Message Delivery in the same commit and use the same native machinery as B. Bound the encoded body to the renderer and provider limits. Keep a separate history/retention contract for the ledger body, since the runtime may retain its own copy. | The entire Message arrives in the native conversation when possible. This is convenient for brief questions and replies, and can put the body in process arguments on the current Codex route and in provider transcripts. |

B and C need a typed Message purpose and a Message-based destination
eligibility check. The wire Message already has ID/body, but the Worker
renderer requires a Task ID even for cancellation. Reuse the transport,
fences, and evidence, with a distinct Message envelope and admission path.
Cancellation demonstrates purpose-specific Delivery, while its own
eligibility still refers to a Task. The sending CLI contacts the shared
server, and the receiving Worker selects and verifies its local native
endpoint. Herdr text input is a last resort only if a separately guarded
route is available and the native attempt is known to have submitted
nothing. An uncertain native result never authorizes another input.
[Wire Message and purpose](../../packages/protocol/proto/azami/v1/formation.proto#L428) ·
[Worker renderer](../../apps/worker/src/delivery.rs#L1101) ·
[Handoff adapter](../../packages/message/src/lib.rs#L34)

### Addressing and evidence shared by the alternatives

- With redirected text, `azami message write coordinator` addresses the
  verified sender's own coordinator. `azami message write coordinator --team TEAM`
  explicitly selects a destination Team. An ordinary Member can contact
  their own coordinator, a coordinator can contact another active Team's
  coordinator under the same Operator, and a coordinator can reply to an
  explicitly addressed Member in their own Team. Use the existing
  `--member` selector for that reply. `message read` defaults to the
  caller's own Message view. These are candidate spellings. No extra
  identity selector or generic send flag is necessary.
- Resolve the source seat independently of the recipient. Ambiguous source
  seats stop the write with guidance to use the intended seated pane or
  context. Pin resolved immutable IDs before writing and return them on
  success. A restart, rename, or same-name Team reuse must never retarget the
  same command ID. An unknown commit is reconciled with the original ID,
  authority and intent. A coordinator change invalidates an unadmitted
  offer to the old seat. Decide explicitly whether a successor may retrieve
  historical coordinator correspondence. The narrower initial policy
  grants body access only to the recorded endpoints under current authority.
- Separate **recorded**, **pending**, **not submitted**, **handoff uncertain**,
  and **runtime evidence received**. The mailbox remains readable through
  notification failure. A successful page read or its cursor does not
  prove the recipient processed each item. Start with no sender-visible
  read marker. If needed, add an explicit, idempotent mark for one Message
  and verified reader, stating only that it was marked seen. Preserve
  cursor order and make a reply optional.

## Risk and evidence still needed

- **Wrong recipient.** Limit the lookup to the sender's authorized scope.
  Use the same outward failure for hidden and absent destinations, and
  avoid leaking existence through counts, errors, or cursors. Recheck
  authority and placement inside write/admission boundaries. Never route
  from a pane label, display name, or quoted Message text. Return what
  failed, why it failed at the allowed level of detail, and the next
  inspect or retry command with stable IDs.
- **Content exposure and instruction scope.** Read bounded text from
  stdin. Keep bodies, credentials, paths to native endpoints, and
  correlation tokens out of diagnostics, reply commands, and directory
  metadata. Redact recognizable secrets and escape rendered control
  characters, with explicit retention and expiry behavior. Treat Message
  bodies as untrusted text that cannot grant Task scope or preapprove a
  tool. A pointer reduces provider/process exposure compared with sending
  bodies and still requires authorization when followed.
- **Volume and loops.** Start with no fan-out or auto-response, bounded
  body size and pagination, per-sender and per-target budgets and bounded
  notification backlog. Reserve capacity for ordinary work, coalesce
  unread notification pointers without losing their Message IDs, and
  expose throttling and retry guidance. A slow or silent recipient must
  neither block the sender's commit nor trigger repeated input.
- **Acceptance evidence.** Exercise two Nodes and both runtime routes in
  disposable sessions. Test same-Team questions and replies, cross-Team
  coordinator messages, explicit rejection of unauthorized destinations,
  name reuse and seat replacement, offline retrieval, lost write replies,
  and ambiguous handoff. Record commit, reachability, runtime evidence
  and retrieval separately, including during question or approval waits.
  This investigation inspected source and documentation only. No live
  messages, provider trials, or workspace checks were run.
