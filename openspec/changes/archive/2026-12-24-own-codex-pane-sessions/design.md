# Design

**Status** Superseded by [owned Member sessions](../2026-12-27-own-member-sessions/proposal.md).
This change records the stock TUI experiment and its open gates.
Use the owned-client plan for implementation and release criteria.

## Context

Azami seats a current Node, pane, and session binding at its observed revision.
The Worker rechecks the destination before native input. The existing Codex
hook correlates a Delivery ID, native session ID, and token to a durable
`turn_started` Receipt.

The [fresh-seat probe](../../../../docs/research/codex-fresh-seat.md) reached a
blank TUI through its private Codex App Server before it had a rollout. The
[per-pane rehearsal](../../../../docs/experiments/worker/codex-native-queue-pickup.md#per-pane-app-server-results)
verified per-pane launch and hook context. Neither proved seating or ordering
against a switch. The need reviews at `9b12f93a` and `42178c08` scope this change
to opting in with a fresh stock TUI and delivering the first real Task.

## Decisions

### Use one private App Server for the opted-in pane

Prefer the existing Herdr launch entry if it supplies the required evidence.
A short command such as `azami agent start` is a candidate only if a launcher is
needed and can supply it. The user chooses a fresh pane, and the launch uses
its working directory, environment, and ordinary approvals and hook trust
settings. Users supply no observed identifiers.

The launch owns a private same-user directory containing its socket and local
attachment evidence. Use one 30-second deadline from spawn through socket
and verified initial attachment. A timeout or startup cancellation cleans
up only the child processes and directory created by that attempt. After
startup, TUI exit cleans up its App Server and socket. Loss of the App Server
or the evidence connection makes the pane immediately unready and leaves the
TUI and its draft alone. There is no supervisor or restart loop.

[App Server and attached Codex TUI](https://learn.chatgpt.com/docs/app-server#connect-the-cli-terminal-ui) ·
[Herdr agent launch](https://herdr.dev/tui/docs/agent-automation/)

### Identify the attachment generation in the existing seat binding

The launch evidence must identify the exact live thread adopted by the
foreground TUI, from before seating and before the first hook. Keep the
native hook session ID, exact thread ID, and local endpoint as separate
fields. A fork can share a native session ID. Loaded threads, rollout files,
and hook arrival cannot establish foreground adoption.

Include a fresh, nonreusable attachment generation in the owned path's
existing opaque session ID. Publish it through the existing provider
observation and seat binding. Keep the same opaque ID when the first
matching hook arrives. From before that hook, the Worker observation must
expose exactly one matching native session for that pane. A Worker restart
can recover the ID from the live owner if that owner proves the same
attachment has held continuously. In that case the user waits for
re-verification. If continuity is lost, the owner or endpoint dies, or the
TUI switches, the old generation cannot become current again, even on
return to the same thread. Explain when the user must relaunch and
explicitly reseat. A replacement launch uses a fresh generation even if
the pane, socket pathname, or native session ID is reused.

Withdrawal removes the live native route and invalidates the old seat for
Member operations and Tasks with no prior input. A lingering Herdr hook
cannot restore it or select the standalone queue for the opted-in pane.
Existing stock observations and seats continue to use their current
identity scheme. The owned route needs no new Azami Server RPC or ledger
shape.

[Codex thread and session identity](https://learn.chatgpt.com/docs/app-server#start-or-resume-a-thread) ·
[Worker provider boundary](../../../../packages/plugin/src/worker.rs)

### Require conditional native enqueue

Only enable supported versions whose actual launch and native enqueue
implement this contract. The authority that commits to the native queue
must compare the expected attachment generation and exact thread to the
current live TUI attachment in that same atomic operation. TUI adoption
changes, including detaching, clearing, and forking, must take effect at that
authority. A stale generation or thread is a definite refusal before input.
A lookup by thread ID, a report that arrives after a switch, or a Worker
recheck followed by unconditional enqueue does not implement this contract.

Test on installed Herdr and stock TUI builds. Pause immediately before
native enqueue after obtaining a valid target, complete the switch, then
release the old request. Try a switch to an already loaded thread,
`/clear`, and a fork, each independently. Check that neither thread
received the request. In the opposite order, a committed enqueue belongs
only to the original thread and causes at most one matching turn. Record
versions and both outcomes. This is a version qualification gate. Each
launch must also verify that the qualified capability is in use and that
the individual attachment is live and current. Missing capability or
proof leaves seating and Delivery disabled. No observation-only workaround,
synthetic turn, or general proxy is in scope.

#### Installed-build ordering probe

On macOS, Herdr 0.9.5 and Codex CLI/App Server 0.178.0 ran in a disposable
named Herdr session with a new HOME, a private Unix socket, and a fixture
model endpoint on loopback. With the stock TUI attached, `/status`'s
Session tab showed a blank pane's initial ID. The fixture held the intended
target at that ID, used `/clear`, and waited for the Session tab to show a
different ID before releasing the send. It then ran
`codex queue --remote unix://<socket> --thread <old-thread> --message <fixture-text>`.

```text
initial_session_visible=yes
clear_replacement_session_visible=yes
stale_queue_exit=0
Queued message <queue-id> for thread <old-thread>.
```

This is one switch-first sample. The installed native CLI accepted an
enqueue to the old thread, so it fails the zero-enqueue gate. The TUI
display only establishes the order of this fixture. Switch to an already
loaded thread, fork, enqueue-first, native turns, and hook Receipts were
unmeasured. Keep task 1.1 open. The current implementation cannot use this
native queue as the required conditional operation.

### Preserve one-time Delivery and Receipt

Use normal Team creation or Member addition for the verified blank pane.
Launching and seating start zero turns. Reuse the renderer, original
Delivery ID and token, durable binding, and one-time input admission. Keep
the content and token out of diagnostics. The existing hook supplies
correlated evidence only if it matches the Delivery and the pane's native
and opaque identities. Verify this with normal hook trust and with a
subsequent Member command from the same seat.

| What the Worker knows | Result |
| --- | --- |
| Route unavailable before admission | Defer without submitting input. |
| Conditional enqueue definitely refused the stale target | Record definitive non-submission. |
| Enqueue accepted, or an error occurred after input may have reached the queue | Preserve the original attempt and wait for its Receipt. |

An acknowledgment establishes enqueue, not `turn_started`. A lost response
followed by Worker restart and a late correlated Receipt resolves only the
original attempt. Without a Receipt, it remains uncertain. Both cases
require zero re-enqueues and zero terminal input. An ordinary human turn,
a mismatched identity, or a hook missing the Delivery marker cannot stand
in for the Receipt.

[Native hook Receipt contract](../../../../docs/adr/0004-delivery-and-state.md#native-hook-receipts)

## Scope and rollout

First ship only fresh opt-in Codex panes in Herdr after both gates pass.
Keep the existing launch available. Claim another terminal only after
reproducing seating, first Delivery, Receipt, and a Member command there.
Existing-pane takeover, Claude SDK, auto-recovery, and other slash commands
are out of scope.

A future change can consider explicit Compact for the current assignee of
a closed Task, once the runtime proves arbitration against human-started
turns and correlates its completion. Show close and Compact outcomes
separately. This change adds no flag, RPC, or storage for Compact.
