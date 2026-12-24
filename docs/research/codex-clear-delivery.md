# Codex Task Delivery after clearing or resuming a thread

**Date:** 2026-12-16.

## Fixture

Built Azami from `fad8788a` and used its normal Server, Worker, Member
command, native queue, and hook Receipt paths. Each run used a disposable
Herdr 0.9.5 session, two stock Codex 0.178.0 TUIs launched with
`--no-daemon`, and one SQLite Ledger. Codex used a local Responses stub.
The fixture used its own home and enrollment and bypassed hook trust only
for its installed fixture hooks. It used no external model or personal
conversation. An Operator seated the coordinator and reviewer once. All
scored `task create` calls were from the existing coordinator seat.
The reviewer was never reseated.

Before scoring each run, a control Task entered the reviewer's original
thread once and recorded one `turn_started` Receipt. `/status` in the
reviewer identified the thread selected by the TUI. Herdr's pane list
independently identified the session used for routing. The Worker invoked
the stock `codex queue` executable through a fixture wrapper that relayed
the arguments unchanged and recorded only exit, the target, and whether
Codex acknowledged enqueue. Counts in the table use user-message items in
Codex's thread-history SQLite database, filtered by an independent marker
for each Task. Receipt and deferral states came from `azami task list`
and were checked against Ledger Events. Thread IDs below are aliases.

## Observations

| Condition at Task creation | Queue and Codex history | Azami |
| --- | --- | --- |
| Before `/clear`, control | One accepted enqueue and one completed turn in the original thread. | One `turn_started` Receipt. |
| After `/clear`, TUI shows the new ID and Herdr still shows the original ID | In two runs, one acknowledged enqueue to the original thread and one completed turn in that thread per Task. The original thread picked up the input before any `/resume`. Zero Task inputs appeared in the cleared thread. | Creation succeeded. While queued, the sampled Task had `handoff_outcome_unknown` and no Receipt. Each then received one `turn_started` Receipt for the original attempt. There was no `binding_changed` deferral. |
| After a fixture turn in the cleared thread, Herdr shows the new ID | No attempt to invoke `codex queue`, and no Task input in either thread. | Creation succeeded. Delivery was deferred with `binding_changed`, recovery was `blocked` with `before_admission`, and there was no Receipt. |
| After `/resume ORIGINAL`, TUI shows the original ID and Herdr still shows the cleared ID | No queue call or Task input in either thread. In two runs, a later manually initiated turn completed in the original thread while Herdr still showed the cleared ID. | Creation succeeded. Delivery remained `binding_changed` with no Receipt. |
| After `/resume ORIGINAL`, positive control with Herdr explicitly given the verified original ID | One acknowledged enqueue and one completed Task turn in the original thread. Zero Task inputs in the cleared thread. | The old seat accepted a new Task without reseating. During observation, no matching `UserPromptSubmit` probe event or Receipt appeared and input stayed `handoff_outcome_unknown`. The earlier blocked Task stayed blocked. |

In the positive control, the fixture sent Herdr a
`pane report-agent-session` with the independently verified original
thread, the usual Codex integration source and a new sequence number.
The fixture did this only after scoring the unmodified `/resume` path.
It tested what Azami does if the original ID returns to its observation.
It did not demonstrate that the stock resume hook publishes it. The
cause of the missing hook event in this control was outside this probe.

For the blocked cases the Ledger contained `delivery_deferred` and no
offer reservation or input admission for those Tasks. This distinguishes
the Server's observation gate from a Worker refusal during the last
pre-input read. The observations cover the stock embedded-TUI launch and
standalone Worker queue path. The default Codex daemon-backed TUI was
outside the fixture.

## Code interpretation

