+++
date = "2026-12-29"
topic = "herdr"
trial_kind = "latency"
title = "Rotate dedicated Codex observation after the shared deadline"
status = "Adopted"
reason = "A single retry for shared-deadline cutoffs lets both windows advance with 100 ms remaining. Cumulative coverage held across all six cells. In the 2 s mixed trial, readiness returned after one missed sweep."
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
contains the six cumulative counts for each revision and fixture, including
both follow-ups. SHA-256
`6115de4df4642ffb0a6b3b79590e15df924f3101113d554dcc0ef079a738b35e`.
The source fixture is retained in the Herdr observation tests. Its
directory and scripted host are dropped at the end of every scenario.

### Partial-budget follow-up (2026-12-29)

Compare `ec49fe1dd`, which resumes at wholly unstarted probes, against
resuming at the first probe with less than 150 ms available. Reuse the six
fixture cells and cumulative metric above. Also test fourteen windows with
thirteen probes that exhaust 150 ms followed by a probe that needs 135 ms.
The tail starts in the roughly 50 ms left before the shared deadline.
Require that it qualify on the second refresh and that no matrix cell lose
cumulative coverage. Use the same isolated setup and paused clock with the
default unoptimized test profile for this follow-up.

`dedicated_refresh_retries_a_tail_probe_with_a_partial_budget` failed
on `ec49fe1dd`. The tail was ready in zero of four refreshes. With the
change it was ready on the second, third and fourth refreshes.

| Virtual replies | Windows | Cumulative coverage on each of six refreshes at `ec49fe1dd` | Cumulative coverage on each of six refreshes with the change |
|---|---:|---|---|
| 45 ms | 16 | 14, 15, 16, 16, 16, 16 | 14, 16, 16, 16, 16, 16 |
| 45 ms | 25 | 14, 24, 25, 25, 25, 25 | 14, 25, 25, 25, 25, 25 |
| 70 ms | 16 | 0, 0, 0, 0, 0, 0 | 0, 0, 0, 0, 0, 0 |
| 70 ms | 25 | 0, 0, 0, 0, 0, 0 | 0, 0, 0, 0, 0, 0 |
| Fourteen slow reads | 16 | 0, 2, 2, 2, 2, 2 | 0, 2, 2, 2, 2, 2 |
| Fourteen slow reads | 25 | 0, 11, 11, 11, 11, 11 | 0, 11, 11, 11, 11, 11 |

In the successful-tail control, a 15 ms probe qualified even with a
shortened budget. It stayed ready when revisited at the start of the next
refresh. All probes then had their full budget and the resume position
cleared. Fourteen 135 ms probes also all qualified with no saved position
in either of two refreshes. These are observation and scheduling checks
with simulated provider delays.

### Repeated short-budget follow-up (2026-12-29)

Compare the six cells above against `50dc53339`. Use a scripted qualifier
before the dedicated probes to leave approximately 100 ms of the original
2 s deadline. With two 60 ms probes, require each window to qualify in the
first two sweeps. When the first probe needs 210 ms, require the second
window to qualify by the third sweep after the first has had one retry.
Use the same paused clock and simulated provider as the previous trials.

| Probe durations | Ready per sweep at `50dc53339` | Ready per sweep with one retry |
|---|---|---|
| 60 ms, 60 ms | A, A, A, A | A, B, A, B |
| 210 ms, 60 ms | None, none, none | None, none, B |
| 60 ms, 60 ms, zero shared time | — | None, none, none, none |

Reserving the start of a sweep helps only when there is time to run a
probe. A window that completes inside its shorter budget stays ready and
does not reserve the next sweep. The 15 ms tail control stays ready in
both sweeps and no longer reserves a start after its first sweep.

The cumulative counts in all six matrix cells matched `50dc53339`. The
separate 16-sweep mixed check tracked readiness on each sweep for the
two fast windows behind fourteen slow ones, with the full 2,000 ms
available at the start of each dedicated sweep.

| Sweep | Fast windows ready at `50dc53339` | Fast windows ready with one retry | Saved start for the next sweep with one retry |
|---:|---|---|---|
| 1 | None | None | p14 |
| 2 | p15, p16 | p15, p16 | p13 |
| 3 | p15, p16 | p15, p16 | p12 |
| 4 | p15, p16 | p15, p16 | p11 |
| 5 | p15, p16 | p15, p16 | p10 |
| 6 | p15, p16 | p15, p16 | p09 |
| 7 | p15, p16 | p15, p16 | p08 |
| 8 | p15, p16 | p15, p16 | p07 |
| 9 | p15, p16 | p15, p16 | p06 |
| 10 | p15, p16 | p15, p16 | p05 |
| 11 | p15, p16 | p15, p16 | p04 |
| 12 | p15, p16 | p15, p16 | p03 |
| 13 | p15, p16 | p15, p16 | p02 |
| 14 | p15, p16 | p15, p16 | p01 |
| 15 | p15, p16 | None | p14 |
| 16 | p15, p16 | p15, p16 | p13 |

On sweep 14, the fast windows finished within their available time. The
first slow window was at the end of that sweep and was cut off. It started
sweep 15, and the shared budget expired before either fast window. Both
returned on sweep 16. In this 2,000 ms fixture, each fast window qualifies
on sweep 2 and misses at most one consecutive sweep thereafter.

Review identified a counterexample to that readiness bound. With the same
fourteen 210 ms probes and two 15 ms probes and only 1,000 ms left at the
start of every dedicated sweep, the fast windows can miss two consecutive
sweeps. Each of those sweeps runs out of time before it reaches them.

## Decision

Adopt one retry for the first eligible window cut off by the shared
deadline, including probes that never started. When the starting window
is cut off again, choose another window for the next retry.
Completed probes leave no marker. Without a candidate, start at the first
ID. If the saved ID was removed, use the next surviving ID, wrapping at
the end. The rules for applying evidence and validating duplicate and
moved conversations stay as before. The number of RPCs per probe stays
the same. The number reached per sweep depends on order and reply times.

For a fixed set of eligible windows, the rotation gives each window a
turn when the shared budget permits probe attempts. Qualification also
requires enough time to finish the conversation check on that turn.
For example, suppose windows A, B, and C each need 60 ms, and each sweep
has 100 ms available except when B starts, when only 20 ms remain.
Starting at A lets A finish and leaves 40 ms for B, so B is cut off and
starts the next sweep. B is cut off again after 20 ms, so C starts the
next sweep. C finishes and leaves 40 ms for A. The sequence then returns
to A. B gets a turn in each cycle and never qualifies in this example.

Accept the single-sweep readiness loss in the 2,000 ms mixed check. The
earlier rule could keep fast windows continuously ready by saving a probe that
had already completed. The same rule could keep the first window fixed
and indefinitely exclude the later window under a repeated short budget.
The observed trade-off is one missed sweep for the two fast windows
with recovery on the following sweep.

## Revisit conditions

Repeat the matched virtual fixture if observation budgets or provider
discovery change. If real observations continue to time out per window,
measure the provider response stages rather than expanding the claim
for scheduling fairness.
