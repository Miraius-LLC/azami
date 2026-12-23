+++
date = "2026-12-21"
topic = "server"
trial_kind = "memory"
title = "Calibrate retained Ledger history weight against live allocations"
status = "On hold"
reason = "Two text weights plus one Event slot cover observed live allocations. The 93,000-Event regression warms all 29 Teams without repeated full reads."
revisit_when = "Repeat with a dedicated disposable fixture matching the live Event mix and text-length distribution."
+++

# Ledger history weight and repeated full reads

## Preregistration

Use the exact-capacity branch headed by `34ca0dad` as the source
baseline. Confirm the reported budget violation first. Alternate a
45,865-Event Team, a 24,903-Event Team, and 27 smaller Teams for three
ordered rounds. Use 93,000 total synthetic Events in SQLite, with
697, 682, and 680 encoded text bytes per generated Event respectively.
Seed comparable text with a synthetic actor-session field. This
reproduces the accounting pressure, independent of actual payloads.
Record decoded Event rows for each round. Retain the 256 MiB budget,
cache ordering, retained contents and existing read behavior.
Check warm responses against the first pass.

Separately use the previous exact-capacity Linux release measurement
binary from [the earlier trial](exact-history-capacity.md). Sample
glibc malloc live arena and mapped allocation totals at quiescent
startup and after reading each matched synthetic case. Use only a
disposable local PostgreSQL 19 database. Measure the difference from
startup, including connection overhead, as a conservative observed
retention proxy. Compare a short Message-only fixture, a padded
Message fixture, and a mixed delivery/Task fixture with known totals.
Report the mix and the decoded Event slot size. Select one slot per
Event and the smallest tested whole text factor that covers the
observed deltas with safety headroom. Any projection structures not
covered by a test remain uncertain.

Keep the benchmark separate from deployed Server, database and Worker
processes. Passing means identical projections and Event counts,
zero full-history decodes after the first round, focused checks and
Clippy, and one full PostgreSQL check on macOS. The reconstruction only
tests the weight mechanism. It does not attribute deployed latency
to a measured implementation change.

## Conditions

