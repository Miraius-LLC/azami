# Design

## Context

Claude Code 2.1.348 can start a foreground fork on session B while
Herdr 0.9.5 still reports A (`8ffc59cf`). The same hook source also
occurs for a background continuation with no foreground Claude.
The operator's authenticated Remote Control check kept its session ID.
That is a separate result from the fork reproduction and leaves the
cause of the earlier production continuation open.

Previously the CLI compared a caller with the provider's session ID
and the Worker used that ID to validate native input. Ordinary Member
commands could keep working without a native socket.

## Goals / Non-Goals

Observe the current foreground Claude session across a fork. Preserve
ordinary use of a current seat during an isolated socket outage. Use
Herdr for pane and foreground process lookup through the existing
adapter. Another terminal needs equivalent target-to-process evidence.
Placement recovery and process control remain separate changes.

## Decisions

### Refresh through the existing observation subscription

Use the existing snapshot, lifecycle events and quiet reconciliation.
Keep the launcher-scoped startup hook used by managed restart separate.
For an ordinary terminal opened after subscription, the authenticated
SessionStart hook identifies a foreground ancestor and its registered
session. Learn only that process's configuration and wake the existing
observation. The managed host captures the running process before
acknowledging the hook, then forwards the PID, generation and session to
children that support the hint. The child rechecks those facts and
reads the configuration from the process. The existing observation
still validates the native socket before offering a picker reference.

Recheck known Claude panes outside the discovery rotation. Prioritize
a pane whose provider observation now indicates a different or missing
ID. Bound the separate discovery rotation to eight unclassified panes
per pass, and bound the entire reconciliation with a deadline. Publish
unresolved panes without a session. Never carry forward fully verified
evidence from a skipped or timed-out check. This invalidates a previously
issued picker reference when the check fails. The CLI and Delivery use
the selected target for their local check.

Take one absolute deadline before starting the snapshot, on both the
initial subscription and later refreshes. Publish the stable snapshot
with the evidence obtained by that deadline. Start the next refresh with
the first known pane skipped or interrupted by the shared budget. Give an
interrupted pane one retry at the front, then advance if that check also
runs out of time. A pane that reaches its own per-pane limit has used its
turn.

### Preserve a matching seat during a socket outage

Use the same local resolver in the CLI, the Worker snapshot path, and
the native route. For an existing seat on A, the ordinary caller and
ledger placement checks still apply. When the foreground process and
registration identify A and the provider agrees, absence of a usable
socket alone permits continuity of that exact placement, including in
the first snapshot after a Worker restart. During a
socket-only interruption, a continuously observed, previously
verified A can also remain current if the foreground generation and
registration are unchanged. This result cannot establish a new
binding, prove the loss of another binding, or authorize input.

Keep the distinction through the existing Worker observation report.
`ObservedPane` and `ObservedSession` currently lack a field for it.
Carry a single continuity-only indicator on the existing observation
if the current fields cannot express it. Enforce it in the Server's
existing placement check and picker projection. It allows use of the
matching occupied seat while withholding a seating or recovery
reference. Use it only when the Server supports that interpretation.
Never advertise it to a reader that would grant initial or replacement
placement from it. Match the occupied Team, Member, Node, target,
session and placement checks as today. Keep the binding revision for
unchanged A while withholding reuse as a new seat candidate.

Published evidence carries its restriction on the ordered observation
subscription. The plugin session struct is unchanged. The existing
wire capability hides continuity-only observations from older peers.

A new ID, replacement foreground process or contradictory evidence
requires fresh verification. The current Worker snapshot supplies the
binding for both Task and Message admission. Unknown, missing,
mismatched and continuity-only evidence cannot authorize input.
If the Server temporarily lacks full observation when answering
BeginInput, it rolls back admission and the Worker records an
observation deferral. Recovery uses the existing Delivery rules. An
actual destination change still refuses input. A retirement pause
blocks new reservations and input. If an already offered Task Delivery
reaches BeginInput during the pause, the Worker records the existing
maintenance deferral. After release, normal recovery can resume on the
same generation using the current binding and original Delivery evidence.
A private Message notice that receives a definitive observation or
retirement-pause refusal after Bind retries BeginInput with the same Bind
and within the original deadline. Closing the local input gate for drain
wakes the retry wait. A sealed generation refuses admission through the
existing subscription check.
Cancellation notices use their existing generation-scoped reoffer.

Receipt intake uses the local peer and its Claude registration or the
existing provider session snapshot. It does not open the native input
socket or wait for verification of other panes. The authenticated
Worker, original native session and correlation token still have to
match the saved Delivery and admission through the existing ledger
checks. Loss of the input socket after submission does not invalidate
Receipt evidence.

### Verify the ID as close to publication and input as possible

1. Resolve the opaque target to one live foreground Claude PID and
   process generation. Read that process's effective configuration and
   bounded PID registration. Retain the existing owner, file type,
   path and freshness checks.
2. Identify the native socket and check the connected peer UID and PID
   with the existing platform checks. Recheck the foreground generation
   and the socket identity. Read the registration again immediately
   before publication while checking that it still matches that
   foreground generation, socket and peer. A change during the check
   leaves identity unknown until a new independent check completes.
   A verified B takes precedence over a stale or missing Herdr ID.
