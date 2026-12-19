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
[macOS ordering probe](../own-codex-pane-sessions/design.md#installed-build-ordering-probe)

## Goals / Non-Goals

Qualify the same manual Task-to-Result workflow on Windows 11 x64 as a
standard user with Codex, and on macOS with Codex and Antigravity. Apply
the owned-session requirement to Codex on every OS. Qualify each advertised
platform separately before claiming Member support there. Preserve the
existing OS-user trust boundary and the Server's ownership of seating.
Leave arbitrary TUI attachment, switching conversations in place, automatic
restart, remote terminal control and a full provider UI out of the first
implementation.

## Decisions

### One foreground client owns the conversation

Use a dedicated local Herdr pane as the terminal for a foreground Azami
command. A launch command such as `azami agent run codex` or
`azami agent run agy` can reuse the existing entry where its semantics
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
clients in the first release. To change conversations, exit, launch and
seat again. [Codex App Server](https://learn.chatgpt.com/docs/app-server) ·
[Antigravity ACP](https://antigravity.google/docs/cli/acp/) ·
[ACP v1 session setup](https://agentclientprotocol.com/protocol/v1/session-setup)

### Terminal interaction and shutdown

The pane displays live responses, accepts user prompts and offers explicit
approval, denial, interruption and exit. Preserve provider policy and show
the request being approved. Do not simulate assent, replay a pending
approval or automatically start a turn. Process terminal/provider EOF,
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

Generate a fresh nonreusable launch ID. Publish it in the existing opaque
session identity with the provider and conversation ID. Keep the raw
provider ID in the local owner for addressing. Publish the candidate only
after the provider has returned the conversation and the Worker has
verified the live owner, pane and tool channel. The picker continues to
select the existing Node / pane / opaque session and Server revision.
Shutdown, pipe EOF or lost continuity withdraws the observation and
invalidates that launch. A Worker reconnection after lost owner continuity
requires a fresh launch and explicit reseating. Neither an identical
provider ID nor a late notification restores an expired launch. Apply the
same rules to implicit discovery and explicit seat selection. No new
Ledger schema or Server RPC is planned. Verify the existing target,
generation and revision boundaries before expanding them.

The current Worker observation path must distinguish a registered owned
launch from a terminal-reported Codex session. A stock Codex pane can still
be displayed as a terminal, but it cannot supply eligible Member
evidence. Withdraw previously advertised stock bindings at activation.
Refuse existing stock placements in current-seat checks, including
explicit targets and the legacy Member path. Qualify this on a matched
cutover using [ADR 0013](../../../docs/adr/0013-fresh-ledger-release-cutover.md).
If same-build checks cannot exclude an older Worker or stale observation
during activation, leave the new path unavailable until the unsafe peer
and its observation are gone.

### Two Member operations

Expose only Task list and Result write to an owned conversation. Use a
launch-scoped stdio MCP adapter as the first integration candidate. Give
Codex an invocation-only MCP configuration and pass the same two tool
schemas via ACP `session/new` for Antigravity. Prove both providers honor
that scope as the first implementation gate. The small adapter relays
fixed typed requests to the existing owner/Worker local channel. It may use
a revocable launch-only channel reference, scoped to that endpoint and
incapable of acting at the Server. The Worker retains its credential and
performs the existing Member request. Never advertise a general CLI,
shell or provider proxy. Reject caller-supplied credentials, actor or
launch selectors, unrelated operations and exhausted or closed launches.
A Task ID and Result body are ordinary validated operation arguments.
Manual user prompts drive the work. Provider output is not recorded as a
Result without an explicit Result operation.

Keep the existing Prepare / Execute contract and Command ID. Pin the
operation to one live owner and proof. Serialize owner admission with
revocation at the local Worker boundary. Check it after Prepare and
immediately before sending Execute. Buffer Task data and check again
before returning it to the provider. For a Result, reuse the Server's
prepared Member write admission inside the Ledger write transaction.
Recheck the current generation, observation revision and seat there before
the append. Once the Server has observed withdrawal, a paused Execute
cannot admit or save a Result. The local lock does not span a network
wait. A physical disconnection cannot instantly cancel a request already
sent to a different process. If Execute may already have been sent, keep
its original Command ID for authorized reconciliation. Do not report
zero writes on mere loss of an acknowledgment or reissue under a new ID.
The withdrawn launch cannot read the outcome itself. Where the original
scope cannot be verified, leave the outcome unknown and use the existing
authorized coordinator read to inspect the Task. Keep credentials,
private content and provider IDs out of failure diagnostics.
[Member entry contract](../../../docs/adr/0012-shared-formation-command-entry.md)

### Migrate existing Codex users

1. In the old matched deployment, finish or reconcile outstanding
   commands and any Delivery that may have submitted input. Drain verified
   Receipts there. Record which work still needs a seat. Preserve the old
   deployment and Ledger for the approved cutover and rollback.
2. Upgrade the matched Server, Worker and CLI. Leave any old Codex TUI
   and its conversation available for ordinary user work. Its old
   placement does not grant Member access and receives no new automatic
   input. Give users a clear reason and point to the new launch.
3. In a new dedicated Herdr pane, launch the Azami foreground client.
   Select the verified pane using the picker. Create the seat on a fresh
   Ledger, or use the existing authorized seat replacement only where
   the deployment has explicitly approved Ledger reuse. Never transfer
   the prior launch identity or auto-repeat unresolved work.
4. The user asks the Member to list Tasks and explicitly write a Result.
   The coordinator reads that Result and closes the Task. Document the
   manual action in onboarding, installed role guides and release notes.

### Release choice and mixed Nodes

| Option | Benefit | Cost and release effect |
| --- | --- | --- |
| Manual on owned seats for v0.0.3 (recommended) | Qualifies ownership, permissions and authorized work without needing a new Delivery sender. Windows and Antigravity can use the same flow. | Existing Codex users ask their Member to check Tasks themselves. Label the manual path clearly and defer Codex automatic handoff. The existing native Delivery and Receipt acceptance still runs on eligible Claude Code seats. |
| Rebuild automatic Delivery on the owned Codex connection before v0.0.3 | Retains automatic handoff for users who move to the new client. | Requires a separate reviewed design and qualification. Order launch invalidation and human turns or drafts with input acceptance in the owner. Reuse the one-time permit, original Delivery identity, correlated turn-start Receipt and uncertain-outcome recovery. Prove no input during disconnection or expired lease, and no duplicate input after response loss. This work would gate release. |

Either option retires stock Codex access and input on all OSes. The
specification below qualifies the manual route. Enable owned automatic
Delivery only through an explicit follow-up that meets those guarantees.
A manual-only Worker on Windows advertises generation and observations
and is deferred before offer reservation. On a mixed Node, preserve
existing Node capabilities for eligible routes. Refuse manual and stock
Codex targets before input admission, release any shared offer capacity
and preserve normal Task creation. Apply the same boundary to retries,
recovery and Receipt intake. Keep existing eligible Claude Code Task and
Message Delivery and valid Receipts working.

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
| Shared owner, interaction, seat observation and two Member operations | 14–21 |
| Codex stdio and stock Codex migration and route retirement | 7–11 |
| Antigravity ACP v1 and native checks | 6–10 |
| Windows same-logon IPC and standard-user manual qualification beyond shared files | 6–10 |
| Windows packaging and release verification | 9–14 |

Manual support and publication total approximately **42–66 files**.
Stage 1 implementation has already landed. If automatic owned Codex
Delivery is selected before release, estimate **10–16 additional files**
after qualifying the provider-side turn and Receipt contract. The
estimates exclude upstream and external catalog changes.
