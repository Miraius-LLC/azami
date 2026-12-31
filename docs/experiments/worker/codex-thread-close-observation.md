+++
date = "2026-12-31"
topic = "worker"
trial_kind = "latency"
title = "Advance Codex observation when a loaded thread closes"
status = "Adopted"
experiment = "Compare the unchanged dedicated App Server observer with the same observer reacting to a verified peer's close notification."
reason = "In one quiet run per build, the close-triggered probe observed the restored conversation 1 ms after it became the sole eligible thread, with one exact delivery."
+++

# Codex observation after a loaded thread closes

## Preregistration

On `549c7a4c9`, capture the notification from a real Codex App Server
without subscribing to any conversation. Resume the original seat from
another loaded conversation. Queue a single short Message before the
return. The model responds locally. A notification can wake the
existing read-only inventory probe. Keep the same window and process
checks, require a single eligible root before publication, and verify
one exact input in the original conversation.

Compare the original and candidate using the same fixture and probes.
Measure from the first poll seeing the sole eligible root to the Worker
report for that root, with a 500 ms target. Also record the close
notification as an independent timing reference. Take start and end load
and companion slot occupancy. The number of samples supports an
observation in this environment. Retain failed and incomparable runs.

## Conditions

Use Codex 0.180.0, Herdr 0.9.5, arm64 macOS 27.3, a private Worker and
Server, an isolated SQLite Ledger, and a loopback model. Production
entry points are `apps/worker/src/delivery.rs` and
`plugins/herdr/src/observation.rs`. The experimental trace emits
notification names, thread roles, and times only.

## Results

In one instrumented run on `549c7a4c9`, two roots were observed 406 ms
after returning to the original conversation. The alternate thread
reported `notLoaded` and `thread/closed` at 2,172 ms. The inventory first
showed only the original root at 2,288 ms. The matching Worker
observation was sent at 5,376 ms. The original log is
`notifications-baseline.log` (SHA-256 `13715c1f3cfeb2e05d28eca60a5e644c828b30b73092280ad5b90a8b955591d0`).

The fixture was able to observe the close without subscribing to
either thread. This notification sample was collected under shared
load and is outside the quiet build comparison.

The stand-in reproduced the missing watch. With `1a0f29e7e`, it
verified recovery when the alternate root closes and withheld
qualification after an unrelated close left both roots loaded. The
existing multi-root and different-window or different-process
input guards also passed on the same candidate.

### Quiet comparison on December 31, 2026

The debug builds ran serially on an Apple M1 Max under the shared check
runner with the companion slot idle. One-minute load ranged from 4.83 to
8.32 at the sample boundaries. The three builds used the same local model,
one pending Message, and the same return to the original conversation
with the real Codex CLI. Timing instrumentation was applied to the
builds. The observation trigger under test is in
`apps/worker/src/delivery.rs:3359`.

| Development build | Display to exact Message (ms) | First sole eligible thread to Worker observation (ms) | Total copies / original copies |
| --- | ---: | ---: | ---: |
| Before the fixes, `3922c4137` | 60,878 | 630 | 1 / 1 |
| Intermediate, `147ae6eb5` | 5,262 | 3,030 | 1 / 1 |
| With close-triggered observation, `1a0f29e7e` | 2,194 | 1 | 1 / 1 |

Each row is one run. The first build delivered the body but failed
the fixture's ten-second limit and exited 1. Both later builds exited 0.
The first interval starts when the restored conversation is displayed.
The second interval starts at the first inventory poll showing just one
eligible thread. It describes the observation path separately from
the roughly two seconds before the alternate thread closed.

The restricted original logs are identified by SHA-256. Authorized
readers can request access from the maintainers using this record and
the log checksum.

| Artifact | SHA-256 |
| --- | --- |
| quiet-i83-old.log | `19473009de2a3ae97e3c55ad598c717aa17f8ef33e11658063ba30706e18730a` |
| quiet-i83-head.log | `16df7f5106023c9b56a6bf814c3476ce5d826845befb8995437309de5820c240` |
| quiet-i83-candidate.log | `04b3adc3592c270b1191f677d1bf394a8d763189820f70923f44ee3469931915` |

## Decision

Adopt the close notification as a trigger for the verified read-only
inventory check. The quiet candidate met the 500 ms observation target
in this fixture and delivered one exact body to the original conversation.
There was no same-build timing control. The 60.878 s to 2.194 s change
describes one run per development build across multiple fixes. Repeat
alternating pairs to estimate ordinary variation or machine dependence.

## Revisit conditions

Repeat the isolated resume operation with the same model, probes, and
resource conditions. Require a sole eligible root and exactly one input
to the original conversation in each run. Keep the 500 ms observation
target and the display-to-body timing separate.
