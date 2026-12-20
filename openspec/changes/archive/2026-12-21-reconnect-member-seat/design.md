# Design

## Context

A Member proof is bound to a current placement Event and Worker
observation revision. After a fresh Claude launch, the old proof cannot
authorize ordinary rebind. Owner recovery checks whether the old
binding is still current in the Worker projection. A different
foreground session or a missing pane is sufficient to displace that
projection entry. Neither establishes that the old process exited.
[Member proof](../../../../apps/server/src/worker_access.rs#L127),
[rebind observation check](../../../../apps/server/src/workers/registry.rs#L1016).

## Goals / Non-Goals

Recover a coordinator or Member with one explicit command from a fresh
Claude conversation in the same still-running Herdr pane. Cover a
normal exit and a crash if both launches and the old exit can be
verified. Keep the existing enrollment, Ledger record formats and
shared rebind transaction.

Leave Codex, machine or Herdr restart, live Herdr handoff, missing old
Worker history, cross-pane recovery, transcript recovery and agent
launching outside this command. The existing clear hook path still
handles same-process Claude continuation.

## Decisions

### Use a separate self-recovery command

| Form | Implication |
| --- | --- |
| `azami member reconnect` | Requests self-recovery and uses verified evidence to select the seat. |
| `azami member rebind` with no arguments | Has the same number of words and avoids a new subcommand. Omitting a previously required Member would switch from an authorized caller managing a specified Member to a verified unseated caller claiming its own seat. Preview already uses an omitted target. |

Use `azami member reconnect [--team TEAM-ID]`. The standalone name
makes the change of authority and the write clear in help and in logs.
The command takes no Member, target, session or Operator options.
Selectable Team IDs come only from the caller's qualified matches.
`--team` filters to exactly one placement. It never bypasses evidence or
implicitly chooses a Member. The Server records the operation as a
distinct intent even when it uses the rebind writer.

### Prove the caller and the previous process exit locally

Capture the same-UID CLI peer's kernel PID, process generation and
ancestry while the local connection is live. For each Herdr foreground
read, pair the canonical pane and foreground response with the kernel
peer UID, PID and start identity from that same connection. If a check
requires more than one read, every response must have the same peer
generation. Mixing responses across a restart or live handoff could
authorize a different pane with a restored ID.

Require the exact foreground Claude process generation in the caller's
ancestry. Match its current binding to its per-PID registration. Require
a caller session marker to agree when present. Without a marker, accept
only one matching registration for the current foreground Claude.
Immediately before sending the claim, recheck the same Herdr peer and
pane, Claude process generation and its binding. Refuse a changed
binding, including a conversation switch within the same Claude process.
Native Delivery keeps its existing live socket verification.
[Caller ancestry](../../../../plugins/herdr/src/worker.rs#L553),
[Claude runtime observation](../../../../plugins/herdr/src/worker.rs#L1113),
[Herdr peer check](../../../../plugins/herdr/src/observation.rs#L891).

Store the old foreground observation and its original Herdr peer stamp
together in the existing bounded Claude launch history. Never attach a
current peer stamp to an earlier observation. Match the old seat's Node,
OS user, Herdr instance, canonical pane and binding in the current
authenticated Worker's local history. Require at least one matching launch and positive exit for every match. Checking only the newest launch
could displace an older live Claude that used the same binding.

Before evicting a launch, verify that its process generation ended.
Eviction without positive exit marks the Worker's reconnect history
incomplete for the life of that Worker process. Treat old process
status as unknown when that history is incomplete, even if every
remaining match has ended.

A Server reconnect can use the same Worker process's retained history.
The Server needs the old Ledger placement and the new connection's
current revision. It does not require an old observation on either
Server connection. If the old observation is absent after Worker
replacement, eviction, or a first upgrade after Claude has exited, it
cannot be reconstructed for the claim.
[Bounded launch history](../../../../plugins/herdr/src/observation.rs#L34).

| Old process result | Meaning |
| --- | --- |
| Alive | The exact PID and start identity still exist. Refuse the move and report that the old conversation must exit. |
| Ended | The OS positively reports the previously observed PID absent, or confirms a different process start identity for that PID in the same OS boot. Continue only with the independently verified new binding. |
| Unknown | The OS query failed, its result is ambiguous, the UID or generation cannot be checked, or the original stamp is missing or evicted. Refuse the move. |

Reuse the existing platform process reads, making the distinction at
the OS adapter. The current optional process stamp collapses query
failure with absence. A timeout, inaccessible process, missing
registration, absent pane in a projection, or failed socket connect
must never count as an exit. An exit hook can inform observation but
cannot prove the process stopped. This prevents both transient errors
and a live displaced background Claude from causing a move.
[Process identity](../../../../plugins/herdr/src/worker.rs#L883).

### Fence once and reconcile the original write

Give reconnect one dedicated authorization entry to the shared rebind
writer. An authenticated Worker submits the verified local claim for
exactly one seat on its own Node and canonical pane. The writer checks
that the source and destination have that same Node and pane. Pin the
old placement Event, Team, Member, destination binding and observation
revision, current Worker connection generation, and Command ID. Use the
existing observation guard through commit. A change of placement,
revision, enrollment or current connection invalidates the write.

Keep the Member, Role, Tasks, Reports and retained Messages. Enable the
existing notice handoff for this same-pane write. Advance only pending,
unexpired, unadmitted notices whose Message body is retained, preserving
the original deadline, slot and retry budget. A Task after admission
qualifies only with definitive non-submission for that exact admission.
Fence old Member proofs and new input admission in the same commit.
Keep prior admissions, possible input and late Receipts on their
original Delivery.
[Shared writer](../../../../packages/storage/src/ledger/rebind.rs#L517).

The CLI creates the Command ID before sending the local request and
includes it in the request, outcome and uncertain-result diagnostic,
including loss of the Worker-to-CLI reply. Store reconnect as a distinct
intent in the existing Command record. For read-only
`azami member reconnect --command-id COMMAND-ID`, authenticate the
current caller against the recorded successor's current placement Event
and destination. Neither the old launch history nor the original Worker
connection generation is required for lookup. The ID gives no access
to another caller's outcome or another intent. Lookup creates no
placement or notice.
[Command record and lookup](../../../../packages/storage/src/ledger/reconnect.rs).

The managed host assigns a local attempt number to each request and
matches replies by Worker generation and attempt. The Command ID
continues to identify the Ledger command. Managed child protocol version
5 carries the attempt. A mixed host and child can use version 3 for
existing operations without managed reconnect.

### Return the reason and the next action

Use the existing typed CLI failure contract in English and Japanese.
The [reconnect scenarios](specs/coordinator-seat-recovery/spec.md)
define the next action for each refusal and for an uncertain reply.
Use the existing [manual recovery commands](../../../../docs/seated-run-commands.md)
when the required proof is unavailable.
If the local listener closes before sending a reply, retain the
uncertain result and advise updating the Worker and restarting its
managed service before inspecting the original ID. After success, show
`azami task list --team TEAM-ID` for the restored Team.
[CLI failures](../../../specs/cli-failures/spec.md).

## Risks / Trade-offs

A later Claude conversation in the very same live pane can take over
even if the pane was repurposed for different work. It would inherit
private Messages, Reports and open Tasks, and a coordinator successor
could direct the Team. Treat reuse of a seated pane as a transfer of
that local authority after the old process exits. The product tells
operators to use a different pane for unrelated work. A markerless request made after a same-process switch but before the
first check follows the currently verified conversation in that pane.
Enrolled Node, OS user, live Herdr peer, canonical pane, exact caller
ancestry and positive process exit limit the transfer to that
deliberately chosen boundary. Worker enrollment by itself grants no
general owner or rebind access.

## Implementation estimate

Roughly 10 to 15 tracked implementation files, excluding planning
artifacts. Expect 2 CLI files, 2 to 3 Worker ingress and Herdr
observation files, 2 to 3 Server and storage files, 1 protocol source
plus 1 to 3 generated binding files if a wire variant is needed, and
2 to 3 targeted test or user guidance files. Reuse the existing
observation, Command and placement persistence. No migration.