The source baseline is `34ca0dad`, which includes exact Event capacity
from `b985970c`. The candidate is the weight change and regression
committed with this record. The targets are
[`packages/storage/src/ledger/writer_history.rs:456`](../../../packages/storage/src/ledger/writer_history.rs#L456)
and [`packages/storage/src/ledger/messages/tests.rs:84`](../../../packages/storage/src/ledger/messages/tests.rs#L84).

The allocator calibration used the same x86-64 Linux release Server,
Rust 1.100.1, glibc 2.44, two Tokio worker threads, and a fresh
PostgreSQL 19.0 cluster on loopback. The runner had 32 logical CPUs.
Observed one-minute load ranged from 2.791 to 4.405. Other runner load
was uncontrolled. An earlier measurement established the platform's
768-byte `LedgerEvent` size and verified that the exact-capacity
fixture had zero spare Event slots after warming.

The [runner](../../../xtask/src/experiments/native/history.rs) uses the
[previous fixture overlays](exact-history-capacity/), including their
cache-state sampling and 80,000-Event seed. Build the
[allocation sampler](history-weight/sample.c) with
`cc -O2 -fPIC -shared -pthread sample.c -o heap.so`, then run
`cargo xtask experiment history-weight /path/to/pg/bin /path/to/probe-server /path/to/heap.so`.
It records quiescent live arena and mapped allocation bytes from
`malloc_info`. The probe subtracts reported free arena space from
arena size and includes live mapped allocations. Startup subtraction
also leaves connection, allocator metadata, and incidental live
allocations in the delta. The proxy includes more than the cache and
depends on the allocator. RSS and anonymous residency are separate
observations in the originals. It does not subtract OS-resident free
pages from RSS.

The fixtures use synthetic content and do not contact a deployed Server.
The short fixture warms nine Teams made of short Message Events with
seating setup. The wide case warms one Team with a 600-byte synthetic
session field on each Message. The mixed case warms one Team containing
6,000 four-Event Task lifecycles (issue, acknowledge, report, close)
and Messages. The supplemental legacy case substitutes 2,666 nine-Event
lifecycles (issue, register, reserve, bind, admit, receive, turn started,
report, close) and Messages, covering the delivery projection that
dominates the observed deployment mix. Legacy delivery steps account
for 42.4% of that fixture's Events. Both mixed variants pad the
original synthetic session fields by 360 bytes to put charged text
in a similar range.

The first allocator attempt stopped before gathering data because
glibc omitted an empty `fast` category. Treating it as zero fixed
collection. The first legacy attempt, in the second batch, failed
validation because generated rows lacked required delivery envelope
fields. These fields were corrected before repeating. The final batch
completed all four cases.

## Results

| Fixture | Warm Events | Encoded text, bytes | Warm live minus startup, MiB | Live bytes above Event slots divided by encoded text |
| --- | ---: | ---: | ---: | ---: |
| Short Messages | 80,000 | 7,232,075 | 67.28–67.43 | 1.26–1.28 |
| Wide Messages | 37,700 | 26,038,874 | 53.33 | 1.04 |
| Messages and Task lifecycles | 37,700 | 21,325,364 | 57.37 | 1.46 |
| Messages and legacy delivery lifecycles | 37,700 | 21,293,748 | 55.58 | 1.38 |

Three observations each for the first three rows and one for legacy,
all using the baseline diagnostic build so new admission behavior
could not affect calibration. One Event slot plus twice the encoded
text covers each measured increment by at least 4.96 MiB. Coefficients
can vary across event mixes, field lengths, projections, and allocators.
No paired wall-clock latency or deployed RSS measurement was made
for the weight change.

| 93,000-Event regression | First round | Second round | Third round |
| --- | ---: | ---: | ---: |
| Before | 93,000 | 47,135 | 47,135 |
| After | 93,000 | 0 | 0 |

The previous policy kept the largest Team. The second Team and the
smaller Teams were loaded again on both warm rounds. The new candidate
returns the same Team IDs, coordinator occupants, Event counts,
and Event boundaries on every pass. The regression counts decoded
full-history rows; it does not count checkpoint queries.

### Initial deployment estimate

With the two observed large-Team text averages and an estimate of 680
encoded bytes per Event for the other 27 Teams, the working set weighs
about 190.3 MiB under the candidate. This models 29 Teams and 93,000
Events, split into 94.6 MiB for the largest Team, 50.6 MiB for the
second, and 45.1 MiB for the rest. Under the old formula the same
estimate is 380.6 MiB. At the modeled mix, the 256 MiB budget fits
about 125,000 Events, leaving about 32,000 Events of headroom in that
snapshot. Given the two measured large-Team averages, the remaining
Teams fit if their 22,232 Events average at most about 2,228 encoded
bytes. This estimate applies to cache admission, independently of
the 2 GiB process/container budget or overall memory elsewhere in
the operating system.

At 9,000 Events per day of similar size, that headroom is roughly
3.6 days if all new Events are also retained in the working set.
A 36,680-Event day would use it in under one day. Which Teams are
read, end, or continue growing extends or shortens that interval.
A process-capacity date requires sustained RSS measurements. The
cache admission estimate alone does not establish one.

### Capacity from the deployment snapshot

A read-only aggregate collected on December 21 at 02:31 JST covered
29 Teams, 93,479 Events, and 67,188,683 UTF-8 bytes across the 13
columns charged by `event_weight`. Applying the Linux 768-byte
Event slot and twice the encoded text gives the following admission
weights. This replaces the assumed deployment text average above.

| Snapshot scope | Teams | Events | Encoded bytes | Admission weight, MiB | Remaining at 256 MiB | Remaining at 512 MiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| All Teams | 29 | 93,479 | 67,188,683 | 196.62 | 59.38 | 315.38 |
| Active Teams only | 9 | 87,401 | 62,737,614 | 183.68 | 72.32 | 328.32 |

The original 256 MiB budget has 62,266,218 bytes left for all 29
Teams, or around 28,232 Events at the observed average charge of
2,205.51 bytes. At 9,000 Events per day, that is about 3.1 days
of growth if all those Events remain in the working set.

The follow-up increases the admission budget to 512 MiB. This
snapshot then has 330,701,674 bytes of all-Team headroom, or about
149,943 additional Events (243,422 total) at the same average
charge. That is about 16.7 days at 9,000 Events per day or 4.1 days
at 36,680 Events per day under the same assumption. Ended Teams
are evicted first once the budget is exceeded. Events with more
encoded text consume the headroom sooner.

These are cache-admission projections. The deployment has a 2 GiB
allocation. Server memory was reported at about 535 MiB before
this follow-up. The size of the admission budget does not
measure deployed RSS or read latency after increasing it.

### Originals

| Sample | SHA-256 |
| --- | --- |
| [Three calibration cases](history-weight/first.tsv) | `09512c8cc29105504e9473d50894623f823c2671f2fd8bba57a6e0c4bd4476dc` |
| [Second batch, valid cases preceding rejected legacy fixture](history-weight/partial.tsv) | `d9b97aad8f093fcf95b5f2034ce5a9a30bc8d8bfbc73e12a4f0f5be4bd1e2e00` |
| [Four completed cases](history-weight/complete.tsv) | `2e1cc5c8a266e6610b569aebfe2395f76063d0f3c7c552965af0eeb0c96ed959` |

### Verification

The focused Linux release run passed the new SQLite regression and
four existing writer-history tests. Three additional writer-history
tests were ignored in that focused run. Storage Clippy passed with
all targets and warnings treated as errors. On the macOS runner, the first
run stopped at the disposable URL preflight because the local test
launcher omitted the default database variable. The next run passed
all 1,444 regular tests and stopped at the PostgreSQL password
rejection check because the disposable cluster used trust. The
fixture was rebuilt with the password authentication exercised by
CI before rerunning the full command. The final macOS run of
`cargo xtask check --postgres` passed 1,444 regular tests (109
filtered by the default run) and all 72 PostgreSQL tests, along
with Clippy and workspace doc tests. Exit code was zero.

At 512 MiB, restoring the old weight in the regression made the
retained-weight assertion fail at 399,017,648 bytes. The assertion
uses the fixture's known synthetic text and one Event slot per row,
with an allowance below 1 MiB for setup Events. The selected weight
passed that regression, including both zero-decode warm rounds, and
the existing cache-policy tests and storage Clippy also passed. The
full macOS rerun of `cargo xtask check --postgres` at 512 MiB passed
1,444 regular tests and all 72 PostgreSQL tests, along with workspace
Clippy and doc tests. Exit code was zero.

## Decision

Recommend the calibrated weight and the temporary 512 MiB admission
budget, keeping the experiment decision on hold until integration.
The larger budget allows for growth while the history lifecycle work
is pending. The exact decoded Event slots, retained projection, and
eviction order still apply. A warning records the first active Team
eviction per Server process, without Team identity or payload. The
workspace's existing logging does not provide a reusable timed
suppression mechanism.

## Revisit conditions

After integration, use the warning and decoded history rows to check
whether currently read active Teams stay cached. Reopen if the same
warm sequence regularly decodes Events again or a representative
case exceeds twice the encoded text after subtracting slots. Use the
same Team status entry point and record the full Event mix and size
distribution before comparing. For process capacity, monitor daily
RSS under comparable usage and account for all process allocations
before projecting when it might reach 2 GiB.
