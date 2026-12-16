# Agent exit and fresh restart without pane input

This follows the command-entry research at `cd9575f2`. The requested order is
exit, clear, then compact. This trial used macOS, Herdr 0.9.5, Claude Code
2.1.348, and Codex 0.178.0. The Herdr server, socket, home, shell, and workspace
were disposable. Outbound access was blocked, and neither agent ran a model
turn. A private fixture FIFO let the pane's shell launch a whitelisted
command as its foreground child. No keys, text, or prompt were sent to a pane.

## What worked

| Trial | Observed result |
| --- | --- |
| Stop and restart Claude Code | Herdr process-info identified a foreground Claude process and the underlying shell. A single SIGTERM to the verified child returned the pane to that shell. Relaunch kept the pane and terminal IDs. The installed Claude `SessionStart` hook reported the fresh UUID supplied with `--session-id` before the first turn. Two fresh starts reported different UUIDs. |
| Clear a Claude conversation by restart | A synthetic two-entry transcript resumed into a pane and displayed its old exchange. After SIGTERM and a fresh launch in the same pane, the startup hook reported a different UUID, the old exchange was absent from the new screen, and only the old transcript existed on disk. |
| Stop and restart Codex | SIGTERM to the verified foreground child returned the pane to the original shell. A fresh process showed the blank composer and a different session ID in the native status line. The pane and terminal IDs stayed the same. Both launches began fresh, so this checks ID rotation and startup, with no populated Codex conversation in the fixture. |
| Obtain Codex identity before the first turn | The status line showed a new UUID while Herdr lacked an automatic session report and Codex had no rollout file. Calling `pane report-agent-session` with the screen-read UUID populated Herdr's metadata. That confirmed what the API stores, with no proof of process ownership or native delivery readiness. The [fresh-seat trial](codex-fresh-seat.md) separately observed that the native queue rejects a fresh UUID without a rollout. |
| Close a pane containing Claude | `pane close` removed the pane and terminal. A new split had different IDs, so closing a pane cannot preserve the same pane binding. |

