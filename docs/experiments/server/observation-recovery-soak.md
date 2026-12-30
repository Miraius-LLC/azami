+++
[[trials]]
date = "2026-12-31"
topic = "server"
trial_kind = "latency"
title = "Exercise Task recovery and cancellation for ten minutes"
status = "Adopted"
reason = "The final candidate completed both ten-minute runs without a late, missing, or duplicate Task offer."
revisit_when = "Repeat the same ten-minute sequence if delivery resumes late after an observation returns."

[[trials]]
date = "2026-12-31"
topic = "server"
trial_kind = "latency"
title = "Recover first Task offers after a replacement subscription"
status = "On hold"
reason = "Both Ledgers recovered Tasks within five seconds in the forced disconnect, Worker replacement, and Server replacement checks. Integration review is pending."
anchor = "replacement-subscription"
revisit_when = "Repeat the forced disconnect on both Ledgers with 4,762 completed registrations. Require each eligible Task to be offered once within five seconds of its observation returning."

[[trials]]
date = "2026-12-31"
topic = "server"
trial_kind = "latency"
title = "Offer pending cancellations past settled history"
status = "On hold"
reason = "Both Ledgers offered two pending notices in order within 0.18 seconds past 480 settled registrations. The baseline missed five seconds on both Ledgers."
anchor = "settled-cancellation-history"
revisit_when = "Repeat the ten-minute cancellation soak with the bounded scan on both Ledgers."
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


<a id="replacement-subscription"></a>

## Replacement subscription

### Preregistration

Keep the same 4,762 completed registrations, 12 windows, and Task
bursts. Change the observation after the first cancellation reservation
commits, before it can be offered. The substitute reconnects with a new
generation, resubscribes, and reports a fresh Snapshot. Measure the first
cancellation offer and the time to each remaining Task offer. Require all
eligible Tasks to be offered once and within five seconds. Apply the
original five-second deadline across reconnects. Run a separate Worker replacement
and Server replacement with the same history size.

### Conditions

The recovery scan is `Storage::scan_delivery_recovery` in
`packages/storage/src/ledger.rs`. The Server calls it from
`DeliveryRecovery::next_offer` and uses the existing observation worklist
to check the hinted positions. The in-process substitute uses the actual
Server and Ledger paths and measures server-side offer timing. These are
descriptive measurements on an arm64 macOS 27.3
development host with an Apple M1 Max. The PostgreSQL 19 service runs in
a disposable VM with one virtual CPU and 2 GiB RAM. CPU load and A/A spread
were not measured. The locked Rust debug test fixture uses
`AZAMI_RECOVERY_SOAK_INJECT_DISCONNECT=1` for the forced close and
`AZAMI_RECOVERY_SOAK_SECONDS` to set each run's time budget.

### Results

The baseline is `73f3021ca3cd56d0140dc393d12206f852504308` and
the candidate is `f6322b60ff24d3efd23f913ee8f55117bd9fc035`. On SQLite,
one 175-second run recorded a cancellation offer 0.046 seconds after
disconnect and the first Task offer at 73.491 seconds. Three Task offers
missed the five-second bound. Missing and duplicate offers were both zero
by the end. The first affected Task was found on the 149th deferred
registration-page read. In one 11-second PostgreSQL 19 baseline run,
the cancellation offer took 0.058 seconds and the three Tasks were still
unoffered when the run stopped. Both runs failed the unchanged deadline.

The initial SQLite prototype found the three affected Tasks in three page
reads, with its first Task offer 0.370 seconds after disconnect. The short
run passed with 10 Task offers, zero missing offers and zero duplicates.

The final candidate passed each 11-second forced-disconnect run with
10 Work offers, zero missing offers, and zero duplicates. Both runs
recorded one `cancellation_after_commit` failure. The Worker replacement
control also created, closed and cancelled Tasks after discovery took its
snapshot. It offered only eligible work. A ten-window control kept all
24 Tasks for the first window in order and let another window advance
when the first unanswered check expired.

| Ledger | Forced disconnect to first Work | Worker replacement, all offers | Server replacement, all offers |
| --- | ---: | ---: | ---: |
| SQLite | 0.265 s | 0.578 s | 0.444 s |
| PostgreSQL 19 | 0.355 s | 0.770 s | 0.634 s |

