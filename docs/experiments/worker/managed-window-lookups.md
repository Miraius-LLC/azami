+++
date = "2026-12-27"
topic = "worker"
trial_kind = "latency"
title = "Wait for managed Worker window lookup capacity"
status = "Adopted"
experiment = "Check request outcomes under a burst of twelve seated CLI reads and compare single-command latency."
result = "The first and final comparisons reduced concurrent refusals from 71 and 74 of 240 to zero. Neither comparison showed a single-command slowdown."
reason = "One deadline-bounded admission queue eliminated both reproduced silent drops without a measured single-command regression on the test host."
+++

# Managed Worker window lookup capacity

## Method

The CLI entry was `azami --lang en --json member show` from one seated
window. The Worker entry was the target lookup dispatcher in
`apps/azami/src/managed_worker.rs:1656`. The baseline was `7a06bead9`
and the candidate was `493eb62cc`. Both were debug builds.

On one macOS arm64 desktop (18 logical CPUs, no VM), each revision used
a fresh sandboxed Server, SQLite ledger, Worker, HOME, and Herdr 0.9.5
session with a substitute Claude Code window. The fixture directly
launched the managed supervisor and delivery child. Both builds used
the same fixture-only bypass of launchd startup logging and job
verification. The managed local socket, admission and child request
path were the actual product code. The fixture checked for the managed
child socket before issuing the reads. The CPU usage range was not
measured. The baseline and candidate 1-, 5-, and 15-minute loads were
24.31 / 27.00 / 25.80 and 23.47 / 26.72 / 25.71. Build jobs were capped
at two. The collection arms ran sequentially in one shared check slot.

Warm up with three single reads, then time 20 single reads, 20 rounds
of 12 reads from the same seat, and another 20 single reads. The E2E
peer runs the public CLI processes and returns all exit codes. Time
each request or batch from submission to collection of its output.
Use only successful reads and fully successful batches for timing
summaries. The two serial blocks show within-arm variation. Check
that the candidate returns replies for all 240 concurrent calls and
that single-read timing stays near the baseline blocks.

## Results

| Revision | First 20 single reads p50 / p95 (ms) | Last 20 single reads p50 / p95 (ms) | Concurrent exit 0 | Concurrent exit 8 | Fully successful batches | Batch p50 / p95 (ms) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Baseline | 31.517 / 32.872 | 31.355 / 32.289 | 169 / 240 | 71 / 240 | 0 / 20 | Not measured |
| Candidate | 31.841 / 32.986 | 30.590 / 31.753 | 240 / 240 | 0 / 240 | 20 / 20 | 49.315 / 143.975 |

All 40 timed single reads per revision exited 0. The baseline refusals
all reported `client_unavailable` at `local_observation`. Collection
completed with exit 0 for both arms. These are local debug-build
measurements with a substitute provider. Release latency and the
underlying refusal rate on other machines were not measured.

Before collection, the unmodified managed launcher stopped at its
launchd check. Two direct-launch fixture setups stopped before the
first sample because the role selection was missing or named the
provider incorrectly. Each setup exited 1 in both arms and contributed
zero timings or CLI outcomes.

## Expiry follow-up

The final candidate (`e942501bf`) releases capacity at the caller's
deadline even when the child has yet to reply. The expiry regression
holds a forwarded request open and checks that expiry releases its
slot, as well as checking expiry before forwarding. Repeat the same
method once against the same baseline, with no change to the fixture.
The 1-, 5-, and 15-minute loads were 28.45 / 27.88 / 26.44 for the baseline
and 26.88 / 27.56 / 26.34 for the final candidate.

| Revision | First 20 single reads p50 / p95 (ms) | Last 20 single reads p50 / p95 (ms) | Concurrent exit 0 | Concurrent exit 8 | Fully successful batches | Batch p50 / p95 (ms) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Baseline | 37.066 / 41.319 | 36.465 / 39.630 | 166 / 240 | 74 / 240 | 0 / 20 | Not measured |
| Final candidate | 33.142 / 36.137 | 34.219 / 38.212 | 240 / 240 | 0 / 240 | 20 / 20 | 57.066 / 156.908 |

All serial reads exited 0 and both collection arms exited 0. All 74
baseline refusals were `client_unavailable` at `local_observation`.
The higher host load makes the separate collection arms unsuitable
for claiming a speedup. The observed single-read medians did not
increase in either comparison.

## Decision

Adopt one deadline-bounded admission point for managed target lookups.
The controlled tests held eight replies or occupied the old seat
request channel. They reproduced the lost response before the change.
The corrected path resolved the waiting lookup and processed seat
continuation and reconnect before releasing the held replies. The
benchmark confirmed that the additional wait does not affect single
requests at the resolution visible on this host.

Revisit with the same seated entry point and separate serial blocks
if refusals recur or if single-read medians shift outside the
within-run variation on a quiet host.

## Originals

- [Per-call and per-batch measurements](managed-window-lookups.jsonl)
  SHA-256 `40c2a7b58a29e2395f6a53da432f36e0f10fbdd4514a5cc59d3d33f3c45afa3e`.
- SHA-256 of the direct-launch baseline binary
  `c1228faf9e71a8d43f2f798dee61f53f6cdb10fadc5ee5c1f8575a7c2407b78a`.
- SHA-256 of the direct-launch candidate binary
  `773edc3c8a012b272b36272d629344d71252ebabeefe340d1c09933bccf875a1`.
- [Expiry follow-up measurements](managed-window-lookups-final.jsonl)
  SHA-256 `e8043b26daee0ccbb9da79b90880933458a816cb41ac34b8716605506bdc94fa`.
- SHA-256 of the direct-launch final candidate binary
  `af207b3509b26c0fdf09f750aeb4eb44d76b725665cd0935a9872871e6b0981a`.