[Herdr's CLI reference](https://acrogenesis.com/herdr/docs/cli-reference/) exposes
`pane process-info`, `pane close`, and `agent start`. The installed
`herdr --skill` describes `agent start` as submitting a shell command in the
pane. The implementation encodes a shell submission and writes it to the PTY
(Herdr `src/app/agents.rs:197–224`). The trial therefore used the fixture
launcher instead. A shipping launcher that starts an agent in the existing
pane without sending PTY input remains a prerequisite. Process-info is useful
for observing PID, foreground group, and shell PID. Its response did not
include a process creation token or a conditional stop handle.
[Herdr Socket API](https://acrogenesis.com/herdr/docs/socket-api/)

A fresh interactive launch without resume gives a new conversation. The
working directory, terminal scrollback, and saved transcripts remain. Agent
startup settings and project instructions can still load.
[Claude Code sessions](https://code.claude.com/docs/en/how-claude-code-works)

## What would prove the new seat

Claude Code documents `--session-id` for startup and `SessionStart` for
reporting the session. A launcher can select a fresh UUID and validate a
startup report associated with the process it started. A plain Herdr
session report is a caller-provided observation. Require a report tied to
the launch instance, with the expected provider, pane, terminal, process
identity, and UUID. Seat binding and ability to receive a native delivery
are separate checks.
[Claude Code CLI reference](https://code.claude.com/docs/en/cli-reference),
[Claude Code hooks](https://code.claude.com/docs/en/hooks#sessionstart),
[Herdr agent integration](https://acrogenesis.com/herdr/docs/agents/)

Codex 0.178.0 exposed a generated ID in its UI before the first turn but
provided no tested, trusted pre-turn report to Herdr. There is no equivalent
fresh-session UUID flag in the installed CLI. `codex resume ID` selects an
existing session. App Server's `thread/start` creates a thread of its own.
Before an App Server operation can target an existing pane, it needs a
conditional link to that pane's current TUI attachment. The paused design at
`644c7b11` (`openspec/changes/own-codex-pane-sessions`) records that the old
thread still accepted enqueue after `/clear`. Finding or creating a thread ID
does not establish that link.
[Codex CLI reference](https://learn.chatgpt.com/docs/cli/reference#codex-resume),
[Codex App Server](https://developers.openai.com/codex/app-server)

## Lessons from earlier implementations

Earlier implementation research suggests verifying three outcomes
separately: the old agent exited, the intended new session started, and
the replacement seat can receive work. A new session in the same pane
only proves the second outcome when the session is tied to the launch.
If an operation stops between outcomes, report the last verified step
and keep delivery paused. An acknowledgement alone cannot justify sending
the stop or launch again after an uncertain result.

Tests for the native exit and launch path should use a disposable real
pane. Tests with simulated process and seat operations can cover
authorization, ordering, and interruption independently.

## Current seat changes

Current `member move` changes a role with the original Node, pane, and
session binding still matching (`apps/cli/src/formation.rs:2748–2791`).
It cannot adopt the new session after a restart. Keep the role and require
an explicit coordinator action to replace the session binding. Compare the
old placement event and binding at commit, recheck coordinator and Worker
authority, and match a fresh observation to the owned launch and its new
session. A matching label, pane ID, or old PID alone permits adoption of an
unrelated occupant. Azami already observes foreground processes and checks
macOS process generation for native routing
(`plugins/herdr/src/observation.rs:285–313`,
`plugins/herdr/src/worker.rs:392–466`); those observations do not reserve
a process against replacement.

## When stopping is safe

Herdr's status is insufficient for deciding to stop. In the fixture it
reported idle during Codex's hook trust prompt. A launched Codex with a
blank composer also appeared as unknown until a report was supplied. The
tested API exposes no authoritative draft flag from either agent. Reading
the rendered screen can expose drafts and cannot reliably establish that
the input is empty.

Require an affirmative provider or owner signal for both idle and
draft-empty, with a guard that prevents a draft or turn from starting
between the check and stop. Signal only the owned process generation, and
observe its exit before launching another. Independently checking process
identity and then sending a PID signal still leaves a race. The controlled
fixture did not exercise this race. An unmanaged pane with unknown draft
state should stay running. No safe unattended path for that pane was
demonstrated for either provider.

## Control surfaces for a running session

| External surface | Interrupt, exit, clear, or compact | Session identity and saved state | Safe from outside the pane? |
| --- | --- | --- | --- |
| POSIX `SIGINT` | A documented turn interrupt for headless Claude. Both tested interactive CLIs exited when idle and while waiting for a model response. It did not leave either interactive process ready for another turn. | The started request was canceled; the submitted prompt remained in the original saved session. No clear or compaction. Draft recovery and general transcript durability were not established. | Use only for an owned process when its exit is permitted. A terminal shortcut and an OS signal are different paths. [Claude headless signal contract](https://code.claude.com/docs/en/headless#stop-a-run-with-sigterm) |
| POSIX `SIGTERM`, `SIGHUP` | Both exited the interactive children in the live-turn trial. Neither performs clear or compaction by itself. | The submitted prompt survived in each original fixture history. A subsequent fresh launch chose a new ID. Headless Claude documents that TERM leaves an unfinished turn with no result. | Use an owned child and a stop guard. A successful signal call is separate from observing process exit. Unsent drafts were outside the trial. [Claude headless signal contract](https://code.claude.com/docs/en/headless#stop-a-run-with-sigterm) |
| Claude Code lifecycle hooks | Hooks run at provider-defined events. The fixture injected context with `UserPromptSubmit` and denied a tool at `PreToolUse`; the same turn continued. Writing an external file while the model request was held did not fire a hook. No external interrupt, exit, clear, or compact command was available through hooks. | Submission, veto, and completion hooks carried the same native ID. A completed turn leaves room for an unsent draft. | Use them as evidence tied to an owned launch or as in-turn policy gates. They supply no draft state or stop admission. [Claude Code hooks](https://code.claude.com/docs/en/hooks) |
| Claude Code Remote Control | An authenticated UI can continue or steer an enabled local session. A supported machine endpoint for these four operations or for draft state was not established. | The UI shares the local conversation. A signed-out disposable test could not start Remote Control. | No unattended Azami path established. [Remote Control](https://code.claude.com/docs/en/remote-control) |
| Owned Claude SDK or stream-JSON process | SDK interrupt and close apply to its own process. The earlier loopback fixture also ran `/clear` and `/compact` on its owned print-mode stream. | Clear created a new ID; compact kept the ID. Resuming a transcript in another process gave no control over the already-running TUI. | Applicable to a future SDK-owned session with its own input and authority. Existing TUI seat control is outside that contract. [Claude Agent SDK](https://code.claude.com/docs/en/agent-sdk/streaming-vs-single-mode), [headless signal contract](https://code.claude.com/docs/en/headless#stop-a-run-with-sigterm) |
| Codex App Server | `turn/interrupt` canceled the active turn of a real TUI attached to a private server; the TUI stayed alive. Earlier trials confirmed `thread/compact/start` on a loaded thread. `thread/start` creates a new thread without switching an existing TUI. | Interrupt ended the turn as `interrupted` and kept its thread ID. Compact keeps the thread ID and emits a compaction item. Neither proves draft state. | Only when the endpoint and target thread are bound to the current TUI attachment. A stale thread can survive clear. [Codex App Server](https://learn.chatgpt.com/docs/app-server) |
| Claude messaging socket and Codex native queue | Earlier loopback trials delivered slash strings as ordinary turns. No lifecycle operation was observed. | Delivery targeted the original session. Text acceptance proves nothing about drafts, termination, or compaction. | Continue using these routes for text and exclude them from lifecycle control. |

### What the running-turn fixture observed

The bootstrap prompt was a process argument in a disposable Herdr
instance. A loopback endpoint held the model response open, so the
fixture could observe an active turn before signaling a verified child.
No pane input, real model request, or draft was used. There were two
active runs per provider and signal. The second run also captured the
child's shell status.

| Provider | SIGINT | SIGTERM | SIGHUP |
| --- | --- | --- | --- |
| Claude Code 2.1.348 | Exited (0) | Exited (143) | Exited (129) |
| Codex 0.178.0 | Exited (1) | Exited (143) | Exited (129) |

Every signal canceled the open model response and left the submitted
prompt in the fixture history. Claude emitted `SessionEnd` with reason
`other` for all three. An exit status of 0 did not mean that the turn
finished. These observations do not establish persistence of partial
tool results or unsent input.

In the Claude hook run, a marker added by the submit hook reached the
loopback server. A file written while the request was held produced no
additional hook event during the observation window. When the stub
released a tool request, `PreToolUse` ran, its denial reached the
model as a tool error, the tool did not run, and `Stop` followed on
the same session. Hook context and decisions take effect at an event.

For the Codex RPC run, the fixture matched the TUI's native status-line
ID to the active turn in local fixture history. The server listed two
loaded thread IDs, so selecting a thread from that list alone would
have been ambiguous. The RPC canceled the open request and the same
thread emitted `turn/completed` with status `interrupted`. The TUI
PID remained alive. This exercise used an already attached TUI on a
private App Server and a controlled attachment with no session switch.

## A Herdr-only path

Herdr 0.9.5 can directly launch a manifest command with
`plugin pane open` in a new split or tab. Its `--target-pane` parameter
selects where to put a split. It does not replace the process in that
pane. The manifest command receives a new ordinary PTY-backed pane.
A plugin action also spawns a manifest command directly, separately from
the pane's PTY. Actions can request an operation from a local owner.
They do not reserve input to another pane or become the parent of its
agent. Azami's current plugin opens a picker and has no agent-owning
entrypoint (`plugins/herdr/popup/herdr-plugin.toml:8–20`).
[Herdr plugins](https://herdr.dev/tui/docs/plugins/),
[Herdr CLI reference](https://herdr.dev/tui/docs/cli-reference/)

In an isolated split, a temporary manifest started a shell supervisor
directly. It launched a real Claude Code child before any turn. A
`release-agent` call left the exact child running. After separately
sending TERM and observing exit, an off-pane plugin action signaled
the supervisor through a fixture file. The supervisor started Claude
with a different `--session-id` in the same pane and terminal. No PTY
input was sent. Herdr still showed the old session ID from a manual
report after the replacement started. The new process and argv were
visible in process-info. Automatic hook registration of the new ID and
Azami reseating were not demonstrated in the plugin split. The fixture
and sandbox server were stopped.

The scope can be limited to new, explicitly managed Member panes:

1. **Launch.** Add an ordinary plugin pane running an Azami-owned
   supervisor and a fixed provider launch recipe. Let the supervisor
   launch the agent with that pane's PTY and wait for the owned child.
   Use a local control channel for typed stop and fresh-start requests.
   Keep the supervisor alive between children. Current `agent start`
   sends input, and `pane close` destroys the pane. Neither is needed
   for this managed path.
2. **Stop admission.** Fence Azami delivery for the old placement.
   Require the provider to be idle and an empty composer to be
   guaranteed before stopping. One path is an intentionally read-only
   managed pane where user input has been excluded from the start and
   the supervisor can serialize native turns with stopping. For a pane
   accepting human input, a provider or Herdr interlock must check empty
   input and prevent new input during the stop. The plugin APIs tested
   here supply no such interlock. Refuse the operation until the chosen
   mode provides that guarantee. A single user action clicking an
   existing pane does not establish either condition.
3. **Reseat.** Have the coordinator explicitly select the Member. Bind
   the new native startup report to the supervisor's launch instance
   and compare the old placement when creating the replacement seat.
   Use `pane process-info` as an observation, `release-agent` for
   Herdr lifecycle authority, and `pane report-agent-session` to
   publish verified metadata. Those calls confer neither process
   ownership nor Azami seating authority. For Claude, use the selected
   UUID and a startup report tied to the launch. For Codex, wait for
   trusted native proof, with pre-turn proof still open. Resume
   delivery only when the new binding is independently verified.
   [Herdr Socket API](https://herdr.dev/tui/docs/socket-api/)

## Smallest candidate

A coordinator explicitly specifies the Member. A stop-only action such as
`azami member stop MEMBER` could stop an owned idle process, leaving the
pane's shell, if a standalone exit is required. A single
`azami member restart MEMBER --fresh` could cover exit plus clear and
explicit reseating. Require `--fresh` for that first version so the
context reset is deliberate. Leave resume and compact for separate work.

Check ownership, draft and idle state, active Tasks, and unresolved
delivery before stopping. Hold delivery to that placement during the
operation. Restart only after observing exit. Rebind only after verified
startup, with a new placement event and authority checked again. Never
reuse old receipts or silently follow the next process in the pane. For a
lost response, check the existing operation by ID before acting again.
If startup or identity proof fails after exit, leave delivery paused and
report which step occurred. The smallest Codex scope would stop at
verified process exit pending a trusted pre-turn identity signal for
reseating. Claude has the pre-turn identity building block, with the
launcher and idle/draft interlock still needed.

Suggested refusals:

- “The Member is working. The agent was left running. Finish the current task before restarting.”
- “Draft status is unavailable. The agent was left running. Use the pane directly when the input is clear.”
- “This pane has no supported launcher. The agent was left running. Restart it from the pane.”
- “The old agent exited, but the new session could not be verified. Delivery is paused. Check the pane and seat the intended session explicitly.”

The disposable processes and Herdr server were stopped after the trial.
No Azami product code or tests were changed.