For each Ledger, the cold one-Team query control read five history rows
using one history SELECT before and after the change. The watermark and
Team discovery SQL are identical. The SQLite forced disconnect took 149
deferred registration pages to the first affected check on the baseline
and one on the candidate. Both Ledgers used four pages for the Worker
replacement control and three for the Server replacement control.

On `3922c4137`, a separate SQLite control with the same historical
registration count replaced the Worker once with three pending Tasks in
one window. The first Work offer took 150.252 seconds and the other two
were still pending at the 175-second cutoff. That control replaced the
generation directly. An earlier attempt hit the harness's 120-second
limit before any offer. The two harness setup errors preceding it did
not reach the timed interval.

A follow-up used one Task whose earlier read-only check recorded
`ObservationUnavailable`. With 4,762 historical registrations,
`f6322b60ff24d3efd23f913ee8f55117bd9fc035` had visited eight pages
after 5.002 seconds without locating the waiting Task. The SQLite
follow-up located it in 0.023 seconds and two page reads. With the
original window still unverified on the replacement subscription, the
check stayed pending at 59 seconds. At its existing 60-second deadline,
the fixture restored the original window, completed the read-only check
and received one offer. These deadline checks used a simulated clock.
A separate control verified the original window on the replacement
subscription. The prior revision timed out at five seconds. The new
check produced one Task offer in 0.028 seconds on SQLite and 0.054 seconds
on PostgreSQL 19. Both Ledgers passed the initially unverified-window
control at the unchanged retry deadline.

| Original | SHA-256 |
| --- | --- |
| SQLite baseline | `dbc67edda35197baa19955d446a349c6229130e31a827831461ea918bbe6a780` |
| PostgreSQL baseline (short run) | `ab5c1689b46d6db754017d13f0a1cc26db8396d71b72603aaf777146ed6ec03c` |
| SQLite prototype (short run) | `9f97e75f5bcabe5bcdeb384f7dad35ba46094e5f62cda014f9d7cfa68ec0cb5b` |
| Released-revision SQLite replacement control | `fa21310c3fbcc386e0406f5c58130de8538a0cb05cf1a422071fa015836d3b3e` |
| Candidate SQLite forced disconnect | `df3f9bbb18fa0fd0589b451c71dce69310c92c7202ca18f6d78f00c66b5c1d61` |
| Candidate PostgreSQL forced disconnect | `0392262f98845ab22c43563b88a7a65212575b094473c5875b34ca35f5162d7f` |
| Candidate PostgreSQL replacement and ordering controls | `363a10cd46245cc124f85d331ad9d9d7c4a18a4df9fcea45781021f4b521c213` |
| SQLite verified-window baseline | `76da3139479a0ecd1fee9162d0aec095223d89ff2515daeff3ea30f6e966f348` |
| SQLite verified- and unverified-window controls | `a4a5cdcdddf07f71c2d785b9ed4d63bd65c3b7dc4e17d1358d3b159b97200520` |
| PostgreSQL verified- and unverified-window controls | `8af6f21a9133463c23b530c0d9f7452843c09393dde1d03fe2d8865ca63c357f` |

The full logs contain local paths. Authorized readers can obtain them
from the project maintainers using these checksums.

### Decision

Reuse the first reoffer scan's committed Team projections. It already
traverses the relevant registrations. Saved positions guide discovery
only. The existing observation and writer checks still decide eligibility,
order, and whether an offer can commit. The magnitude of the wall-clock
improvement outside the measured fixtures is undetermined.

### Revisit conditions

Repeat the forced disconnect on both Ledgers with the same history size
and windows if a ready Task misses the five-second bound after a
replacement subscription. Compare registration-page reads and history
reads before attributing a delay to the first scan.

## Settled cancellation history

### Preregistration

Use the locked Server fixture on SQLite and disposable PostgreSQL 19.
Seed 480 cancellation registrations that have already reached the
terminal unsupported outcome across 15 active Teams. Keep both pending
notices for one other Team on the same Node and in the same verified
window. Require both notices in registration order within five seconds
and watch for a duplicate after recording each Receipt.

