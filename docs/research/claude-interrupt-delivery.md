# Claude Code delivery after interrupting a turn

**Date:** 2026-12-16.

Esc did not leave native Deliveries waiting for the next human input in
this fixture. After Esc, both a Message notice and a Task started a turn
and received a durable Receipt. This result does not explain the
reported incident.

## Fixture

Two runs used Claude Code 2.1.348, Herdr 0.9.5, and an Azami Server
and Worker built from `fad8788a` on macOS. Each run had a disposable
HOME, a named Herdr session, three real Claude Code panes and a SQLite
Ledger. Claude Code was restricted to loopback for IP traffic and used
a synthetic Messages endpoint. The test panes used default permission
mode and private PID-named messaging sockets. Only the Azami Receipt
hook used the fixture Worker's `XDG_RUNTIME_DIR`. The coordinator sent
an actual same-Team Message notice and one Task to each recipient using
the normal Member commands. The notice carried the Message ID and
read command, while the Message body stayed in Azami.

Both recipients completed an initial turn and fired `Stop`. For the
interrupted recipient, the mock sent a partial streaming response and
held the stream open. The fixture sent Esc to that pane and confirmed
Claude recorded local cancellation while responding, the stream
canceled, and the TUI displayed `Interrupted · What should Claude do
instead?`. No additional `Stop` hook fired before sending. The control
recipient's preceding turn ended normally. The second run also waited
until Herdr reported both panes as `idle` before sending.

## Results

| Recipient | Native input before any subsequent human input | Azami Receipt before that input |
| --- | --- | --- |
| Esc during a live response | In each of two runs, the Claude socket diagnostic logged one Message notice and one Task routed to its queue with priority `next`. Each produced one matching `UserPromptSubmit` event, one model request, and one user item in the recipient's transcript. | Each Message lookup returned `turn_started`. Each Task had one `turn_started` Receipt. |
| Normally idle after `Stop` | The same counts in both runs. | The same Receipt results in both runs. |

All of this evidence was present at the first readback, after a
ten-second interval with no terminal input to either recipient. There
was no visible inbound approval dialog. A subsequent fixture prompt in
the interrupted pane produced its own request and no additional
Delivery turn. There was one Ledger `delivery_input_admitted` and one
`delivery_receipt_recorded` event per scored Delivery. The counts were
correlated by Delivery marker in the native prompt hook, model request,
and transcript. The socket diagnostic identified the two queue
operations by message form and recipient.

One setup run reached local cancellation before the mock had emitted
visible response text and did not show the required banner. It was
discarded before sending any Delivery. The scored runs used both the
banner and the cancellation evidence. The trial did not replay an
existing conversation, a burst of three notices to one pane, a bypass
permission session, or any part of the live incident.

## Implications

The Worker compares the live pane, session, process generation and peer
before writing the envelope to the Claude socket. It has no operation
to drain Claude's queue and receives no queue-position acknowledgement.
After any bytes are written, the macOS path returns an uncertain
submission and relies on the Receipt. Admission alone cannot distinguish
a held message, a socket rejection after write, or a missing hook.
See [the Worker socket write](../../apps/worker/src/delivery.rs#L1825)
and [the Message notice projection](../../packages/storage/src/ledger/message_notices.rs#L245).

These results give no reason to add an idle-triggered drain. If the
incident recurs, start with the existing Delivery ID and distinguish
runtime queue acceptance, prompt start, and Receipt. The smallest
sender-facing improvement is to display the existing state as input
authorized with turn start unconfirmed. Show a separate queue or
approval state only with evidence from Claude Code. That can share
the work to expose held Deliveries to senders, without a second send
or injecting terminal input. No product code was changed.
