# Need review: Cross-team Messages

**Decision: Build option B.** Provide durable `message write` and
`message read` within one Azami Server, with a best-effort native
notification containing a scoped reference. The recipient can retrieve
the body when their Worker or agent session is unavailable. Sending a
Message creates no Task and requires no Result. Start with one recipient:
a Member's own coordinator, another active Team's coordinator under the
same Operator when sent by a coordinator, or an explicitly selected
Member in the sender coordinator's own Team. A reply is another Message.
[Research at `d8b6894c`](../research/cross-team-message.md)

## What the liaison exchanges establish

| Exchange | Evidence inspected | Cost or limit |
| --- | --- | --- |
| Project A | The saved CI-knowhow response contributes to the published reference. The coordinator's pending-delivery log separately records a delivery-check Task for this liaison. | A bounded research request fits Task and Result. A brief check-in still goes through a separate seat and Task, and a follow-up needs another Task or a relay. |
| Project B | The saved response contains CI and test findings and mentions a follow-up when a new measurement is ready. The coordinator's pending-delivery log records the knowhow Task under the same liaison Team. | The assigned research produced useful output. A later update is useful on its own, while the Task path requires a shared seat and Task context. |
| dotfiles | A separate liaison definition and a Team-creation script were prepared. The coordinator's incident note records a mismatch between Herdr's reported session and the foreground Claude session on the liaison pane. It also records the coordinator's own report of a different session reference. | The extra Team could supply a seat but could not make the native route usable. Durable retrieval through the recipient's authorized Message view could give them a path to the text while the native route is unavailable. |

These are distinct observations. The published CI reference is dated
December 14. This December 15 review also inspected the subsequent
liaison delivery and incident records. It did not establish when each
reply was sent, whether the pending entries were separate attempts, or
whether the dotfiles exchange completed. The session diagnostic lacked
the IDs needed to tie its journal lines to a particular Task. The claim
that the coordinator collected answers across three projects comes from
the coordinator's account in the research. The records establish
repeated setup across projects and a concrete native-route problem.
They do not measure time saved or typical frequency.
[Published CI reference](../research/rust-ci-and-test-speed-in-other-repositories.md) ·
[Coordinator account](../research/cross-team-message.md#what-the-current-workflow-costs)

The current CLI exposes Task operations. The server checks the acting
seat in its own Team, requires the coordinator and a seated assignee to
create a Task, and restricts Report writes to that assignee. A coordinator
can read an assignee's Report but cannot append a reply as that assignee.
The Team directory can help an authorized coordinator discover another
Team. It grants no send authority. The liaison workaround is therefore
appropriate for work with an owner and acceptance criteria. It creates
unnecessary seating and work state for questions, replies and one-way
updates between already seated participants.
[CLI command surface](../../apps/cli/src/lib.rs#L89) ·
[Task and Report authorization](../../packages/application/src/authorization.rs#L68) ·
[Team directory authorization](../../packages/application/src/team_directory.rs#L38)

## Smallest useful form

- **A, ledger only.** This solves durable addressed retrieval with the
  fewest moving parts. It remains useful on its own when notification
  delivery is deferred. As the complete workflow it asks a waiting
  coordinator to poll or someone else to signal them. The existing
  exchanges relied on an addressed handoff, so a polling convention
  preserves part of the coordination burden.
- **B, ledger plus native pointer.** This is the smallest option that
  both records the Message and can call attention to it without a human
  relay. Pass only an opaque Message ID and a scoped read instruction
  through the verified native route. Report the durable write separately
  from optional notification evidence. A receipt establishes the
  observed transport or runtime stage. It cannot establish that the
  recipient understood the Message. Question and approval wait behavior
  remains unmeasured. Keep the Message readable during deferred or
  uncertain handoff, and avoid submitting another notification when the
  first may have been accepted.
  [Receipt contract](../adr/0004-delivery-and-state.md#native-hook-receipts) ·
  [Attention experiment](../experiments/worker/cancellation-notice-attention.md)
- **C, ledger plus body delivery.** This saves a read in the recipient's
  turn. It also copies content into runtime histories and, on the
  current Codex adapter, into process arguments. The observed need is
  addressed contact and reliable retrieval. It does not require that
  extra copy or the associated exposure.
  [Codex argument handling](../adr/0004-delivery-and-state.md#known-limitations-in-v002)

If this work is deferred, document Task and Result in a liaison Team for
actual assignments. Use an existing authorized room or a human relay
for correspondence and urgent attention. This keeps communication
possible while retaining seating overhead for assignments and moving the
authorship and delivery record for correspondence outside Azami. Keep
separate-server messaging outside this slice.

## Minimum safeguards

- **Wrong recipient.** Require an explicit destination Team for
  cross-team sends. Derive the sender from their verified seat, stop on
  ambiguous context, resolve one authorized recipient and bind the
  original command ID to both immutable endpoints and the intent.
  Recheck authority at the write and at native admission. A changed seat,
  a reused name or a retry must never silently redirect the Message.
  Authorize body reads for the recorded endpoints under current authority.
  Use the same outward refusal for a hidden or absent destination.
- **Secrets and instruction scope.** Accept bounded text via stdin and
  keep it out of notices, command arguments, logs and errors. Keep the
  ledger copy subject to an explicit retention policy and escape
  terminal control characters on display. The Message is untrusted
  correspondence and grants neither Task scope nor tool approval.
- **Flooding.** Use one recipient, no automatic replies or fan-out,
  idempotent writes, per-sender and per-target limits, and a bounded
  notification backlog. Allow coalescing notices without dropping
  readable Messages. Keep notification work from blocking ordinary Task
  Delivery. A throttled sender should receive clear retry guidance.

Reviewed source, repository documentation and coordinator records.
No Messages were sent as part of this review. Native delivery, user
workflow latency and the workspace test suite were unexecuted.
