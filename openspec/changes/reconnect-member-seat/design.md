# Design

## Context

A Member proof is bound to a current placement Event and Worker
observation revision. After a fresh Claude launch, the old proof cannot
authorize ordinary rebind. Owner recovery checks whether the old
binding is still current in the Worker projection. A different
foreground session or a missing pane is sufficient to displace that
projection entry. Neither establishes that the old process exited.
[Member proof](../../../apps/server/src/worker_access.rs#L127),
[rebind observation check](../../../apps/server/src/workers/registry.rs#L1016).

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
| `azami member reconnect` | Clearly requests self-recovery from the current conversation. The CLI derives the old Member and new destination from verified evidence. |
| `azami member rebind` with no arguments | Has the same number of words and avoids a new subcommand. Omitting a previously required Member would switch from an authorized caller managing a specified Member to a verified unseated caller claiming its own seat. Preview already uses an omitted target. |

Use `azami member reconnect [--team TEAM-ID]`. The standalone name
makes the change of authority and the write clear in help and in logs.
The command takes no Member, target, session or Operator options.
Selectable Team IDs come only from the caller's qualified matches.
`--team` filters to exactly one placement. It never bypasses evidence or
implicitly chooses a Member. The Server records the operation as a
distinct intent even when it uses the rebind writer.

### Prove the caller and the previous process exit locally

On a same-UID local connection, get the CLI's PID from the kernel and
capture its process generation and ancestry while the peer is live.
Resolve the canonical Herdr pane and its foreground Claude process
independently and require the exact process generation in that ancestry.
Correlate Claude's current native ID with its per-PID registration and
current binding. Where a CLI process exposes a session marker, require
agreement. The continuation hook's marker belongs to a hook invocation.
A normal CLI command needs to work through verified ancestry and
registration when the shell child lacks that marker. Never derive a
binding from a caller-supplied UUID or display label. Native Delivery
keeps its existing live socket verification.
[Caller ancestry](../../../plugins/herdr/src/worker.rs#L553),
[Claude runtime observation](../../../plugins/herdr/src/worker.rs#L1113),
[existing hook qualification](../../../plugins/herdr/src/worker.rs#L1073).

Use the existing bounded Claude launch history. Record the OS user and
kernel-verified Herdr peer process generation with the old Node,
canonical pane and binding. Compare that stamp against the current
Herdr socket peer, using PID and start identity. Observations across a
server restart or handoff do not qualify, even if Herdr restores the
same pane ID. If the provider cannot establish the same running server
instance through the check, report unknown. A PID or a socket path
alone could match an unrelated pane that inherited its public ID.
Herdr 0.9.5 allocates IDs within a running workspace and can restore
them from a snapshot. [Pane numbering](https://github.com/herdrdev/herdr/blob/v0.9.5/src/workspace.rs#L1143-L1150),
[restored pane IDs](https://github.com/herdrdev/herdr/blob/v0.9.5/src/persist/restore.rs#L327-L350),
[Herdr peer check](../../../plugins/herdr/src/observation.rs#L891).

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
[Bounded launch history](../../../plugins/herdr/src/observation.rs#L34),
[process identity](../../../plugins/herdr/src/worker.rs#L883).

### Fence once and reconcile the original write

Use the enrolled Worker's authenticated channel to submit a dedicated
reconnect intent from that verified local request. Resolve the possible
active placements by their old binding on that Node and target, using
only retained matching launch evidence. Pin exactly one old placement
Event, Team, Member, new verified binding and observation revision,
Worker generation and Command ID. Both caller and foreground generation
must still match when the Worker sends the claim. Reuse the observation
guard and recheck enrollment, generation, placement and revision at
commit. No client field can select an arbitrary source or destination.
The enrolled Worker supplies runtime facts only for its own Node.

Use the shared rebind writer. One commit records the transfer and
fences old Member proofs and new input admission on the old placement.
Keep the same Member, Role, Tasks, Reports and retained Messages. For
Tasks reuse the existing definitive non-submission rules. For an
eligible pending unexpired Message notice, advance the existing row
and preserve its deadline, slot and retry budget. Keep earlier admission records and late Receipts on their original
Delivery. Only the existing proof of non-submission can qualify a Task
after earlier admission. Possible input is never replayed. This avoids giving the replacement a second copy of an
instruction the old conversation may have acted on.
[Shared writer](../../../packages/storage/src/ledger/rebind.rs#L517).

Generate a Command ID before dispatch and include it in the write
outcome and any uncertain result. Use the original ID for a read-only
`azami member reconnect --command-id COMMAND-ID` lookup. The Server
returns only a reconnect outcome for the verified destination caller,
bound to the original Team, intent and placement result. A matching
ID alone confers no access. Reuse the existing command record and
lookup semantics. A result that cannot be confirmed conveys no license
to replay the write. Lookup creates no placement or notice. A lookup
still requires current caller proof and must not transfer authority
back to a retired session. The operator's explicit rebind, reference
and reconciliation stay under owner authority.
[Continuation write and lookup](../../../packages/storage/src/ledger/continuation.rs),
[owner recovery contract](../recover-coordinator-seat/specs/coordinator-seat-recovery/spec.md).

### Return the reason and the next action

Use the existing typed CLI failure contract in English and Japanese,
with the same codes, retry guidance and outcomes in JSON. For a new
native binding that is still becoming observable, say what evidence
is missing and when retrying reconnect is appropriate. If the old
process is alive, ask the user to exit it before retrying. If more
than one Team qualifies, list those Team IDs and show the filtered
invocation. If evidence is lost or the route is outside scope, explain
that waiting will not recreate the original observation and direct the
caller to the existing coordinator rebind for another Member or the
owner recovery instructions for a coordinator. When the write outcome
is uncertain, show the Command ID lookup. A refusal neither switches
identity nor starts a new Team.
[CLI failures](../../specs/cli-failures/spec.md),
[manual recovery commands](../../../docs/seated-run-commands.md).

## Risks / Trade-offs

A later Claude conversation in the very same live pane can take over
even if the pane was repurposed for different work. It would inherit
private Messages, Reports and open Tasks, and a coordinator successor
could direct the Team. Treat reuse of a seated pane as a transfer of
that local authority after the old process exits. The product tells
operators to use a different pane for unrelated work. There is no
conversation-purpose check or extra confirmation in this design.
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
