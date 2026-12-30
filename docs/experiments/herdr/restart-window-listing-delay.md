+++
date = "2026-12-28"
topic = "herdr"
trial_kind = "latency"
title = "Time restored windows returning to the public list"
status = "On hold"
reason = "Three traced restarts listed every window about 12 seconds after Herdr restarted. The stage that used the time is unmeasured, and the delay also occurs on the earlier build."
revisit_when = "Repeat one failing round of the six-window SQLite fixture with 100 ms samples and timestamps at the Worker projection, the coordinator's placement, and Prepare."
+++

# Window listing after a Herdr restart

## Preregistration

Run the same Herdr restart scene on `2a69f579c` and `e6013402c`, ten times each
in alternating order, without retries. Each run restarts Herdr three times. It passes when `azami pane list`
shows every restored window within eight seconds. A follow-up keeps reading for
60 seconds after a failure.

## Conditions

The entry point is `azami pane list`, whose Server read starts at
`e6013402c:apps/server/src/workers/formation_entry/prepare.rs:146`. Runs used
one Apple Silicon macOS host, six windows, a fresh SQLite Ledger, Herdr 0.9.5,
and substitute agents. One test binary served both builds. Background load was
uncontrolled. The alternating runs had no A/A arm.

## Results

| Build | Passed within eight seconds |
| --- | ---: |
| `2a69f579c` | 0 of 10 |
| `e6013402c` | 5 of 10 |

In all 15 failures Herdr restored the missing window's shell 433–758 ms after
the restart began. The Worker's local lookup found the same conversation on
its first read after the deadline and kept it for 60 seconds.

The follow-up traced three failures on `e6013402c`. The public list first
included the window 3.044–3.062 seconds after the deadline, or 12.02–12.08
seconds after the restart began, and kept it for the rest of the 60 seconds.
The samples were about one second apart. Until then the Server had refused the
coordinator's lookup as unseated, so the CLI fell back to a list that omits
occupied windows. The first Ledger placement and projection times were not
recorded.

Maintainers hold the outcome table (SHA-256
`6734899a3387dfd3131a9005006c4d8bb9691c292e950a5f2f5cafc5b142820e`) and the
follow-up timings (SHA-256
`aeb1ca176e871c3436adb4884ccc220a9a15b76f4c3a81082b72c3981e07e986`).

## Decision

Keep the product unchanged on this evidence. The later build passed more often
and the symptom predates it. The runs cannot name the slow stage. Machine
dependence is undetermined.

## Revisit conditions

Keep the eight-second limit and the six-window fixture. Add the timestamps
named above before choosing a repair.
