# Codex exit and fresh restart without terminal input

A terminal-neutral parent can stop and relaunch an owned Codex process. A
private App Server can expose the new TUI's thread before its first turn
and accept its first native Task. In Codex 0.178.0, an App Server can
create another thread while the existing TUI is running. The client
still owns which thread the TUI displays. An Azami integration needs
evidence of that attachment before it can publish a seat or offer input.

## Observed with Codex 0.178.0

The macOS fixture used fresh HOME and CODEX_HOME directories, a disposable
project, an output-only PTY, and one real Codex App Server per launch
bound to a loopback WebSocket. Test turns used a loopback Responses
stub. The harness sent JSON-RPC control requests and one native queue
request. It wrote nothing to the TUI input. A fixture hook recorded
event names and synthetic IDs. Hook trust was bypassed only for the
fixture. No regular panes, Azami Server, Worker, or credentials were used.

| Check | Observation |
| --- | --- |
| Blank first launch | The TUI was running and `thread/loaded/list` returned only A before a turn. |
| External clear-style request | `thread/start` with `sessionStartSource: "clear"` returned a different B. Both A and B remained loaded. There was no hook for B at creation. A completed a subsequent turn. The probe did not establish which thread the TUI was rendering. |
| Command environment | A real shell tool invoked on A wrote `CODEX_THREAD_ID` equal to A. The launch environment had a synthetic sentinel in that variable. Codex replaced it for the tool. The fixture also saw A's `SessionStart` followed by `UserPromptSubmit`. |
| Exit and relaunch | Signalling the owned TUI with SIGTERM and waiting for it collected its exit. Its separately started App Server was still running. After stopping that server, a fresh server and a new TUI in the same disposable project exposed only C, distinct from A and B, before input. `codex queue --remote ... --thread C` exited 0 and the first turn completed. |

Use `initialize` and `initialized` on the fixture connection, then poll
`thread/loaded/list` before sending input. Compare `thread/start` and
`thread/read` with the ID read by the tool, wait for TUI exit, and repeat
the loaded-thread query on the new instance before testing the native
queue. The initial raw Unix and proxy probes timed out at initialization.
The scored run used loopback WebSocket. The fixture saw no hooks for the
directly created B even after its test turn, so it does not establish
the hook timing for the TUI's own clear. See the separate TUI evidence
below. [Codex 0.178.0 App Server sources](https://github.com/openai/codex/blob/rust-v0.178.0/codex-rs/app-server/README.md).

## How a Worker can learn the current thread

`CODEX_THREAD_ID` identifies the thread of the shell tool at launch.
A shell started earlier can retain A, and the parent can inherit any
value. Treat an ID obtained this way as caller context and corroborate
it against the owned attachment. The 0.178.0 implementation explicitly
injects the ID while constructing the tool environment.
[Codex tool environment](https://github.com/openai/codex/blob/rust-v0.178.0/codex-rs/protocol/src/shell_environment.rs#L172-L175).

The stock TUI handles `/clear` as a local UI event, starts a fresh thread
and adopts it. A peer's `thread/start` does not direct that adoption,
and the loaded list can contain both IDs. The separate clear observation
trial in `94180485` measured four explicit Herdr reports at 13.31–15.91 ms
from report invocation to the first completed read. It supplied the ID
independently and did not time discovery. In the same research, the
stock hook reported the new ID at the first turn, after the idle gap.
An adapter can publish an already verified ID through Herdr. A Worker
without Herdr needs the same verified attachment from the launch
integration. A hook can wake reconciliation after a turn starts.
[Slash dispatch](https://github.com/openai/codex/blob/rust-v0.178.0/codex-rs/tui/src/chatwidget/slash_dispatch.rs#L386-L388),
[TUI clear handling](https://github.com/openai/codex/blob/rust-v0.178.0/codex-rs/tui/src/app/event_dispatch.rs#L728-L740),
and [fresh-pane probe](codex-fresh-seat.md).

### Tool shells spanning a conversation change

On macOS, Codex 0.180.0 and Claude Code 2.1.357 ran in disposable
homes and projects with loopback model stubs. The outer OS sandbox
blocked non-loopback network access. The probe used no production Ledger,
regular user configuration, or existing conversation.

| Runtime and operation | ID seen by a newly started shell |
| --- | --- |
| Codex App Server, fresh and resume | Current thread on both turns |
| Codex App Server, fork | New thread |
| Codex App Server, `thread/compact/start` | Same thread after the completed compaction item |
| Codex TUI, `/clear` | New thread, independently matched to the new rollout |
| Claude Code print mode, fresh and resume | Current session on both turns |
| Claude Code print mode, `--fork-session` | New session |
| Claude Code print-mode stream, `/compact` and `/clear` | Same session after compaction and new session after clear |

In a second Codex TUI run, a tool shell printed its ID on thread A and
blocked on a disposable FIFO. The terminal ran `/clear`. A fresh tool
shell printed B, matching the only new rollout. The fixture then wrote to
the FIFO. The surviving A shell launched a child that sent its inherited
`CODEX_THREAD_ID` to the loopback recorder. It still sent A. Each shell
in the table was sampled once per operation.

A child launched after the switch can inherit a previous thread ID
from a shell started before the switch. This met the stop condition for
the proposed environment-ID caller fast path. The probe did not exercise
Azami authorization or determine whether all of its OS and pane checks
would accept that child.

## What a parent-based restart could reuse

The current Claude parent verifies startup and waits for exit before
using the managed restart path. Codex could use the same parent and
Worker responsibility split, with a Codex-specific private App Server
connection and launch evidence in place of the supplied Claude UUID.
The first contained case is a user-exited, Azami-launched Codex TUI.
Reap it, close the old endpoint, create a fresh endpoint, launch a new
TUI without resume, and associate its initial thread with that launch.
Publish eligibility only once the Worker has independently confirmed
the exact endpoint, target and launch generation. Keep the explicit
coordinator seating action and the existing Delivery fences. The
shipped Claude restart installs a new Member in the same Role after
settled work. Same-Member recovery uses the separate rebind path.
[Managed Claude workflow](../architecture/agent-and-shell-integration.md#start-a-fresh-claude-code-conversation-in-the-same-terminal)
and [Member seat recovery](../seated-run-commands.md#restore-a-members-seat).

The signal test used an owned disposable process. It gives no evidence
about unsent drafts, or a race with a new user turn. Keep the first
workflow on already-exited windows. Live stop needs an affirmative
runtime check for idle input and pending drafts, plus ownership of the
exact child. A stock TUI that stays open and switches threads needs
attachment evidence at the switch and at input acceptance. A loaded ID,
a late hook, or an old endpoint can otherwise leave A addressable while
B is visible. The fixture did not seat C in Azami, test Linux, or run a
complete live recovery with a Receipt. It establishes the runtime steps
before seating and native queue delivery on the new endpoint.
