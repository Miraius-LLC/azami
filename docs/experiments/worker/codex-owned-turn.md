+++
date = "2026-12-21"
topic = "worker"
trial_kind = "latency"
title = "Check Codex turn ownership and tool hook cost"
status = "On hold"
reason = "A tool hook needs exclusive delivery ownership and a separate start acknowledgment."
revisit_when = "Compare no-hook and approved-hook samples with the actual Worker exchange and verify one input across interrupted hooks and queue fallback."
+++

# Check Codex turn ownership and tool hook cost

## Preregistration

Compare a real terminal window on its owning App Server with another
App Server over the same Codex profile. Hold a synthetic tool until the
sender has tried both routes. Check the thread ID, turn ID, and next model
request, and follow two enqueued Messages through history.

Measure from the fixture tool's final timestamp to the next model
request, without a hook and with a trusted PostToolUse hook that returns
a synthetic body. Test whether a new, untrusted hook runs and requires
review. The sample excludes a real Worker exchange.

## Conditions

Azami baseline b500d6c5 has the same native submission code as the
4ed5798d observation. Candidate entry points are
[submit_codex](../../../apps/worker/src/delivery.rs) and
[the CLI delivery status](../../../apps/azami/src/team_messages.rs).
Tests ran on arm64 macOS with Codex 0.179.0, isolated homes, synthetic
data, and loopback-only Responses. CPU affinity, colocated load, and
machine dependence were not measured. A first timing attempt mixed clock
bases and was discarded. The sandbox initially prohibited the setuid
system ps used by daemon startup. The successful trial used a non-setuid
copy inside the fixture.

## Results

- The owning server returned active / inProgress. Another server over
  the same profile returned notLoaded / interrupted. Steer entered the
  next model request in the original turn alongside the tool output.
  The two queue entries became two subsequent turns in order.
- A flagless TUI discovered the existing daemon with daemon auto-start
  disabled. When the daemon refused the paginated turn lookup with
  -32601, a thread read including turns exposed the same active turn.
  After stopping the daemon, a fresh TUI used its embedded server. A
  0.179.0 TUI attached to a 0.178.0 daemon and completed a prompt. These
  samples do not establish recovery of a running turn after a daemon
  crash or compatibility for every version pair. A new observer then
  connected, submitted once after a refused stale steer, and saw one
  queued input reach the replacement conversation after the TUI's /new
  and first prompt. The observer reconnect does not model an Azami
  Worker process restart.
- The candidate Worker submission code ran against the real TUI using a
  temporary test entry point. The relay forced a missing-method reply
  for the paginated lookup. The Worker then read the active thread and
  steered the full 19,847-byte body once into the original turn. A Task
  used only the queue. Moving the end of the turn before steer produced
  one explicit refusal and one queue submission.
- Codex displayed “1 hook needs review before it can run” for the
  untrusted hook, which did not run. The approved hook supplied its
  body in the next model request. When the same body was also queued,
  it entered a second turn.
- Six sequential samples each: no hook 7.338–12.371 ms (median 8.231 ms),
  trusted hook 17.134–22.594 ms (median 21.341 ms). The median difference
  was 13.110 ms under this fixture. There was no paired A/A comparison
  or production latency measurement.

[Routing and duplicate evidence](codex-owned-turn-split.jsonl) is
excerpted from synthetic originals with SHA-256
4bdb3e8c94e42b604801bcb1b305201df900264a3fe5934e203f03c77f9c75cb
and 8da1478384c1bd15f2114dbf0e75586ff70a4dfc06fe81c4ffae9f5223df0f21.
[Hook samples](codex-owned-turn-hook-timing.jsonl) come from the original
journal with SHA-256 f0a1536c9ab33e86313db3c4bda39268988c329e32bedd5a77e186204346ca87.
The
[launch results](codex-owned-turn-launch.jsonl) include the candidate
relay excerpt. Its original SHA-256 is
11a9661f97b666dd247859cbc98b483f24610017c85bb1e3eb27ced81159a7d5. Contact the maintainers with the record link for
the untrimmed fixture journals. The App Server and TUI fixture processes
were stopped. No daily profile was changed.

## Decision

Prefer the existing shared daemon and steer path. Use the compatible
thread read only after explicit method refusal, within the original
deadline. Mark queue acceptance separately from the start hook.
A forced embedded launch has no other process's socket to target.
The hook alternative is pending review.

## Revisit conditions

Measure the real local Worker exchange against the same no-hook control.
The hook needs one claim shared with queue submission, confirmation
that Codex consumed the returned context, and an end-of-turn signal for
windows that run no tools. Verify these with hook interruption, Worker
reconnection, normal completion, and queue fallback.
