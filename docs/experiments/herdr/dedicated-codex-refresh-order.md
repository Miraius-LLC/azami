+++
date = "2026-12-29"
topic = "herdr"
trial_kind = "latency"
title = "Rotate dedicated Codex observation after the shared deadline"
status = "Adopted"
reason = "Both 45 ms cohorts reached full coverage in three virtual refreshes. Fast windows behind fourteen slow peers qualified on the second refresh."
revisit_when = "Repeat the matched sweep if the per-window or shared observation deadlines change."
+++

# Rotate dedicated Codex observation after the shared deadline

## Preregistration

Use the actual `Updates::refresh` on revision `4ac848797` and a candidate
with a stored resume position. Keep the serial order within each circular
pass, the 150 ms window deadline and the shared 2 s deadline. Count distinct
windows with fresh, non-continuity-only evidence over six consecutive
refreshes. Test 16 and 25 windows using a paused Tokio clock, a disposable
Unix socket with scripted Herdr snapshots, and fixed window and session
identities. The probe fixture models three 45 ms replies (135 ms total),
three 70 ms replies (210 ms total), or 200 ms for the last reply alone in
the first fourteen windows (210 ms total). The remaining windows in the
mixed case model three 5 ms replies. No wall-clock latency or production
qualification rate is inferred from virtual time.

Compare the same fixture and six-sweep sequence on both revisions. One
deterministic sequence is sampled per size, delay and revision. A successful
candidate should reach fast windows that were previously starved. A uniformly
slow control should still respect the per-window deadline. Pending and
in-flight delivery behavior is checked separately.

## Conditions

Two builds in the same isolated Cargo target on bare-metal Apple Silicon
macOS 27.3, using Rust 1.101.0 and an unoptimized test profile with debug
information disabled. The baseline and candidate use the same scripted
foreground endpoints and six-sweep fixture. Compile and test runs share one
admission slot. CPU or network variation does not calibrate the artificial
reply delays. The model uses a fresh subscriptions cache for each matrix
cell, without real Codex subprocesses.

The test runner command for the matrix is
`cargo test --offline --locked -p azami-plugin-herdr --lib count_dedicated_refreshes_to_cover_windows -- --nocapture`.
The number of virtual sweeps and the reply delays are fixed. There is no
wall-clock before/after timing comparison.

## Results

| Virtual replies | Windows | Baseline coverage after six | Candidate cumulative coverage after each sweep | First full sweep |
|---|---:|---:|---|---:|
| 45 ms | 16 | 14 | 14, 15, 16, 16, 16, 16 | 3 |
| 45 ms | 25 | 14 | 14, 24, 25, 25, 25, 25 | 3 |
| 70 ms | 16 | 0 | 0, 0, 0, 0, 0, 0 | — |
| 70 ms | 25 | 0 | 0, 0, 0, 0, 0, 0 | — |
| Fourteen slow reads | 16 | 0 | 0, 2, 2, 2, 2, 2 | — |
| Fourteen slow reads | 25 | 0 | 0, 11, 11, 11, 11, 11 | — |

The baseline missed both fast windows during its four-sweep regression
sequence. In the candidate regression,
`dedicated_refresh_recovers_an_unstarted_window_next_sweep`, both fast
windows qualify on the second sweep and fall back to continuity-only
observations on the third; both qualify again on the fourth.
`dedicated_refresh_resumes_after_a_removed_cursor_window` removes the saved
pane and confirms that the next surviving ID becomes the starting position.

The SQLite integration test
`a_returned_codex_observation_reopens_a_deferred_task_without_waiting_for_the_timer`
asserts one fenced offer with the original Task body and one durable
successor, without advancing the retry timer. It accepts the original
native input, reports the same conversation as continuity-only before
its Receipt, accepts the Receipt and its replay as a single durable
handoff, and checks that returning readiness does not offer the completed
input again. This exercises Server admission and Receipt behavior rather
than submitting text to a live Codex terminal. A new native input can
still defer while observation is continuity-only. The direct Message
start path accepts evidence for the original authenticated Node and
offered session independently of a fresh window observation.

The [coverage output](fixtures/dedicated-codex-refresh-order/coverage.csv)
contains the six cumulative counts for each revision and fixture. SHA-256
`63e7a6f95bca03fa80e2c33fd49f6f22318c0e23f92db2149d0d08e6b26af5ba`.
The source fixture is retained in the Herdr observation tests. Its
directory and scripted host are dropped at the end of every scenario.

## Decision

Adopt a resume position for the background multi-window sweep. A window
gets the same eligibility checks and per-probe budget. The next sweep
begins with the first eligible window left unstarted at the shared
deadline. If that ID was removed, the next surviving ID is used, wrapping
at the end. Ready evidence, continuity-only behavior and the rules for
duplicate and moved conversations stay as before. The fix reallocates
the same budget between windows. The number of RPCs within a probe remains
the same, while total probes reached in a particular sweep can vary with
its order and reply times.

## Revisit conditions

Repeat the matched virtual fixture if observation budgets or provider
discovery change. If real observations continue to time out per window,
measure the provider response stages rather than expanding the claim
for scheduling fairness.
