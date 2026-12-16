# Design

## Context

Azami seats a current Node, pane, and session binding at its observed revision.
The Worker rechecks the destination before native input. The packaged Codex
hook supplies a Delivery ID, native session ID, and token for the existing
`turn_started` Receipt. A queue acknowledgment has a narrower meaning.

The [fresh-seat probe](../../../docs/research/codex-fresh-seat.md) reached a
blank TUI through its private Codex App Server before it had a rollout.
It did not prove Azami seating or the Ledger Receipt end to end. The
[per-pane rehearsal](../../../docs/experiments/worker/codex-native-queue-pickup.md#per-pane-app-server-results)
verified the launch environment and hook frame in two panes. It did not
prove pre-turn Herdr registration. The command probe at `cd9575f2`
(`docs/research/agent-command-entry.md`) verified typed Compact while the TUI
was attached. Queued slash text started an ordinary user turn. The need
reviews at `9b12f93a` and `42178c08` agree on this order of work.

## Goals / Non-Goals

**Goals**

- Make the live root thread of a fresh opt-in Codex TUI verifiable before
  its first turn, then use the existing seating and Delivery path.
- Keep the user's drafts, keyboard input, approval behavior, and ordinary
  Codex interaction in the stock terminal.
- Scope any later Compact action to one authorized current assignee and
  one close intent.

**Non-Goals**

- Discover or take over open panes, resume saved transcripts for Azami,
  or automatically recover a dead launch.
- General runtime management, a second queue, a custom TUI, another host
  provider, Claude SDK launch, or additional slash commands.

## Decisions

### One private App Server per opted-in pane

Herdr owns the layout and starts a process in the chosen unused shell. Prefer
its existing launch entry if it can carry the verified attachment described
below. If a small local Azami launcher is needed, choose one short command
such as `azami agent start`, run by a person in the new pane, with Codex as
the only supported launch. Use the current working directory and pane
context. The user supplies no Node, pane, thread, socket, or session arguments.
Ship one documented launch path and leave stock launches available.

Use a fresh local Unix socket in a private, same-user runtime directory.
The launch owner starts the App Server and the stock TUI attached to it,
preserving the pane environment, working directory, normal permission
settings, and hook routing for both. The owner stops its App Server and
removes its own socket on TUI exit or failed launch. Worker restart does
not own or terminate the terminal processes. A single shared App Server
would save processes while risking another pane's environment for tools and
Receipts. The rehearsal observed one extra process and 43–58 MiB additional
summed RSS per pane. These figures describe the rehearsal.

[Codex App Server transports and attached TUI](https://learn.chatgpt.com/docs/app-server#connect-the-cli-terminal-ui) ·
[Herdr agent launch](https://herdr.dev/tui/docs/agent-automation/)

### Publish the exact attachment before seating

The launch-side integration must observe the TUI adopt a specific new root
thread on the owned App Server before publishing a ready session. Keep
one local binding per opted-in pane. It contains the launch generation,
the verified TUI attachment and private endpoint, the exact thread ID
used for input, and the native session ID used by the hook. Tie it to the
existing Herdr pane and its current foreground TUI process. Codex thread
IDs and session IDs are distinct fields. A fork can share a session ID
with its root. Initial support binds only the fresh root thread and requires
the expected hook identity to agree with it.

Reuse authoritative launch or TUI evidence if it identifies the thread
actually adopted by that TUI. One concrete evidence path is a report at the
TUI's adoption of its initial `thread/start` response, paired with a
lifecycle signal before it detaches or switches. Correlate that evidence
with the process and endpoint created by this launch. Presence in
`thread/loaded/list`, a rollout file, a claimed ID from a command argument,
and the first application hook cannot establish the attachment. Check
whether installed Codex and Herdr expose the adoption and switch evidence.
If they do not, require that narrow launch-side integration before enabling
the feature. A second hook, a background observer that guesses the
foreground thread, and a general JSON-RPC proxy are outside this change.

Use the existing provider observation for the verified pane and publish the
normal canonical Codex session identity so a matching first-turn Herdr hook
does not produce a new binding revision. Withhold readiness until both
identity and a live native route are verified. Keep the socket address,
launch evidence, and native thread routing local. The Server keeps its
normal observations and placement checks with no new RPC or ledger shape for
this stage.

The owner withdraws the binding when the endpoint or foreground TUI dies,
the TUI detaches or switches threads, or the pane is replaced. Reject input
against a stale launch even if its socket path or session ID is reused.
Verify the current binding at dispatch and order route invalidation with
native enqueue so a switch that has already begun cannot use the old
authorization. If an existing Herdr hook reports the same ID after the
owned route is withdrawn, it does not reopen that route through the
standalone queue. A new launch requires explicit seating. A live attachment
may be observed again after Worker restart without restoring a dead runtime.

[Codex thread and session identity](https://learn.chatgpt.com/docs/app-server#start-or-resume-a-thread) ·
[Herdr session reporting](https://herdr.dev/tui/docs/add-herdr-support/) ·
[Worker provider boundary](../../../packages/plugin/src/worker.rs)

### Use the existing Delivery and Receipt

Use normal Team creation or Member addition to select the verified blank
pane. An already seated coordinator can assign the first actual Task.
Launching or seating starts zero turns. There is no greeting, visibility
probe prompt, or synthetic turn before work.

Reuse the Worker renderer, original Delivery ID and token, durable binding
and one-time input admission. Submit the rendered Task to the Codex native
queue on the verified owned endpoint with the exact thread ID. The probe
used `codex queue --remote` and the App Server's queue method. Use the
existing queue semantics on this route, without duplicating the Task or
introducing a second spool. Keep Task content and tokens out of diagnostics.
Use the existing hook and durable Receipt path, including the same pane
context for later Member commands. A queue acknowledgment says the runtime
accepted an enqueue. Acceptance requires `turn_started` from the correlated
hook plus a successful seated command.

| What the Worker knows | Existing action to reuse |
| --- | --- |
| Verified endpoint unavailable before admission | Record a route deferral and submit nothing. |
| Binding changes after admission and before any possible input | Report definitive non-submission for that admission. |
| Input may have reached the endpoint | Preserve uncertainty. Reconcile the original Delivery from its Receipt without another submission or terminal input. |

[Native hook Receipt contract](../../../docs/adr/0004-delivery-and-state.md#native-hook-receipts)

### Gate explicit Compact on runtime arbitration

Ship fresh seating independently. The documented `thread/compact/start`
acknowledges before completion and supplies no caller idempotency key.
Neither an idle read nor observing TUI events guarantees that a human cannot
start a turn immediately afterward. Leave Compact unavailable until a real
test proves that the runtime can reject a busy Compact or serialize it under
the same authority as human turns without interrupting them or submitting
their drafts. Use a typed request, never slash text.

If that gate passes, add the single opt-in `--compact` flag to seated
coordinator `task close`. The target is the Task's current assignee and
placement when close commits. Recheck that the assignee has the verified
owned attachment, no other active Task, and no unresolved input. Reuse the
existing writer and dispatch checks for placement and authority changes
before the native operation. An old or otherwise ineligible seat must not
be compacted. No Operator runtime capability is added.

Record one compact intent with the close under its original Command ID.
Include the flag in the recorded intent and pin the target. Use the existing
durable admission pattern to claim one attempt. Match completion evidence
to that attempt and thread, rather than accepting a human-initiated compact
that happens nearby. Acknowledgment is not completion. A potentially
submitted operation with insufficient evidence stays uncertain across
retries and restarts. Reissuing the same close returns its recorded outcome
and never starts a second Compact. Show close and Compact results separately.
If a close commits and Compact is unsupported, busy, or skipped, the close
still stands. If this follow-up needs a wire or stored shape, apply
[ADR 0003](../../../docs/adr/0003-protocol-transport-and-auth.md#rpc-and-request-retirement)
and the existing storage compatibility rules to that increment.

[Codex Compact acknowledgment and notifications](https://learn.chatgpt.com/docs/app-server#trigger-thread-compaction)

## Risks / Trade-offs

- **Attachment evidence is missing or stale.** The opt-in pane remains
  unready. The first release depends on proving the foreground choice in
  an actual Herdr pane, including a switch to an already loaded thread.
- **Interactive changes race native actions.** Assert no dispatch to the
  old or new thread when a switch wins the ordering. A thread replacement
  is never a successor authorized by an older placement.
- **Process lifetime and platform support.** Verify TUI exit, App Server
  death, and Worker restart on the supported Herdr host. A plain-terminal
  transport demo does not establish seats, member commands, or Receipts.

## Migration Plan

Enable the new launch only for explicitly selected fresh panes. Users can
return to a normal Codex launch and explicitly seat it with the existing
workflow. Previously seated panes and deployments need no migration for the
first stage. Keep Compact off unless its acceptance passes independently.