The Server builds the offer using the recorded seat session
([`run_commands.rs`](../../apps/server/src/run_commands.rs#L898)). Its
offer reservation checks the current projection and can return
`binding_changed` before the Worker receives an offer
([`registry.rs`](../../apps/server/src/workers/registry.rs#L519)). The
Worker compares the seat against Herdr's current session snapshot during
selection and again before input
([`delivery.rs`](../../apps/worker/src/delivery.rs#L931),
[`delivery.rs`](../../apps/worker/src/delivery.rs#L1598)).
Both comparisons can accept the same stale Herdr identity. The
standalone queue receives that exact native ID and can accept input for
its original thread
([`delivery.rs`](../../apps/worker/src/delivery.rs#L1645)). A correlated
Receipt confirms that the old thread started a turn, even if the TUI
had already moved on.

## Smallest change to investigate

Keep the existing seat and input-admission checks. At the point where
Codex commits an enqueue, require the exact thread and live attachment
generation expected by the seat to still match the foreground TUI.
Re-reading the Herdr snapshot while it still reports the original session cannot catch the observed
disagreement. A separate authoritative pre-send read could reduce the
window, but a switch after that read can still race enqueue. Until a
runtime exposes that conditional enqueue, the source of truth needed to
reject this case is missing. The existing
[owned Codex pane design](../../openspec/changes/archive/2026-12-24-own-codex-pane-sessions/design.md)
sets that contract. No implementation change was made here.

## When the pane observation changes

With Codex 0.178.0 and Herdr 0.9.5, four stock `/clear` trials still
showed the old ID in Herdr at **5.017–5.020 seconds** after the harness
sent the clear Enter key. The TUI status already showed the new ID by
0.742–0.753 seconds. No new-thread hook, or old-thread `SessionEnd` hook,
was observed during those idle intervals. The first fixture prompt then
ran `SessionStart` with `source=clear` and the new ID in all four trials.
Herdr returned that ID **75–226 ms** after the prompt Enter request.
Waiting for a five-second Worker refresh cannot discover an ID that
Herdr has yet to receive.

The released Codex source stores a pending start source when creating
the thread and runs that hook on the turn path. Herdr's existing Codex
integration consumes `SessionStart` and requires a transcript path.
Adding another matcher for `source=clear` can see the later notification
but cannot supply a notification while the new thread is idle.
[Codex 0.178.0 start source](https://github.com/openai/codex/blob/1009efd55b938f3e7c7e04d2ca19e4e54b2d389d/codex-rs/core/src/session/session.rs#L2373),
[turn path](https://github.com/openai/codex/blob/1009efd55b938f3e7c7e04d2ca19e4e54b2d389d/codex-rs/core/src/session/turn.rs#L401),
and [Herdr 0.9.5 integration hook](https://github.com/herdrdev/herdr/blob/2ecf19a92fc3a7fff75b6ce3655ef04f4625ec01/src/integration/assets/codex/herdr-agent-state.sh#L50).

Four explicit `pane report-agent-session` calls using the new ID read
from the fixture's TUI made the **first subsequent read** show the new ID
before any turn, **13–16 ms** from report invocation to the completed read.
The harness took about 0.75 seconds to obtain the ID through `/status`.
That was a fixture step. It establishes that Herdr can accept a verified
pre-turn ID and does not establish a production source for it.

The separate Worker trial held the second Herdr snapshot request in a
local relay, applied the explicit report, verified the new ID directly
with Herdr, then forwarded the request. The real Worker recorded
`before_input: binding_mismatch` after the Ledger had already recorded
`delivery_input_admitted`. It then recorded `delivery_input_not_sent` with
`session_mismatch`. No queue invocation, turn, or Receipt occurred for the
Task. The control in the same fixture had one enqueue, one completed turn,
and one Receipt. This verifies the Worker's final check even while the
Server has already admitted input.

The smallest candidate is to publish the verified new ID from the
runtime at the point where the TUI attaches to the new thread, using
the existing Herdr session report and the Worker's existing final
snapshot. A publication path with a verified attachment can supply the
ID without waiting for the first transcript. Stock Codex 0.178.0 offers
no observed immediate hook for this use. The idle stale window is at
least five seconds in the fixture and can last until the next turn.
A prompt-free producer would remove that turn dependency. Report latency
from a real producer remains unmeasured, and a switch after the Worker's
last snapshot can still race enqueue. Only Codex's acceptance-time
attachment check can close that gap. The
[timing record](../experiments/herdr/codex-clear-observation-window.md)
contains the paired samples, the pilot limitation, and the boundary trial.
