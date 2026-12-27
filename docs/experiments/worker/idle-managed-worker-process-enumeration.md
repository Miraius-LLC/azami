+++
date = "2026-12-27"
topic = "worker"
trial_kind = "cpu"
title = "Measure idle managed Worker process enumeration"
status = "On hold"
reason = "Thirteen idle panes triggered 260 full PID enumerations in 45 seconds, using about 59% of parent and child CPU combined. Zero panes triggered none."
revisit_when = "Prototype parent-owned coalescing only if fresh proof and open, close, and replacement timing are preserved."
+++

# Idle managed Worker process enumeration

## Protocol

Use separate disposable profiles with the `fc0c5f28d` managed Worker,
loopback TLS/SQLite and Herdr 0.9.5. Record the full PID enumeration in
the same debug build for zero panes and thirteen published substitute
Claude panes. Start each 45-second sample after setup. During sampling
send no commands, Tasks, Messages, input or pane changes through the
fixture. Keep the host's existing load. Measure the PID enumeration with
a thread CPU clock around its implementation. Use cumulative CPU time from
`ps` on the parent and child at the same boundaries. Include only fully
contained scan intervals. Some idle work outside the scan remains in the
process total.

Sample the deployed parent and child solely through cumulative process
CPU counters. Verify that both PID and start time match across samples.
The deployed sample cannot separate process enumeration from its other
work.

## Previous trials

[Herdr snapshot cadence](../herdr/observation-snapshot-cadence.md) chose
five seconds using 30 panes and two cohorts. It measured the host
snapshot request and Herdr CPU. Later qualification work includes extra
foreground checks in the Worker. [Thirty ordinary Claude terminals](ordinary-claude-terminal-discovery-cpu.md)
measured ordinary terminal route scans and kept their 500 ms cadence.
[Pane-creation gaps](../herdr/pane-creation-notice-gap.md) documented that
lifecycle notifications can miss a session-only transition and retained
the five-second fallback. [Single-process Worker](single-process-worker.md)
rejected removing the supervising process because Receipts were lost
while the Worker was stopped. These trials cover separate costs or
replacement contracts. The index search found no before/after trial of
sharing full PID enumeration across managed parent and child.

## Results

Both runs exited 0 on the same Apple Silicon macOS client without
induced load. The zero-pane sample took 45.090 seconds, with one-minute
load 9.67 to 8.78. The 13-pane sample took 45.125 seconds, with load
8.36 to 7.42. The first build failed before measurement because the
diagnostic tagging omitted a managed Codex call site. The build and raw
failure are retained. Both sampled profiles were stopped after capture.

| Panes | Worker process | Complete scans | Wall p50 / p95, ms per scan | Scan CPU, s | Total process CPU, s | Scan share of process CPU |
| ---: | --- | ---: | ---: | ---: | ---: | ---: |
| 0 | Parent | 0 | — | 0 | 0.06 | 0% |
| 0 | Child | 0 | — | 0 | 0.06 | 0% |
| 13 | Parent | 130 | 5.372 / 8.678 | 0.715 | 1.23 | 58.2% |
| 13 | Child | 130 | 5.603 / 9.503 | 0.730 | 1.23 | 59.3% |

At 13 panes the mean CPU per enumeration was 5.502 ms in the parent
and 5.615 ms in the child. Together the enumeration used 1.445 CPU
seconds, about 3.2% of one core across the window. Each process read a
PID set of roughly 800–850 entries. Of the 260 scan intervals, 217
overlapped a scan in the other process. Background work did not run
uniformly. Both processes finished an initial cluster of 26 and
then eight clusters of 13, driven by the quiet interval and work needed
to finish a refresh. Across the eight later clusters the first scans
began roughly 5.1–5.2 seconds apart. No parent or child observation
resubscription was recorded during either measurement. CPU percentages
use wall elapsed time or process CPU explicitly, and the latter baseline
has the 10 ms resolution of the platform process counter.

The deployed parent and child, identified by unchanged PID and process
start time, used 1.58 and 1.75 CPU seconds over a separate 45-second
sample. This is about 3.5% and 3.9% of one core, respectively, including
all Worker work. The deployed pane count, number of scans and work
attribution were outside that read-only sample.

## Why the reads happen

All 260 calls came from `verified_terminal_without_stopped_jobs`.
`foreground_conversation` checks ownership and the process generation,
verifies that the process is at the front of its terminal, and rejects
the proof if a same-terminal job is stopped. It uses a whole-machine PID
list for the latter test and checks the process identity again. This is
distinct from the subscription-start `recover_configs` search for an
existing ordinary Claude registration. The latter did not run during
either measured interval.

Herdr's quiet refresh rechecks current windows even when lifecycle
events are absent. `a740ab20b` picked five seconds using the snapshot
experiment above, with a 20 ms p95 and 2 ms gross CPU threshold for the
measured endpoint. It did not measure today's stopped-job proof in the
managed Worker pair. The native-terminal 500 ms read and the managed
parent's 250 ms resubscription backoff are different code paths.

The parent keeps local evidence for Receipt intake and continuation
even across delivery-child replacement. The child uses its observations
for Server publication and delivery. Both need current evidence for
their own decisions. PID enumeration itself reads the same host table
in both roles. It does not establish the conversation or validate a
Receipt.

## Candidate and acceptance

Keep the existing event handling and five-second fallback. Make the
managed parent the owner of a coalesced PID read and pass its raw PID set
to the child for checks admitted before that read starts. Use the
existing private parent-child link and enable sharing only after the
child opts in, so older parent-child combinations continue reading
locally. Coalesce immediately available requests, with no batching
timer or reuse of an already collected set. Keep generation and TTY
checks, stopped-job checks, and final conversation validation at each
original decision point. On unavailable or late shared evidence, use
the existing local scan within the original observation budget.
This also keeps the parent's independent read available when its
delivery child is absent. Estimated product change is 80–115 lines
for read ownership, the private handoff, and wiring and fallback.

Measure both 45-second cohorts and preserve full enumeration counts.
Compare appearance and closure with lifecycle events and with a
status-only change, plus Receipt intake while the child is absent.
Require unchanged deadlines and no latency increase beyond A/A
variation before adopting. Count the fraction of simultaneous
requests that actually share an enumeration. The observed overlap
does not establish that every overlapping scan can be merged. No
candidate or appearance/closure timing was tested in this diagnosis.

## Originals

The private archive retains the phase marks, cumulative CPU snapshots,
load, build and scene results, and the temporary measurement source.
The zero-pane trace SHA-256 is
`f6383bb4acd0bbadc4eccc6a7c929c3ed9b675c4c2a2bb5f44c5d281d6945b08`.
The 13-pane trace SHA-256 is
`dc90c0c7684f556b5842cfb76a5a979726a3ff3a89187e31d649d356934e5fb8`.
