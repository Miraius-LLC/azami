+++
[[trials]]
date = "2026-12-31"
topic = "server"
trial_kind = "latency"
title = "Exercise Task recovery and cancellation for ten minutes"
status = "Adopted"
reason = "The final candidate completed both ten-minute runs without a late, missing, or duplicate Task offer."
revisit_when = "Repeat the same ten-minute sequence if delivery resumes late after an observation returns."
+++

# Task recovery and cancellation soak

## Preregistration

Exercise the merged Server revision `8bf203360` with a disposable SQLite
Ledger. Seed 4,762 completed Task registrations on the same Node. Start
one Team with a coordinator and eleven Members in twelve observed
windows. Every five seconds, remove the observations for four recipients
and issue four Tasks from the same coordinator without a pause between
commands. Restore the observations after a 100 ms gap. In alternating
bursts, cancel the first Task before restoration. Cancel the remaining
Tasks individually after the Worker substitute records their handoffs.
When the previous burst takes more than five seconds, finish observing
it before starting another. The fixed wall-clock budget therefore
yields different numbers of bursts when delivery stalls.

Measure wall time from the start of each create call to its work offer,
and from the matching observation returning to that offer. On receipt,
the Worker substitute checks the assignment ID, body, pane and
conversation before recording one pane handoff Receipt. Earlier-cancelled
Tasks must have zero offers and zero Receipts. Every other Task must have
one offer and one Receipt. Count cancelled Tasks in the Ledger. Report
the sample count, p50, p95, p99, max, and samples at or above one second.
The timings cover the Server subscription and substitute handoff on the
local development host.

## Conditions

The fixture drives the Server command, observation, recovery, cancellation
and subscription paths with a single Worker generation. It uses a
disposable Ledger and the locked Rust debug test profile.
The timed interval begins after seeding and seating. The
[Server fixture](../../../apps/server/src/workers/team_directory_tests/delivery_soak.rs)
uses the real Ledger and Server delivery subscription. Its Worker
substitute verifies offers and writes Receipts. The measurement ends at
the offer received by the substitute and does not cover a terminal or
agent processing the body. The post-merge exercise retains incomplete and
failed runs alongside the ten-minute diagnostics.

```sh
cargo test --locked -p azami-server --lib observation_gap_cancellation_soak \
  -- --ignored --nocapture
```

With a disposable PostgreSQL 19 instance, set the test fixture's
`AZAMI_TEST_POSTGRES_ADMIN_URL` and `AZAMI_TEST_POSTGRES_DISPOSABLE=1`,
and select `postgres_observation_gap_cancellation_600s` in the same command.

Set `AZAMI_RECOVERY_SOAK_SECONDS=10` for the fixture preflight. Leave it
unset for the ten-minute run.

The first attempt stopped if a Task was absent for five seconds after
observation returned. In the follow-up, record pending Tasks and the
recovery page count at five seconds. Keep renewing the same connection
and observing it until the delivery arrives or the ten-minute interval
ends. Keep the original deadline miss in the results.

## Results

The ten-second preflight completed two bursts with seven offers and
seven Receipts. One Task was cancelled before observation returned.

The first ten-minute attempt stopped in burst 15. The first surviving
Task arrived 3.243 ms after observation returned and two others had no
offer by the five-second checkpoint. The early cancellation had no
offer. Later delivery of the two pending Tasks was unobserved in this
attempt.

The diagnostic run completed 600.044 seconds, 30 bursts, and 120
cancellations. It recorded one matching offer and Receipt for each of
105 Tasks and zero offers for the 15 earlier cancellations. Seven Tasks
missed the five-second checkpoint and later arrived on the same
subscription. There were no missing or duplicate offers at completion.

| Time to offer | Count | p50 (s) | p95 (s) | p99 (s) | Max (s) | At least 1 s |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| From creation | 105 | 0.273529 | 92.301411 | 101.252561 | 125.292812 | 7 |
| From restored observation | 105 | 0.159874 | 92.189740 | 101.144149 | 125.186922 | 7 |

At the first miss, the Server skipped two candidates while they waited
for earlier work. The scan discarded both restored positions. The
positions were no longer subject to ordering at the checkpoint, but
the two offers only arrived after the ordinary cursor reached their
registrations, at 94.081 and 94.207 seconds after restoration.

