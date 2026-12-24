# Design

## Context

Worker observations and their Server revisions already identify candidates
for the picker and protect Member placement. A stock Codex TUI can select
another thread in the same process. In an isolated Windows trial,
`SessionStart` still identified A after the TUI had selected B and before
its first prompt. In a macOS trial, a private App Server accepted an
enqueue to A after the attached TUI selected B. The new client owns the
conversation instead of inferring which thread another UI has selected.
[Windows feasibility record](../support-native-windows-worker/design.md#stage-2-live-identity-trial) ·
[macOS ordering probe](../archive/2026-12-24-own-codex-pane-sessions/design.md#installed-build-ordering-probe)

## Goals / Non-Goals

Qualify the same manual Task-to-Result workflow on Windows 11 x64 as a
standard user with Codex, and on macOS with Codex and Antigravity. Apply
the owned-session requirement to Codex on every OS. Qualify each advertised
platform separately before claiming Member support there. Preserve the
existing OS-user trust boundary and the Server's ownership of seating.
Leave arbitrary TUI attachment, switching conversations in place, automatic
provider restart, remote terminal control and a full provider UI out of scope.

## Decisions

### One foreground client owns the conversation

Use a dedicated local Herdr pane as the terminal for a foreground Azami
command. A launch command such as `azami agent create codex` or
`azami agent create agy` can reuse the existing entry where its semantics
fit. The launch owns one provider process, its stdio streams and one
conversation. An existing pane or detached process cannot be adopted.
Use the chosen working directory and the provider's ordinary configuration,
permissions, sign-in and trust flow, with only launch-scoped integration
settings. The provider gets neither Worker nor Operator credentials,
including inherited Azami credentials or access to an Azami credential
helper. This preserves the same-user boundary in
[ADR 0003](../../../docs/adr/0003-protocol-transport-and-auth.md#binding-scoped-member-discovery).

- Codex uses App Server stdio. Complete `initialize` / `initialized`,
  then use the exact `thread.id` returned by `thread/start`. Use the ID
  for explicit user turns and interruptions. A root session ID or a loaded
  thread list cannot substitute for that ID.
- Antigravity uses `agy acp` over stdio. Negotiate ACP v1 and use the
  `sessionId` returned by `session/new` for that connection. Use
  `session/prompt`, `session/update`, `session/request_permission`
  and `session/cancel` for interaction. Keep the user's sign-in with the
  unmodified provider.

Both use one startup deadline through provider startup, negotiation,
verified identity and local registration. No prompt is required to create
the eligible seat. A provider or tool channel that fails startup leaves
the pane ineligible. Validate incoming frames and route responses,
approvals and updates only to the owned conversation and pending request.
Do not implement resume, fork, conversation switching or parallel owner
clients in the first release. To change conversations, exit and launch
again. A verified reopening in the same window can use observation rebind.
[Codex App Server](https://learn.chatgpt.com/docs/app-server) ·
[Antigravity ACP](https://antigravity.google/docs/cli/acp/) ·
[ACP v1 session setup](https://agentclientprotocol.com/protocol/v1/session-setup)

### Terminal interaction and shutdown

The pane displays live responses, accepts user prompts and offers explicit
approval, denial, interruption and exit. Preserve provider policy and show
the request being approved. Do not simulate assent or replay a pending
approval. Automatic Task turns follow the
[owned Codex Delivery gate](../deliver-tasks-to-owned-codex/design.md#use-one-input-boundary).
Process terminal/provider EOF,
quit and cancellation while an approval is pending. Revoke the launch and
close the tool path first, discard queued input and deny or cancel pending
requests. Close stdio, give the child a bounded chance to stop, terminate
the launch-owned process tree where necessary, and reap it. Use process
ownership handles with a platform-appropriate implementation rather than
names or loose PIDs. On abrupt owner exit, require the transport and
process lifetime to end the launch-owned subtree. Qualify pipe EOF on
Unix and a launch-scoped kill-on-close Job Object on Windows if stdio EOF
cannot provide that guarantee. If the installed provider cannot meet
this check, leave ownership unavailable. A replacement must get a fresh
launch identity. Exercise both graceful exit and a child that cannot
finish. Keep history under the provider's normal policy.

### Observe a verified launch

The owner registers through one local Worker channel. Bind the channel to
the live launcher, verified Herdr pane and logon. Reuse the existing local
provider boundary and operating-system peer checks. On Windows, verify
both ends of Azami's local channel and check the Herdr endpoint's actual
owner, process identity and logon. A raw pipe reply or an account ACL alone
does not prove the same logon. Test a live pipe from another logon of the
same account and from another user. On Unix preserve same-user protected
IPC and the current trusted terminal context. Use the existing channel
where it can supply the required checks. Do not make terminal output,
provider hooks, arbitrary environment selectors, or a copied socket path
an authority source.

The Unix foreground Worker keeps one local rendezvous beside its protected
receipt socket. The launcher checks that the relay has an active Worker
generation with negotiated ownership support before configuring MCP. The
relay checks that same generation when it accepts the launch. Without an
eligible generation the launcher starts a local-only conversation. The
launcher reserves a private random reference before provider initialization. Its MCP adapter joins on a separate connection
after stdio initialization. The launcher marks the launch ready after it
knows the provider conversation and has confirmed the MCP connection.
The Worker checks both kernel peers, their process generations and
executable identities, the provider's ancestry, the shared process session,
and the launcher's foreground membership at the configured Herdr endpoint.
The provider's process generation and executable identity must match the
Codex image selected for the launch. The relay rechecks live evidence
before sending an authorized Result and releasing an authorized tool reply.
The Worker acknowledges both sockets after verification. The launcher
socket carries lifetime signals. The dispatcher owns the verified tool
socket after that ACK and carries the typed requests and replies on it.
Neither socket carries a Server credential. Break either connection or
lose the verified pane to withdraw the observation and close the dispatcher.
Reattach a surviving Codex launcher only through the continuity check below.

On Windows, the foreground Worker uses a local named pipe restricted to
the Windows logon SID. Both endpoints verify the peer PID, logon and
executable before accepting launch data. The Worker checks the configured
Herdr pipe against its server process and verifies the provider and owner
against the pane's native process chain. The launcher keeps the provider
and its descendants in its kill-on-close Job Object. A foreground Worker
can report typed owned observations without opening a Delivery subscription.

A managed Unix delivery child uses the same rendezvous. It pins the
installed executable's identity after matching its contents to the
child image authenticated by the host. The host stops the old child
before starting its replacement. The relay admits a launch after the
host opens the child's authenticated Worker generation. Losing that
generation closes the relay connection and withdraws the attachment. A
managed host that supplies no verified installed image leaves owned
observations disabled.

Generate a fresh nonreusable launch ID. Publish it with the provider kind
in the existing opaque session identity. Keep the conversation ID in the
local owner for addressing. Publish the candidate only
after the provider has returned the conversation and the Worker has
verified the live owner, pane and tool channel. The picker continues to
select the existing Node / pane / opaque session and Server revision.
Owner or provider exit ends the launch. Worker EOF withdraws the attachment
without ending the surviving foreground client. Reestablishing the same
attachment identity requires live continuity evidence. A fresh launch has a
fresh launch ID. It can acquire the previous Member placement only through
existing authorized seating or the verified same-window observation rebind
defined by [direct delivery](../deliver-directly/design.md). An identical
provider ID or a late notification cannot restore an expired launch.
No Ledger schema or Server RPC changes are planned.

### Keep a live Codex owner through Worker replacement

Keep the terminal interaction and provider stdio in the foreground owner.
On Worker EOF, cancel that attachment's queued input that has written no
bytes, stop its Member operations and keep the owner, provider, thread,
draft, turn and approval state alive. Leave the MCP adapter's provider
stdio open. Calls during the gap fail without replay. If bytes of a
provider frame have already been written, preserve framing and settle only
the original attempt. Do not restart that frame or automatically submit its
body again.

Use the existing protected owner and tool rendezvous for reattachment. The
owner and MCP adapter reconnect for the same launch after the new Worker
negotiates its generation. A verified registration holds the Node, pane,
window, launch ID, original process instances and executable identities.
When either local relay ends, the Worker retains that proof in memory,
including when an input outcome is unknown. The proof remains eligible for
the same boot and live verified processes, without a time limit on a Server
outage. A planned Worker replacement writes the proof to the existing
protected recovery directory. The old Worker closes admission before
handing off. The
replacement checks live kernel peers, process start identity, provider and
tool ancestry, terminal foreground and the original window, and consumes the
record once in its new generation for those peers. The predecessor does
not need to know the new Server generation. Before implementing reattachment,
test in isolation which kernel process and executable evidence remains
usable on macOS after replacing the installed binary. The owner and MCP
adapter keep close-on-exec descriptors for their original Azami executable.
In the isolated check, the kernel still reported the original vnode after
replacing the path, and the descriptors disappeared on an exec within the
same PID. The Worker verifies these descriptors against the old image and
checks the provider and process ancestry separately. Owner-supplied paths, old
launch IDs, saved records alone and a repeated provider thread ID do not
qualify a launch. Discard proof when its processes end. Offer reattachment only when the
local owner, adapter and replacement Worker support it. A launch started
with an older foreground client cannot gain reattachment retroactively.

The reattached owner publishes the same launch ID with a fresh Worker
generation and observation revision. The seat and Codex thread stay the
same. The old generation's preparation, authorization and input permit
stay invalid. Retain any started input evidence only for the existing
Receipt or read-only reconciliation of its original attempt. If the
replacement cannot verify continuity, the live conversation can still
serve local input. Member operations and automatic Delivery remain paused.

### Enable the owned path with positive Server evidence

Negotiate an owned-launch observation capability between the Server and
the enrolled Worker. The Worker supplies a typed ownership observation
only from its verified local owner channel. The Server accepts it only
from the authenticated, current Worker generation on the enrolled Node,
with the observed pane, nonreusable launch ID, provider kind and current
revision on the same observation. The provider's ID comes from the live
stdio connection and remains local where the opaque ID already identifies
the launch. A legacy session string, hook, provider label, user selector
or saved placement alone cannot establish ownership.

Use `worker.owned-launch-observations` and the optional
`ObservedSession.owned_launch` field on the existing observation report.
The launch ID is 128 bits in lowercase hexadecimal. The wire session ID
is `owned:<provider>:<launch-id>`, with `codex` or `antigravity` as
the provider. The Server reserves this prefix for typed launch evidence.
It checks the capability, current generation, provider and identity
before accepting the observation into the pane's current revision.
Owned evidence stays outside the legacy session projection. Stage 1
retains this typed observation internally. Picker, seating, and the
Member tools require the Stage 2 authorization path before they can use it.

Preserve eligible stock identity and Delivery paths during Stages A
and B. After both stages and the coordinator workflow qualify, apply
stock rejection to the approved role scope. Before activating that
rejection, verify that every live terminal-observing or
delivery-capable Worker has negotiated the new behavior. Retire any such
generation that cannot prove it, including its stale observations and
pending authority. An unqualified old Worker blocks activation while it
can still act. Retiring it means fencing the generation at the Server
before acknowledging activation, rather than just stopping its service. After activation, refuse unqualified reconnections before
they can publish observations or request Delivery authority. Keep the
supported generation-only mode when it positively negotiates its
no-observation, no-Delivery scope. A capability missing from an older
handshake is insufficient proof of that mode. The updated Worker offers
`worker.owned-codex` or, for a connection that cannot publish observations
or exercise Delivery authority, `worker.generation-only`. The first
qualified Worker handshake activates ownership once incompatible
generations have disconnected or expired. After activation, the Server
refuses unqualified handshakes for the lifetime of the Server process.
Stock Codex bindings confer no authority even while the Server waits
for activation, including after a restart. Use matching artifacts
under [ADR 0013](../../../docs/adr/0013-fresh-ledger-release-cutover.md).
Specify the capability and any wire delta through the repository's
existing [RPC retirement policy](../../../docs/adr/0003-protocol-transport-and-auth.md#rpc-and-request-retirement).
Keep the existing placement records and Ledger schema.

For roles in the approved retirement scope, use the same Server
predicate at picker and Member discovery, explicit
seating, rebind, replacement and placement recovery. The retired seat
may remain valid as an authorized recovery source for the coordinator or
Operator. The destination needs new verified ownership and authorized
placement. Observed-window rebind can authorize a verified successor only
for a seat whose exact previous owned launch was confirmed ended in that
same recorded window. Other moves require explicit seating. Refuse to
issue legacy Member credentials for stock or
ineligible Codex and refuse use of ones already issued at every
affected Member operation. Apply the check to Prepare and Execute as
well as the direct legacy paths, to new Delivery offers, Bind and input
admission, and to Receipt intake as described below. Retire outstanding
preparations when the binding becomes ineligible. No implicit or explicit
selector can revive it. An older CLI can continue unaffected operations
within the supported compatibility window. Return a typed refusal on
the retired paths and direct the caller to the owned launch.

### Two Member operations

The user selects one Server origin, Team, Member and exact current
placement through existing authorized Member discovery and selection for
the owned launch. Pin that selection to the verified launch observation
and placement evidence for the lifetime of the tool channel. If several
seats share the pane, require an authorized explicit selection. Refuse
missing or ambiguous selection, later placement changes and attempts to
select a different actor through the tools. The first owned MCP client
supplies a Member seat only. The coordinator acts from another
supported coordinator seat. The
[terminal boundary change](../isolate-terminal-host-boundary/design.md#seat-the-coordinator-through-the-verified-cli)
qualifies a separate CLI entry for a verified CLI-owned coordinator
launch using the existing enrolled unseated creation and placement
authority. The verified CLI-owned caller can seat its own launch as
coordinator of a new Team without an Operator credential. This
preserves the two-tool MCP scope and the coordinator restriction for
other owned targets.

Use a launch-scoped stdio MCP adapter as the first integration candidate.
Give Codex invocation-only MCP configuration. Pass the MCP **server
configuration** to Antigravity in ACP `session/new`. Both providers must
prove pre-prompt registration and that the tool channel expires with
the launch on installed builds. Use a private, revocable local connection
reference dedicated to that launch. Keep it out of diagnostics, logs,
transcripts and history. It carries no credential for the Server.
The small adapter relays two fixed typed requests to the verified
owner/Worker channel. It does not issue authority reusable by a general
CLI invocation, select another origin, or expose other Member operations.
Keep Worker and Operator bearers out of the provider environment, config
and tool responses.

Task list returns only Tasks assigned to the pinned Member and current
placement in its Team. A Result takes a Task ID and body. It requires
that same current assignee and placement, including inside the Ledger
write transaction. Refuse another Team's Task, another Member's Task
and one reassigned after Prepare. Provider text is recorded only through
an explicit Result operation. Recheck local ownership before dispatch
and before returning any tool response, including a response already
buffered when the launch was lost.

The enrolled Worker uses the existing Prepare/Execute RPCs with an
owned actor selection and the current Worker generation. The first
selection can resolve the single eligible Member seat on the verified
pane. An ambiguous selection requires an explicit authorized seat.
Once selected, every preparation must match the same Team, Member and
placement event. The tool channel has no operation that changes this
selection. The Worker stops the relay when its connection generation
changes.

The existing Member Message CLI uses a separate verified caller lookup. On
Unix, use the same kernel peer, provider ancestry and foreground checks for
an ordinary terminal or a Herdr window. Treat pane text and environment
selectors as routing hints only. The Server resolves the current owned
observation and placement before preparing the existing Message send or
its outcome lookup, and rechecks authority at Execute. Keep the existing
MCP surface and role checks.

### Order revocation and Member write commit on the Server

Use one ordered authorization gate per enrolled Node in the authoritative
Server, shared by the qualified owned and Claude attachment routes.
The providers supply different evidence. They share the gate that orders
withdrawal, observation replacement or disconnect and the final decision
for the captured attachment. This implements the final-authorization
boundary of the proposed `fence-claude-conversation-attachments` design.
Owned CLI Message Execute uses the same writer-then-Node-gate order and
checks generation and revision under the gate through Message COMMIT.
Neither route needs a separate commit guard. Qualifying Claude's provider
evidence is outside this change. The shared gate does not make an
unqualified attachment eligible.

Use the existing Server registration and Ledger writer order. Stage the
Result in the writer transaction and keep current placement, assignee,
actor, single-use proof and Command ID checks there. Acquire the Node gate
for the final exact-generation and revision comparison while still in
that transaction. Hold the gate through COMMIT completion or a determined
unknown outcome. Withdrawal and generation replacement use the same
gate. They update the observation and invalidate old authority before
acknowledging retirement. Queue withdrawal so that a subsequent admission
for that attachment cannot overtake it. Acquire the writer before this
gate when both are required. Withdrawal does not acquire the writer
while holding the gate. Keep process-wide registry locks outside SQL and perform no provider
or Worker round trip under this gate. The only asynchronous effect under the final write guard is the
in-flight database completion. Cancellation must finish or classify that
completion before releasing the gate. The gate is in the Server that
owns the observed Worker generation. During a Server replacement the
old authority drains before a replacement can admit work for a new
generation.

| Order at the shared gate | Outcome |
| --- | --- |
| Withdrawal first | The final comparison fails. Await rollback. No Report Event, body or Command result commits. |
| Write first | Initiate COMMIT under the gate. Record at most one effect for the original Command ID. Preserve the outcome, or mark it unknown if completion cannot be confirmed. Apply the waiting withdrawal and refuse any later admission under that attachment. |

A read stages data and checks the same generation at protected response
release under the gate. The owner separately checks before handing the
response to the provider. An invalidated launch receives no buffered
response, even if the Server released it earlier. Prepare never grants
authority after loss. A local loss before Execute prevents submission
entirely. After possible submission, local loss does not establish what
the Server committed. Reconcile through the existing authorized
read-only path with the original Command ID. If that scope cannot be
verified, retain the unknown outcome and allow an authorized coordinator
to inspect the Task. A withdrawn launch cannot recover access.

### Migrate existing Codex users

1. In the old matched deployment, finish or reconcile outstanding
   commands and any Delivery that may have submitted input. Drain verified
   Receipts there. Record which work still needs a seat. Preserve the old
   deployment and Ledger for the approved cutover and rollback.
2. Upgrade the matched Server, Worker and CLI. Leave any old Codex TUI
   and its conversation available for ordinary user work. On activation,
   deny Member access and new automatic input for placements in the
   approved retirement scope. Preserve a qualified stock coordinator
   route if it is retained. Give affected users a clear reason and
   point to the new launch.
3. In a new dedicated Herdr pane, launch the Azami foreground client.
   Select the verified pane using the picker. Create the seat on a fresh
   Ledger, or use the existing authorized seat replacement only where
   the deployment has explicitly approved Ledger reuse. Never transfer
   the prior launch identity or auto-repeat unresolved work.
4. Before the upgrade, explain automatic Task Delivery for qualified
   Codex panes and the manual fallback. Show the route in the running
   owned pane and on a manual deferral. On the manual route, ask the
   Member to list Tasks and write a Result in the pane. The coordinator
   reads the Result and closes the Task from a separate supported seat.
   Put these steps in the update notice, onboarding and installed role
   guides.

### Release choice and mixed Nodes

Qualify both stages of
[owned Codex Delivery](../deliver-tasks-to-owned-codex/design.md#rollout-and-scope)
and the selected coordinator migration before landing the stock rejection.
Apply the rejection only to the approved role scope. Until then eligible
stock routes remain available. The manual-only Windows Worker is deferred
before offer reservation.

For an explicit recovery to a verified owned Codex placement, register a
Task Delivery successor only when the destination supports automatic
Task Delivery and the Ledger can write the owned Bind version. The
existing writer requires exact proof that the predecessor was not
submitted. Other Tasks remain available through the recovered seat.
Message and cancellation notices stay on their existing routes until
they qualify separately.

On a mixed Node, preserve capabilities for eligible routes. Defer new
manual and retired stock Codex handoffs before input admission and release shared
offer capacity. Reject a new Receipt for a manual target or for an
unadmitted, retired stock target. A valid late Receipt for an already
admitted old Delivery still reconciles that exact attempt under the
existing provenance, correlation and deduplication checks. It carries
the old Delivery ID, admitted binding and input attempt evidence. It
does not establish a live seat or permission for new input. Process it
on the Ledger that admitted the attempt. Never transfer it onto a new
Ledger during cutover. Fence recovery and reoffer against new admission
to retired targets and preserve eligible Claude Code Delivery and Receipts.

Qualify a normal Worker replacement through the live-owner reattachment
above, including service restart with a different installed executable.
Verify separately that a replacement with missing continuity evidence
confers no authority and never resubmits uncertain input. A replacement
that requires user intervention fails the no-intervention release criterion.

Do not release v0.0.3 until Windows Codex, macOS Codex and macOS
Antigravity each pass the checks in [tasks](tasks.md), the stock Codex
migration is documented and qualified, and other release criteria pass.
WinGet requires the manual workflow on the installed Windows build and
the exact-SHA evidence in the [Windows release plan](../support-native-windows-worker/design.md#3-publish-the-manual-workflow-through-winget).

## Risks / Trade-offs

A single owner removes ambiguity about conversation selection. It adds a
terminal interaction path and local lifetime checks. A hidden provider
approval dialog, orphaned child or authorization tied only to cached
observation would block release. Test the provider interfaces before
building the terminal and shared tools. Reuse the existing Worker, picker
and authorization. Keep launch state in memory and add no background
supervisor or separate durable registry.

Provisional counts include distinct implementation, tests and documents.
Count a shared file in its first area only.

| Area | Files |
| --- | ---: |
| Shared owner, interaction, seat observation and two Member operations | 17–25 |
| Codex stdio and stock Codex migration and route retirement | 8–12 |
| Antigravity ACP v1 and native checks | 6–10 |
| Windows same-logon IPC and standard-user manual qualification beyond shared files | 6–10 |
| Windows packaging and release verification | 9–14 |

Manual support and publication total approximately **46–71 files**.
Stage 1 implementation has already landed. If automatic owned Codex
Delivery is selected before release, estimate **10–16 additional files**
after qualifying the provider-side turn and Receipt contract. The
estimates exclude upstream and external catalog changes.
