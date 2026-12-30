+++
[[trials]]
date = "2026-12-28"
topic = "worker"
trial_kind = "latency"
title = "Trace Message start evidence through a held Codex turn"
status = "Adopted"
reason = "Two notices sent about 34 seconds into a 61-second held turn fell to zero in both runs, and the second Message still reached the same turn within 76 ms."
anchor = "held-turn"

[[trials]]
date = "2026-12-28"
topic = "worker"
trial_kind = "latency"
title = "Hold a Codex history reply after an interrupted turn"
status = "On hold"
reason = "The next Message in the same window waited 30.08 seconds in one run while its Task arrived in 0.24 seconds. The earlier build was not compared."
revisit_when = "Repeat the interrupted-turn fixture on both builds, with five runs each, before changing the 30-second history budget."
anchor = "interrupted-turn"

[[trials]]
date = "2026-12-28"
topic = "worker"
trial_kind = "latency"
title = "Fan out Messages through one Worker"
status = "On hold"
reason = "All 84 Messages across 18 runs reached their window once on both builds, so concurrent sends did not explain the early notices."
revisit_when = "Repeat the two-, four- and eight-recipient matrix if a responsive window reports an unconfirmed Message."
anchor = "fan-out"

[[trials]]
date = "2026-12-29"
topic = "worker"
trial_kind = "latency"
title = "Measure a pending Task after a Worker replacement"
status = "On hold"
reason = "All six Tasks arrived once. Three took 60.64–60.75 seconds because their earlier recovery check had found no observation, which follows the current recovery schedule."
revisit_when = "Repeat the three matched pairs if the recovery check interval changes."
anchor = "worker-replacement"
+++

# Message and Task timing in busy Codex windows

## Preregistration

Find out why a sender could be told that a recorded Message was unconfirmed
when its recipient later received it. Compare installed revision `2a69f579c`
with later builds, keep every failed attempt, and send each body once. Record
when the body, its start Receipt, and the sender's notice first appear.

## Conditions

- Targets are `e6013402c:apps/worker/src/connection/direct.rs:379` and
  `e6013402c:apps/worker/src/delivery.rs:3863`.
- Runs used isolated Apple Silicon macOS homes, fresh SQLite Ledgers, and real
  Server, Worker, and CLI builds. Host load was not controlled. No A/A
  comparison was run.
- The held-turn and fan-out runs used substitute agents. The Worker
  replacement used Codex 0.180.0 with a local model.

## Results

<a id="held-turn"></a>

### Held turn

Each build ran twice. A Codex turn was held for at least 61 seconds while two
Messages and one Task were sent. Bodies were polled every 200 ms.

| Observation | `2a69f579c` | `e6013402c` |
| --- | ---: | ---: |
| Second Message reaches the active turn | 70–73 ms | 75–76 ms |
| Task body after the turn is released | 96–119 ms | 97–101 ms |
| Undelivered notices during the hold | 2 per run, at about 34 s | 0 per run |
| Bodies and start Receipts at the end | One each | One each |

A real Codex window with a held local-model response showed the same early
notice on `2a69f579c`, 36.5 seconds after the send. The body appeared at 60.7
seconds. The Receipt relay change `f7f32ff57` alone still gave a notice at
35.2 seconds. Two earlier controls yielded before the intended hold, and one
managed attempt exited 1 before sending. They do not count as reproductions.

<a id="interrupted-turn"></a>

### Interrupted turn

One run on `e6013402c` interrupted the turn and withheld the history reply.
The Worker closed that connection after about 30.00 seconds. The next Message
appeared 30.08 seconds after its send and the Task after 0.24 seconds. There
were no notices, and every body and Receipt appeared once. The original log
has SHA-256
`397a2122b85d5c94e6ed108cd0c15b27bea99ef2e1d8c1b2d827b0b5b0bbfc62`.

<a id="fan-out"></a>

### Fan-out

`2a69f579c` and `f7f32ff57` each ran three times with two, four, and eight
recipients. All 18 runs exited 0. Each build delivered 42 Messages once, with
one start Receipt and no unknown outcome. The recipients were responsive
substitute windows, so this result does not cover busy Codex windows.

<a id="worker-replacement"></a>

### Worker replacement

Each pair left a Task pending on `2a69f579c`, replaced the Worker and CLI with
`0928495f2`, and followed the Task for 180 seconds. Times start when the new
Worker connected.

| Pair | Task age at replacement | Window | Receipt | Body first seen |
| ---: | ---: | --- | ---: | ---: |
| 1 | 25 s | Child conversation | 60.55 s | 60.72 s |
| 1 | 25 s | `/side` | 3.12 s | At most 3.43 s |
| 2 | 45 s | Child conversation | 60.62 s | 60.64 s |
| 2 | 45 s | `/side` | 1.16 s | At most 3.57 s |
| 3 | 25 s | Child conversation | 60.59 s | 60.75 s |
| 3 | 25 s | `/side` | 3.11 s | At most 3.32 s |

The child-conversation Tasks already had a completed check that found no
observation, so the next check was due about 60 seconds later. Every Task kept
its original ID and appeared once.

## Decision

Keep the pending state while the original turn is confirmed to be running.
Leave the history budget and the recovery interval unchanged for v0.0.3. The
interrupted-turn delay affects one window and ends without a duplicate.

The originals contain local paths and conversation records. Maintainers hold
the fan-out diagnosis
(`f9cb49af8e4b339ef4f297be7dc23a1d94c3da1ee2a07e30927806e73fd32323`)
and the replacement result
(`5d8265d0b49812e9a7c4d330dd2a1a63e49f4706b69a17556628247a40e1060a`)
under these SHA-256 values. Delays depend on the agent and host.

## Revisit conditions

Use the fixture and counts named for each trial. Preserve the check for one
body and one start Receipt per Message or Task.
