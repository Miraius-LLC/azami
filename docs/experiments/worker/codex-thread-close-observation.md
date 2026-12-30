+++
date = "2026-12-31"
topic = "worker"
trial_kind = "latency"
title = "Advance Codex observation when a loaded thread closes"
status = "On hold"
experiment = "Compare the unchanged dedicated App Server observer with the same observer reacting to a verified peer's close notification."
reason = "A real App Server emitted thread/closed and the focused guards passed. The quiet comparison awaits the scheduled measurement."
revisit_when = "Compare the two builds with the same isolated resume operation and a quiet adjacent slot."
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

## Decision

Use the close notification as a trigger for the existing read-only
inventory check. The quiet comparison and the 500 ms target remain
to be measured. No timing improvement or machine independence is
inferred from the stand-in.

## Revisit conditions

Compare `3922c4137`, the integrated baseline at `147ae6eb5` with the
record-only correction, and `1a0f29e7e` in the scheduled quiet window.
Use the same local model, notification and input probes, and record
load and companion-slot occupancy before and after each sample.
