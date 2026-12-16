# Compacting a seated agent without terminal input

## Recommendation

Keep the current text delivery routes for Tasks and Messages. Neither
route executed a slash command in the tested agents. A future
`azami task close --compact` can be an opt-in request for one typed
operation. Enable it only when the assigned Member's verified runtime
has a native command endpoint. Codex has such an endpoint on an App
Server that owns the live thread. Claude Code has it in a stream owned
by the application that launched the headless session. This research
found no equivalent programmatic entry point into an ordinary running
Claude Code TUI.

## Isolated runtime observations

Tests used the installed binaries on macOS, disposable homes and working
directories, synthetic input, and loopback model fixtures returning
fixed responses. Agent processes could reach only loopback. The Claude
socket tests opened a private PTY and never wrote to its input. The Codex
TUI tests supplied the initial fixture prompt as a launch argument and
used the native queue or App Server afterwards. No live model, ambient
credentials, regular panes, or deployed Azami were involved.

| Runtime and route | Observed result |
| --- | --- |
| Claude Code 2.1.346 and 2.1.348, existing messaging socket | Bare `/compact`, bare `/clear`, and `/compact` in the Azami-style text envelope each reached `UserPromptSubmit` and the model as ordinary input. Each had the original session ID. Neither a manual compaction hook nor a clear event fired. |
| Same Claude versions, one owned `claude -p --input-format stream-json --output-format stream-json --verbose` stream per version | A synthetic user turn followed by `/compact` emitted manual `PreCompact`, `PostCompact`, and a successful `compact_boundary` on the same ID. The next input, `/clear`, emitted `SessionStart` with source `clear` and a new ID. A follow-up turn used the new ID. |
| Claude Code 2.1.348, second process using `--resume` of a still-running SDK-style session | The second process successfully compacted the persisted session. The original open process's next request still included the original fixture turn. Transcript access does not give control of the live process. |
| Claude Code 2.1.348, `claude remote-control` from an isolated signed-out home | The CLI exited 1 and required a claude.ai login. Authenticated Remote Control was outside this fixture. |
| Codex 0.177.4 and 0.178.0, `thread/compact/start` | Completed in both stdio App Server sessions and both private Unix App Server sessions with an attached TUI. Each returned an immediate acknowledgment, emitted a started and completed `contextCompaction` item, and ended the compaction turn successfully on the original thread ID. A separate `thread/start` returned a new ID in each stdio session. |
| Same Codex versions, `codex queue` on a private App Server and on a standalone TUI | A neutral control and bare `/compact` and `/clear` were accepted. Thread history recorded each as an ordinary user turn on the original thread. The attached test emitted no compaction item for either queued slash string. |

The first standalone Codex probe stopped waiting for queue pickup while
its synthetic input was still recorded as an ordinary queued item.
The repeat checked the completed turn in thread history with a neutral
control. These are functional observations. They do not establish
queue latency, real model quality, or live Azami seat continuity.

To reproduce, launch Claude's socket fixture with an explicit
`--messaging-socket-path` and send the existing Worker JSON user record.
Compare `UserPromptSubmit` and the compaction hooks. In print mode send
successive stream-JSON user records only after the previous result.
For Codex, initialize a disposable `codex app-server --listen stdio://`
or attach the TUI to a private `--listen unix://PATH` server. Seed one
completed turn, confirm the loaded thread on the Unix server, and call
`thread/compact/start` with that ID. Compare its notifications with
`codex queue --thread ID --message /compact` and `--message /clear`
and inspect the synthetic user turn records in the disposable history.