### Baseline

On `3d209cdd25d6467c78a5f96f41985bed08836c8b`, SQLite and PostgreSQL 19
each reached the unchanged five-second deadline without offering either
pending notice. Both tests exited 101. With a 32-registration page and a
one-second interval, 480 settled registrations take 15 pages before the
first pending notice is read. A successful offer also returned the old
scan to the start.

Three separate 600-second PostgreSQL 19 runs at
`f6322b60ff24d3efd23f913ee8f55117bd9fc035` offered all 420 Tasks per
run without a disconnect. Each run missed 11 cancellation notices at the
final five-second checkpoint. These runs failed the cancellation
checkpoint.

### Results and decision

The candidate advances the subscription's registration cursor and keeps
pending notices in registration order. A temporarily unverified window
can be checked again without rereading the settled pages. The writer
still checks the current destination and outcome before reserving a
notice. A new subscription starts discovery from the beginning. Each
discovery pass reads up to 16 pages before yielding to other recovery work.

| Ledger | First offer and Receipt | Second offer and Receipt | Reads to first / second offer | Missed / duplicate |
| --- | ---: | ---: | ---: | ---: |
| SQLite | 0.038 s | 1.041 s | 16 / 2 | 0 / 0 |
| PostgreSQL 19 | 0.179 s | 1.197 s | 16 / 2 | 0 / 0 |

The first candidate, measured above, still entered its one-second scan wait before
offering the second already discovered notice. A follow-up assertion
waits for that second offer and fails if the recovery stream reports
itself idle first. The initial candidate failed that assertion on SQLite
after the first offer at 0.036 seconds.

The follow-up starts another pass immediately after publication when
the subscription already holds pending notices. A pass that cannot
offer any notice still waits for the scheduled scan or another wake.

| Ledger | First offer and Receipt | Second offer and Receipt | Reads to first / second offer | Missed / duplicate |
| --- | ---: | ---: | ---: | ---: |
| SQLite | 0.038 s | 0.039 s | 16 / 1 | 0 / 0 |
| PostgreSQL 19 | 0.147 s | 0.174 s | 16 / 1 | 0 / 0 |

One focused run per revision and Ledger used the macOS debug test host and isolated
PostgreSQL setup described above. The related recovery tests also passed
the observation-change and replacement-generation controls. Keep the
forward scan pending integration. The candidate has yet to be measured
in the ten-minute workload or with simultaneous cold subscriptions.

| Original | SHA-256 |
| --- | --- |
| SQLite, settled history baseline | `3c11b704cd679145b6305b1c44e8ef360e6ae266a76d3d2069ab8df1276a4ced` |
| PostgreSQL 19, settled history baseline | `093d606db474eb6f4b3544ad9c0118cbe75c4ebfc81b4c9da809e685ebcda324` |
| SQLite, settled history candidate | `e1536e7d0c5ba463d41c1bd41d028328a37de7e3dc1c9c3781d6f2c3d9dd329f` |
| PostgreSQL 19, settled history candidate and recovery controls | `9af2930d72dbf7a2de809d436da1c0559b4b0d72ba2045aae6fdfa72bb6e1445` |
| SQLite, waiting for another scan after the first offer | `b08274be68b6deb32b36a5535ccd5b938c6674982e08f9ef33497b096f201a83` |
| SQLite, immediate next cancellation | `dec994e3639e80ee8f7cf9457dc96574070d882013fb6813f5b4d875b9aab37a` |
| PostgreSQL 19, immediate next cancellation and recovery controls | `5609b8711ede67ee4d06d0d14c77c11b6a73f8090e4dd0268da6a722bff0c506` |
| PostgreSQL 19, ten-minute baseline run 1 | `0442d4d79ee446c1764429dcd554c0323b139edc834446c853db3f42d325308f` |
| PostgreSQL 19, ten-minute baseline run 2 | `985819a25d26495d7fac92028544a1d57b7fcb4b65059d0fc6c18b4f1b642975` |
| PostgreSQL 19, ten-minute baseline run 3 | `fe883721f393a7e4bcb7f919ee2782de9300dea07f593f96c8beef49f79b72fe` |