Keeping the skipped positions removed the history walk for those
Tasks. A separate delay still appeared when a needed cancellation was
behind completed cancellation pages. The five-second checkpoint
recorded its still-pending notice while the Worker generation remained
live.

## Decision

At `0d06fcf3c`, SQLite completed 600.098 seconds. It issued 192 Tasks,
cancelled 24 before restoration, and recorded 165 offers and Receipts.
Three Tasks still lacked an offer at the end of the interval. There were
no duplicate offers. The five-second checkpoint caught 97 distinct
Tasks, and the longest observed time from restoration was 23.915978
seconds. In PostgreSQL 19 the fixed-clock checks passed, including both
4,762-registration layouts. Its intermediate soak was stopped after
observing the cancellation delay, so it does not count as a completed
600-second run.

The ordinary cancellation scan still restarts at the beginning after
each notice. The next candidate instead sends the specific earlier
notice found in the recovery scan through the existing reservation and
publication path. The writer verifies that the dependent Task still
waits at the same destination and that the notice still precedes it.
The candidate also retains observation positions when read-only
checks time out and wakes ordered recovery when ordinary stream
publication releases a window.

At `9f7bca484`, SQLite completed 600.143 seconds with 120 bursts.
Of 480 Tasks, 60 were cancelled before restoration and the remaining
420 each had one offer and one Receipt. No Task exceeded the
five-second checkpoint. From restored observation, the p50, p95,
p99, and maximum were 0.262948, 0.781590, 0.974899, and 1.597255 seconds.
The first PostgreSQL 19 run at that revision recorded 84 timely offers
before the subscription ended with a recovery error during burst 25.
That interrupted run did not pass the checkpoint for a completed soak.

At `96dbab91c`, SQLite and PostgreSQL 19 completed 600.142 and
600.117 seconds respectively on a shared Apple M1 Max development host
with macOS 27.3 and Rust 1.101.0. Each run issued 480 Tasks in 120 bursts.
The 60 earlier cancellations each had zero offers. The remaining 420
Tasks each had one matching offer and one Receipt. Each run had zero
offers past five seconds, zero missing offers, and zero duplicates.

| Ledger | Origin of timing | Samples | p50 (s) | p95 (s) | p99 (s) | Max (s) |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| SQLite | Creation | 420 | 0.361291 | 0.800189 | 0.997591 | 1.145144 |
| SQLite | Restored observation | 420 | 0.251410 | 0.693137 | 0.889099 | 1.036690 |
| PostgreSQL 19 | Creation | 420 | 0.411413 | 0.850266 | 1.037760 | 1.087250 |
| PostgreSQL 19 | Restored observation | 420 | 0.276939 | 0.735754 | 0.920429 | 0.967004 |

The previous PostgreSQL subscription error did not recur in the
diagnostic run or the final run. Its cause remains unconfirmed.
The fixed-clock controls restored all four Tasks at virtual time zero
with four recovery page reads in both registration layouts on both
Ledgers. Three idle scans still used three page reads.

Retain the targeted publication and recovery changes. These are
descriptive measurements from one final run per Ledger under shared
load.

The [first attempt](fixtures/observation-recovery-soak/first-attempt.tsv)
and the [diagnostic baseline](fixtures/observation-recovery-soak/baseline.tsv)
contain the earlier synthetic samples. The final journals preserve the
original event rows and microsecond timing values.

| Final sample journal | Journal SHA-256 | Full log SHA-256 |
| --- | --- | --- |
| [SQLite](fixtures/observation-recovery-soak/final-sqlite.tsv) | `bf772d141c528a8ffa601c92128ae882a4236c447d38c9ea26765a0c281000a4` | `1436f3b4b4d71568e25da2b89637fde63fc995ad6cc2f2715c56b955339bb4f5` |
| [PostgreSQL 19](fixtures/observation-recovery-soak/final-pg19.tsv) | `ec43917750dfc5ee8943bb8d368c38662ea32963ebf4c83f47fbb5ff06775be3` | `8124b0c14ae293e566d81bef2bc43e7427b5c2518ca7e406fc1ea6484dddf9d7` |

The full logs contain local paths. Authorized readers can obtain
them from the project maintainers.

## Revisit conditions

Repeat the same duration, burst, observation and cancellation sequence
if delivery resumes late after a known observation returns. Compare the
counts and latency distributions before assigning a delay to recovery.
