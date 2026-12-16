# Design

## Context

Claude Code 2.1.348 can start a foreground fork on session B while
Herdr 0.9.5 still reports A (`8ffc59cf`). The same hook source also
occurs for a background continuation with no foreground Claude.
The operator's authenticated Remote Control check kept its session ID.
That is a separate result from the fork reproduction and leaves the
cause of the earlier production continuation open.

The CLI currently uses `host.observe()` and compares the provider
session with the caller session. The Worker independently validates
the native socket, but compares the PID registration against Herdr's
session ID. An ordinary Member command does not currently depend on a
working native socket.

## Goals / Non-Goals

Observe the current foreground Claude session across a fork. Preserve
ordinary use of a current seat during an isolated socket outage. Use
Herdr for pane and foreground process lookup through the existing
adapter. Another terminal needs equivalent target-to-process evidence.
Placement recovery and process control remain separate changes.

## Decisions

### Refresh through the existing observation subscription

On install, add Claude SessionStart for
`startup|resume|clear|compact|fork` beside UserPromptSubmit. Reuse the
bounded hook intake and the owner-only Worker Unix socket. Intake
classifies lifecycle frames separately from Receipts and acknowledges
only receipt of the hint. Send the event source, reported ID and an
optional target hint. The socket uses the existing peer UID check.
For a targeted hint, verify the kernel peer PID and a bounded parent
chain (including the hook shell) to the foreground Claude generation
at that target. Payload PID and target values convey no authority.
If that association cannot be proven, ignore the hint and use the
normal observation path. Only the current verified registration can
supply an observed ID. Coalesce refresh requests and leave Claude and
Receipt intake independent of hint availability.

Use the existing snapshot, lifecycle updates and quiet reconciliation
for discovery. A conflicting hint invalidates evidence sampled before
the hint. Resolve the target again after receiving it, with independent
foreground, registry and peer evidence. If those checks agree on A,
publish A even when the hint reported B. This covers A to B to A in
one foreground generation, with a late B hint and a lost A hint. A
timer or the provider's session value cannot clear the conflict.
A managed supervisor that accepts targeted hints forwards this
evidence over the existing private link to a compatible active child.
The child rechecks the generation before using it. Treat the frame
as a one-way hint with no persistence. If the child cannot support it,
leave targeted hints disabled and rely on quiet reconciliation.
The first managed implementation uses quiet reconciliation and leaves
the private child link unchanged. No Server RPC, credential, durable
queue or extra process is required.

Build the Worker candidate set from current provider Claude metadata,
previously verified Claude targets still present, and present panes
with no reliable runtime identification. Inspect new or changed
candidates first. Resolve unidentified panes in bounded rotating
batches within the existing snapshot budget so a silent, initially
unlabelled pane becomes eligible even when no hook arrives. Retain an
identified Claude target for subsequent quiet checks until it closes
or a foreground check identifies another runtime. Treat an empty or
temporarily uninspectable result as unresolved. Do not query every
pane's process tree on each quiet refresh. The CLI resolves only its
selected target, even if it has no Claude label. Delivery can check
its offered target directly.

### Preserve a matching seat during a socket outage

Use the same local resolver in the CLI, the Worker snapshot path, and
the native route. For an existing seat on A, the ordinary caller and
ledger placement checks still apply. When the foreground process and
registration identify A and the provider agrees, absence of a usable
socket alone permits continuity of that exact placement. During a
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

A new ID, a foreground replacement, contradictory evidence, or loss
of observation continuity requires fresh verification. If an
authenticated foreground hook reports B while the registry still
reports A, invalidate evidence sampled before the hint. A fresh,
complete check after the hint can establish A again. Once a
contradiction is known, withhold A from subsequent checks while the
provider continues to report that stale value. Only fresh foreground
verification of A can establish that Claude actually returned to A.
Unknown cannot establish loss of the previous seat for recovery.
The CLI also keeps its caller UUID and pinned-binding checks. It
cannot assume that a provider ID identifies a new caller while the
Worker is reconciling.

### Verify the ID as close to publication and input as possible

1. Resolve the opaque target to one live foreground Claude PID and
   process generation. Read that process's effective configuration and
   bounded PID registration. Retain the existing owner, file type,
   path and freshness checks.
2. Identify the native socket and check the connected peer UID and PID
   with the existing platform checks. Recheck the foreground generation
   and the socket identity. Read the registration again immediately
   before publication while checking that it still matches that
   foreground generation, socket and peer. A change during the check,
   or a hint received after sampling began, leaves identity unknown
   until a new independent check completes. The hook value alone
   cannot establish B. A verified B takes precedence over a stale or
   missing Herdr ID.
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

Quiet reconciliation is configured at five seconds, with a two-second
snapshot budget and separate publication time in the current adapter.
An unclassified pane can wait for its turn in the bounded candidate
scan. These are design inputs and provide no measured convergence
bound. Delivery stays blocked until someone completes recovery.

The local account remains the trust boundary for its private
configuration and registry. The hook frame adds no permission within
that boundary.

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