3. Before native input, keep the existing admission fence and repeat
   the final check against the Delivery's exact target and session.
   Address the envelope to that original session. If verification
   fails, defer without submitting. If input may have been sent,
   retain the existing unknown-outcome handling.

A matching peer proves process identity even when the conversation ID
changes under the same PID and socket. The final registry read narrows
the interval but does not cover a switch during or after the read.
Native input still needs Claude's own check of the envelope UUID.
A return to A with the same UUID and socket cannot establish an
attachment generation. Keep the existing placement-revision checks
and do not infer attachment continuity from UUID equality.

If native evidence is missing for a new or conflicting identity, show
that the current foreground session cannot yet be verified and why
(for example, the native socket is absent). Direct the user to
`azami worker status` and the existing native delivery setup
instructions. Ask them to check the foreground Claude window and
refresh the observation before trying seating or recovery again.
Preserve existing diagnostic codes where possible and keep raw paths,
PIDs and session IDs out of the diagnostic. Do not authorize from a
stale Herdr ID. An isolated socket outage on matching A can block
native Delivery while the existing seat's reads and writes continue.

### Verify observation and recovery separately

Observation passes when the Worker picker projects verified B, the
CLI selects the same B, the ledger still binds A, and a Delivery
addressed to A cannot reach B. Same-process forks may advance
observation to B without interaction. No identity report changes a
Member's authority, credentials or existing Delivery destination.

Delivery recovery passes only when the current coordinator completes
`rebind-member-session` for the Member, or the Team's owning Operator
completes `recover-coordinator-seat` for a displaced coordinator, and
one eligible Delivery reaches the recovered seat with its Receipt.
The coordinator who lost the old seat cannot authorize its own
recovery with that seat. Those placement changes are outside this
proposal. A Message notice keeps its original five-minute lifetime.
It may expire while recovery is pending. An unknown input outcome
remains unknown and does not justify another send. Observe the
existing lineage rules for any successor notice.

## Risks / Trade-offs

Quiet reconciliation is configured at five seconds, with a shared
two-second snapshot and verification budget.
An unclassified pane can wait for its turn in the bounded candidate
scan. These are design inputs and provide no measured convergence
bound. Delivery stays blocked until someone completes recovery.

The local account remains the trust boundary for its private
configuration and registry. The refresh adds no permission within that boundary.

## Provider evidence

Five disposable macOS trials used Claude Code 2.1.348, Herdr 0.9.5
and a loopback model stub. The default launch left socket selection
to Claude. The remaining trials selected a socket path inside the
fixture. A diagnostic hook sampled the PID registration and socket
inode when it ran. Independent foreground and registration reads
followed. A and B stand for different synthetic conversation IDs.

| Trial | Observed at SessionStart and on the following read |
| --- | --- |
| Default startup without a socket flag | The foreground PID's registration contained A and pointed to a live socket. The socket was inside the disposable runtime environment. This exercises the fixture default. It does not verify every production socket configuration. |
| Foreground fork | Herdr still reported A after a B turn. The hook and registration showed B on a replacement foreground PID and a new socket inode. |
| Foreground fork without the Herdr integration | Herdr had no session ID before or after the fork. The diagnostic hook stayed local and no hint was forwarded. The replacement foreground PID's registration and socket were independently discoverable as B. |
| `/clear` in the same process | Two trials moved from A to B with the same foreground PID and socket inode. Registration already showed B at both hook samples. |
| `/resume` back to A in the same process | The hook reported A while the PID registration still reported B. The following read showed A with the same foreground PID and inode. |

In all four switch trials, the fixture wrote native envelopes for A
and B after verifying B. Only the B marker appeared in prompt hooks
and the A marker was absent from the synthetic transcripts. After
resuming A, an A envelope was accepted again. This validates UUID
addressing in the sampled states. The test did not synchronize a write
inside the transition, prove an attachment fence, or exercise Worker
placement recovery. The observed registration lag was on resume. The
fork samples already agreed when their hooks ran. The fixture checked
the foreground PID and socket inode but did not run Azami's kernel peer
verification or test Linux. An earlier run stopped at startup because
the isolated hook could not use a tool shim. The scored run passed the
installed executable directly.

### Delayed registration with a running Worker

A second isolated macOS trial ran the candidate Server and Worker,
Herdr 0.9.5, and two stock Claude Code 2.1.348 panes. It used a private
HOME, a disposable SQLite ledger and a loopback model stub. A control
Task produced one user input and one correlated Receipt. After
`/clear`, the receiving pane reported a new session. Its PID and
socket stayed the same. The probe held only that PID's registration
at the old session value and offered a second Task to the original
placement.

The Worker obtained one admission. The old UUID produced zero user
inputs in the fixture transcripts and zero correlated Receipts in the
ledger. The trial restored the current registration and stopped the
fixture processes. This exercises the real Worker and Claude's UUID
check with stale registration. It does not establish that zero bytes
were written to the socket or that the admitted outcome was known.

In a separate run the lead's socket path was temporarily unavailable
when the Worker restarted. With the lead still in the foreground and
its registration unchanged, the recovered seat could list Tasks and
create a Task for the other Member. The Server regression checks that
this evidence refuses seating and admission.

The receipt control also passed with the receiving pane's socket path
temporarily removed before starting the installed prompt hook. The
real Worker and Server recorded one accepted input and one Receipt.
The integration regression holds the provider's full native enumeration
open while checking that the scoped Receipt still survives lost replies
and Worker child replacement.
