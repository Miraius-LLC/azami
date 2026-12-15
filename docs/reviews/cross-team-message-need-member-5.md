# Cross-team messaging need review

Build `message write` and `message read` for coordinator-to-coordinator
contact on one Server under the same Operator. Start with **option B** from the
[research](../research/cross-team-message.md), a durable mailbox with a
body-free native notification when the recipient's verified session can
receive it. A reply is optional.

## What the liaison Team cost

The December 15 coordination records show three distinct uses of the same
workaround.

| Exchange | What the Task workaround added |
| --- | --- |
| **Project A** | A liaison hello appears in the pending Delivery list. A greeting occupied the same pending work surface as a Task with an expected Result. The list establishes that a Delivery was pending when noted. |
| **Project B** | The liaison hello used the same route. A separate Rust CI know-how reply was preserved in the coordinator's research inbox. Task and Result gave the request a useful audit trail, but the liaison Team was still the address for sharing knowledge between the projects' existing coordinators. |
| **dotfiles** | Adding its coordinator to the liaison Team required Operator help. The coordinator's later confirmation that skills installation worked was a handoff update. Its value came from reaching the other coordinator without another assignment or required Result. |

These are observations from coordinator records and the reported seating
incident. Delivery timing, frequency, and complete transcripts were outside
this review. The code explains the shared cost. Creating a Task requires the
current coordinator and a seated assignee in the acting Team. A Result belongs
to the task and its assignee. The same-Operator Team directory can help find
the destination, while authority to create work remains scoped to the source
Team. [Task and Report authorization](../../packages/application/src/authorization.rs#L64) ·
[Team directory](../../packages/application/src/team_directory.rs)

## Smallest useful form

Option A is the smallest durable mailbox. It makes the handoff depend on the
recipient checking it, which leaves the pending-hello problem in place.
Option B adds a native pointer with a Message ID and a scoped read command.
The recipient can retrieve the body after a restart or failed notification
from the same mailbox. Reuse the existing Delivery identity checks and
evidence where they apply. A committed write confirms recording. Native
handoff evidence and an actual reply are separate outcomes. Option C saves a
read step by putting the body into the runtime conversation and, on the
current Codex route, process arguments. The three exchanges give enough
reason for an alert and retrieval. [Native delivery and evidence](../adr/0004-delivery-and-state.md#native-hook-receipts) ·
[Worker delivery adapter](../../apps/worker/src/delivery.rs)

If deferred, keep the liaison Team for bounded requests that need a Result
and use the existing coordinator conversation or a human relay for greetings
and confirmations. Directory and help can make the liaison workflow easier
to find. The relay still has the cost of a person carrying the update and
lacks Azami's authenticated authorship and delivery record.

## Minimum safeguards

- **Wrong recipient.** Use a verified source seat and an explicit immutable
  destination Team ID. Check active same-Operator coordinator authority at
  commit and verify the recipient again before native input and body reads.
  Show the resolved recipient on success. Stop on ambiguous source seats or
  changed destination placement. Retries with the same command ID stay bound
  to the original endpoints. Give absent and unauthorized targets the same
  outward failure.
- **Secrets.** Read bounded text from stdin. Keep the body out of the
  notification, process arguments, logs, and diagnostics. Reject recognized
  credentials, apply bounded retention, and authorize body access to the
  recorded endpoints. Treat the text as communication with no change to Task
  scope or tool authority.
- **Flooding.** Allow one destination per write. Bound sender and recipient
  rates and pending native notices. Coalesce alerts while keeping each
  Message readable. Replies remain explicit. An uncertain handoff cannot
  trigger another native input attempt.

Review only. Inspected the research at `d8b6894c`, source, and local
coordination records. No live cross-team messages or workspace checks ran.
