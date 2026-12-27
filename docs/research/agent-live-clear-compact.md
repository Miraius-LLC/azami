# Clearing and compacting a live agent without terminal input

**Recommendation:** Keep Claude Code exit and clear on the
existing human-exit and managed fresh-restart path. Keep live Claude TUI
clear and compact unavailable from Azami. Codex has a native compact RPC,
but it can interrupt an active turn. Defer exposing it until the runtime
can bind the operation to the current TUI attachment and admit it without
interrupting a turn. Keep Codex clear on the managed fresh-restart track.

## What was already known

[The earlier command-entry trial](agent-command-entry.md) tested Claude
2.1.348 and Codex 0.178.0 with real binaries. Claude socket messages and
Codex queue messages interpreted slash strings as prompt text. Claude
print-mode streaming executed them on its own session. Codex App Server
compacted an idle attached TUI thread in place. [The exit trial](agent-exit-clear.md)
found that OS signals could exit an interactive child, with no evidence
that the provider had preserved an unsent draft. The prior
Claude interrupt trial (`claude-interrupt-delivery.md` at `8b6228ce`)
exercised delivery after a local interrupt, while the
Codex clear trial (`codex-clear-delivery.md` at `94180485`)
showed that a stale observation can still route input to the old thread
after the TUI has changed threads. A valid thread and a Receipt alone
therefore give insufficient evidence of the live TUI attachment.

## Additional runtime observations

The follow-up used macOS, disposable homes and projects, synthetic
credentials and loopback model stubs. The agent processes could reach
only loopback. Claude ran in a private PTY with
`CLAUDE_CODE_DISABLE_AGENT_VIEW=1`, an explicit private messaging socket
and hook logging. The harness never wrote to the PTY. For Codex it used
stdio App Server and, separately, a real TUI connected to a private Unix
App Server. The attached TUI's warm-up prompt was a launch argument.
Herdr, deployed Azami, regular panes and real model requests were outside
the fixture.

| Surface | Direct observation |
| --- | --- |
| Claude TUI socket, 2.1.348, 2.1.349 and 2.1.351 | In each of nine sessions, a neutral socket prompt first reached `Stop`. Then a user record carried bare `/clear`, bare `/compact`, or `/compact` wrapped like an Azami cross-session message. Each caused another `UserPromptSubmit`, model request and `Stop` on the original UUID. None produced `PreCompact`, `PostCompact`, or `SessionStart` with source `clear`. No 2.1.350 binary was tested. |
| Claude owned print-mode stream, 2.1.351 | After a neutral turn, `/compact` produced manual `PreCompact` and `PostCompact`, and a successful `compact_boundary` on the same UUID. `/clear` then produced `SessionStart` with source `clear` on a new UUID. The next ordinary prompt used the new UUID. |
| Codex 0.178.0, `thread/compact/start` on an idle thread | Both App Server transports returned success, then emitted `item/started` and `item/completed` for `contextCompaction` and a completed turn on the same thread. |
| Codex 0.178.0, the same RPC during a turn | In each transport, the test stub held the model response for an ordinary turn. The RPC returned success. While the response was still held, the original turn ended as `interrupted` and the compaction turn completed on the same thread. The attached TUI remained alive. |
| Codex 0.178.0, clear | A direct `thread/clear` request returned an unknown-method error. `thread/start` returned a new ID. The earlier TUI trial showed that selecting the new ID is a separate client-side action. |

To reproduce the Claude checks, launch with `--session-id` and
`--messaging-socket-path`, send newline-delimited `type: user` JSON
with the matching `session_id`, and log hooks in the disposable
configuration. For the positive control, run
`claude -p --verbose --input-format stream-json --output-format stream-json`
and send each record after the previous result. The Codex checks initialize
a client, create or identify its loaded thread, and warm it up. For the
busy case, let `turn/start` reach the model stub, withhold its response,
and issue `thread/compact/start` with the same `threadId`. Compare the
original and compaction turn IDs and statuses before releasing the stub.
These are functional checks with one busy run per transport. They do
not establish Linux behavior, real model quality, draft preservation, or
delivery across a live Azami seat change.

## Integration boundary

**Claude.** The Worker sends [a user record over the socket](../../apps/worker/src/delivery.rs).
The socket tests demonstrate prompt delivery only. `PreCompact` can
veto a compaction and `PostCompact` observes completion. Neither hook
initiates a lifecycle operation. The SDK's streaming controls apply to
the process the application owns. A new SDK process with the same
transcript does not control the running TUI. Agent view and background
agent control were explicitly disabled. Authenticated Remote Control
was outside the trial. [Environment variables](https://code.claude.com/docs/en/env-vars),
[hooks](https://code.claude.com/docs/en/hooks#precompact), and
[Agent SDK streaming](https://code.claude.com/docs/en/agent-sdk/streaming-vs-single-mode).

For exit and clear, use the existing `azami agent run claude` parent
and `azami member restart MEMBER --fresh` after the owner observes the
human-initiated exit. Fresh restart launches a new UUID and transfers
the seat through its existing checks. Remote exit would also need
runtime-owned evidence that stopping is allowed and will not discard an
unsent draft. A PID check, an observer's idle display, and an OS signal
provide no such interlock. [Managed Claude sessions](../../openspec/changes/archive/2026-12-27-manage-claude-sessions/design.md).

**Codex.** `thread/compact/start` is a native command on the App Server
that owns the live thread. Its empty reply acknowledges submission.
Completion evidence is a `contextCompaction` item and a successful
turn on the pinned thread. `thread/start` creates an independent thread,
`thread/revert` trims stored turns, and `turn/interrupt` cancels a
turn. None is a switch of the attached TUI to a new conversation.
[App Server compaction](https://learn.chatgpt.com/docs/app-server#trigger-thread-compaction)
and [0.178.0 request schema](https://github.com/openai/codex/blob/rust-v0.178.0/codex-rs/app-server-protocol/schema/typescript/ClientRequest.ts).

For a later compact action, pin the current placement, verified TUI
attachment, private App Server generation and thread at dispatch. The
0.178 request takes only `threadId`. An idle read followed by this RPC
can race a human turn, even while Azami delivery is paused. Look for an
atomic idle-only admission at the runtime before exposing routine
cleanup. Keep compact opt-in and outside ordinary Task closure. Reuse
the native routing proof for that adapter and record its result separately
from Task or Message Receipts. If submission might have happened and
completion is unconfirmed, reconcile from the original attempt without
submitting again. Keep clear separate since it replaces the session and
requires the old delivery route to be retired. None of these paths needs
Herdr or terminal input.
