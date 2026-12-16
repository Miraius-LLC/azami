# Owned agent sessions need review

## Decision

Proceed with an opt-in Codex launch path. Both requests need an addressable
live session that Azami can verify belongs to the seat. A dedicated App
Server with the stock Codex TUI attached is the smallest demonstrated
candidate for both capabilities. Azami needs to establish and hold that
association. It can use a launcher that already does so if the launcher can
prove which live session it started for the pane. Taking over existing
windows or launching Claude Code through the SDK is unnecessary for this
first release.

## Smaller alternatives

| Option | What it covers |
| --- | --- |
| Herdr launch, observation, and restore | Herdr can start the process in a chosen shell pane and report its session. Its prompt and key commands write into the terminal that the user is operating. They can submit the user's draft or act on the wrong UI state. Keep Herdr's launch and placement help where useful. [Agent automation](https://herdr.dev/tui/docs/agent-automation/) and [agent session reporting](https://herdr.dev/tui/docs/add-herdr-support/). |
| Stock Codex startup and queue | In the fresh-seat probe, the blank TUI had a thread ID but supplied no session observation or rollout. The standalone queue refused it. A launch argument avoided typing and enabled seating by starting a turn, which spends a turn before real work and leaves no blank seat. For fresh seating alone, verified pre-turn identity plus pre-turn native queue support from upstream would suffice. [Fresh-seat probe](../research/codex-fresh-seat.md). |
| Codex App Server already reachable from a trusted launcher | The fresh-seat probe queued the first input on a private App Server with a blank TUI attached. The compaction probe exercised `thread/compact/start` on the same live thread with a TUI attached. These were separate probes. Listing loaded threads cannot establish the foreground association in an arbitrary pane. Reuse an existing endpoint only when the launcher can establish that association for the current session. [Fresh-seat probe](../research/codex-fresh-seat.md) and [Codex App Server protocol](https://learn.chatgpt.com/docs/app-server#trigger-thread-compaction). |
| Current Claude Code session or SDK | The messaging socket treated slash strings as ordinary prompts. An owned headless stream compacted successfully in the probe, but an independent process resuming the transcript left the original live conversation unchanged. Remote Control documents a signed-in human client without establishing a local automation API for this operation. The SDK gives a new client a stream and leaves it responsible for interactive input and approvals. [Claude streaming input](https://code.claude.com/docs/en/agent-sdk/streaming-vs-single-mode) and [Remote Control](https://code.claude.com/docs/en/remote-control#requirements). |

The compaction evidence is from `docs/research/agent-command-entry.md` at
`cd9575f2`. That probe also found that sending `/compact` through the
Codex queue starts an ordinary user turn. Until native compaction is
available for a seat, its user can still compact directly in the terminal.

## Smallest first release

1. Launch one fresh local Codex TUI on a private App Server for that pane.
   Keep its working directory, environment, and existing permission mode.
   Prove its pre-turn thread association and use the existing native queue
   to deliver the first real Task. Seating alone should start zero turns.
   The first delivery should start one turn and yield the correlated
   receipt. The fresh-seat probe did not seat and deliver end to end.
2. Enable one explicit compact operation for the verified coordinator on
   the current assignee of the Task being closed. Require that the
   assignee have no other active Task or unresolved input. The runtime must
   arbitrate with human-started turns at dispatch. A preceding idle check
   alone cannot prevent a race. If that guarantee is missing, ship blank
   seating independently and leave coordinator compaction unavailable.
   Existing proof of successful Task close and evidence of native
   compaction completion serve different purposes and should remain
   independently visible.

Leave existing panes on their current routes. Defer Claude SDK integration,
other slash commands, automatic compaction, and transparent replacement of
dead sessions. A general runtime manager, a new terminal interface, and a
second work queue add cost without proving either use case.

## Responsibility and failure

| Area | What the new route must preserve |
| --- | --- |
| Process and environment | One launcher owns startup and cleanup of what it created. Document whether closing the TUI stops or detaches its App Server. A shared App Server inherited the wrong pane environment in the fixture. A per-pane owner preserved it there and adds a process and cleanup per pane. [Worker pickup experiment](../experiments/worker/codex-native-queue-pickup.md#per-pane-app-server-preregistration). |
| Identity and placement | Reuse the current Worker and placement revision checks. Before dispatch, verify the same placement, pane, live thread, and endpoint for that launch. A reused socket path, a stored thread ID, or a lone result from `thread/loaded/list` cannot prove continuity. A thread switch or pane replacement must invalidate the route without silently seating a new target. [Current seating and delivery checks](../research/codex-fresh-seat.md#azami-boundary). |
| Delivery and replay | Keep existing Delivery IDs and admission. Queue acceptance, a hook receipt, and successful compaction are separate observations. If the endpoint dies or disconnects after an action may have been accepted, preserve uncertainty and reconcile where possible. Reissuing a Task close must never double-dispatch compaction. The native compact acknowledgment precedes completion, and its documented request has no caller-provided idempotency key. [Codex compaction protocol](https://learn.chatgpt.com/docs/app-server#trigger-thread-compaction). |
| Death or replacement | Before submission, an unavailable live endpoint can defer delivery. After a possibly accepted action, keep its outcome uncertain. Preserve Task history and receipts in either case. Report that the seat's runtime is unavailable and use the existing explicit seating path for a replacement. A resumed transcript alone cannot inherit authority. |
| Direct use | Keep the stock TUI, approvals, keyboard input, and drafts. Never fall back to typing for these operations. Verify that the user can type and approve in the attached TUI, that a draft survives both operations, and that an intervening human turn or replaced target causes no dispatch to the wrong session. |

## Outside Herdr

The Codex transport and attached TUI can run in an ordinary terminal.
Today's Azami path still relies on Herdr for discovery and observation.
The existing [Worker host boundary](../../packages/plugin/src/worker.rs)
already carries observation and native target discovery. A launcher in
another terminal must supply trustworthy evidence linking the local runtime
and session to the selected seat and preserve hook receipt routing. Herdr
can keep the picker and layout without owning that contract.

Prove the same blank-seat, first-receipt, and compact flow in one ordinary
terminal before claiming support outside Herdr. Keep other terminal adapters
out of scope until that path needs them.

## Verification

Review of pinned probes, current repository code and documentation, and
upstream documentation. No new runtime experiment or product test was run.