[Claude Code documents the SDK input stream](https://code.claude.com/docs/en/agent-sdk/streaming-vs-single-mode)
and its [compaction boundary event](https://code.claude.com/docs/en/agent-sdk/typescript#sdkcompactboundarymessage).
[PreCompact and PostCompact](https://code.claude.com/docs/en/hooks#precompact)
run around compaction. The first can veto it and the second can attest
completion. Neither supplies a command endpoint. Claude Code documents
[Remote Control](https://code.claude.com/docs/en/remote-control#requirements)
as a signed-in UI connected to the running local process. The documented
requirements and isolated failure leave it unsuitable as an Azami adapter
for ordinary API-key or offline installations.

[Codex App Server compaction](https://learn.chatgpt.com/docs/app-server#trigger-thread-compaction)
targets the live thread on its owning App Server. The empty acknowledgment
only confirms that the request was accepted. The completion item and turn
result give separate evidence. [Codex TUI clear](https://learn.chatgpt.com/docs/developer-commands?surface=cli#clear-the-terminal-and-start-a-new-chat-with-clear)
also switches the visible TUI to the new thread. Creating another thread
by RPC does not ask the attached TUI to switch. No native TUI clear or exit
control was established by this probe.

## Reuse the authorization and delivery checks

The shipped Worker calls [Codex queue](../../apps/worker/src/delivery.rs#L1637)
and emits a [Claude user message envelope](../../apps/worker/src/delivery.rs#L1721).
Their successful writes and text receipts say nothing about compaction.
The command path can share the Worker binding checks, one-time input
admission, deadlines, and delivery status. It needs a separate typed
runtime action and completion evidence correlated to the selected
session and operation. Sending the literal slash command over either
text path would start a user turn.

The smallest candidate is a single `Compact` action with no free-form
command or arguments. Scope it to a current verified coordinator of the
Team and the closed Task's current assignee. The existing Member policy
already limits [Task close](../../packages/application/src/authorization.rs#L133)
to the coordinator. Operator authority for ordinary close does not have
to include runtime control. Keep the operation explicit and opt in.
Accept it only when the assignee has no other active Task, unresolved
input, or active native turn. A local user can start a turn after a read,
so an adapter also needs evidence that it can reject a busy target or
serialize with native turns without interrupting them.

If folded into `task close`, register one operation with the close using
the same immutable Command ID. Keep the close result and compaction
result independently visible, so a committed close cannot look undone
after an unsupported, expired, or uncertain compaction. Check support
before accepting an explicit compact request where possible. Once an
attempt may have reached the runtime, reconcile from completion
evidence. A lost response without that evidence remains uncertain.
The Codex compaction RPC has no caller-supplied idempotency key in the
documented request. Retrying a Task close must not dispatch it twice.

Pin the Team, Member placement Event, Node, pane, native session, and
endpoint generation. Recheck the binding and coordinator authority at
admission and the live endpoint immediately before dispatch. Verify the
native result and fetch a fresh observation after completion. Success
requires the original session on the original pane with the same
authorized placement. A change or missing observation leaves the
operation unconfirmed or refused. An acceptance fixture would check the
Herdr identity and one subsequent seated command, and refuse cases
where another pane, session or seat takes over before execution. See the
[prior disposable Herdr continuity check](../reviews/seat-continuity-after-clear.md).

Keep clear, new, exit and bare restart outside this candidate. Earlier
Herdr observations and the new headless clear and App Server new-thread
checks show that these operations can replace the identity. Resuming
an exact ID can restore conversation history, but a stopped process
still creates an observation gap. Seat transfer or restart would need
a separate ownership and recovery contract.

## Dependencies on deferred Codex App Server work

The tested RPC can be useful once the Worker can identify and reach the
App Server that already owns the verified thread. It needs a private
same-user socket, a trusted match between the pane's runtime and that
socket, an initialized compatible protocol, and evidence that the
bound thread is currently loaded. A second server resuming the same
transcript does not establish ownership of the existing TUI. Keep
missing, busy, unloaded, or incompatible endpoints out of command
dispatch. No terminal-input fallback is required.

The [on-hold queue research](../experiments/worker/codex-native-queue-pickup.md#shared-app-server-preregistration)
found that a shared daemon can give the agent the daemon's pane
environment instead of the seated pane's. A
[per-pane App Server](../experiments/worker/codex-native-queue-pickup.md#per-pane-app-server-preregistration)
preserved pane environment in the fixture, with a separate process and
launch and cleanup ownership for each pane. Select an endpoint ownership
model and verify pane environment, observations and receipt routing
before enabling command delivery. A dedicated Claude SDK launch would
likewise have to own the stream and publish the live session binding.
These are separate prerequisites. The existing text routes can ship
and operate independently.
