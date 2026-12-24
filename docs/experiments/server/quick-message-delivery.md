+++
[[trials]]
date = "2026-12-24"
topic = "server"
trial_kind = "latency"
title = "Measure Message input with retained history and pending recovery notices"
status = "Declined"
reason = "With 20,000 Events and 64 pending notices, CLI-to-input p95 rose by 37 ms on SQLite and fell by 40 ms on PostgreSQL 19. Neither reached the preregistered 50 ms regression threshold."
revisit_when = "Repeat on the same direct Message path with a measured overlapping cold replay or active due Task or cancellation work. Require a regression and a candidate gain of at least 50 ms at p95 beyond A/A variation."
anchor = "results"
+++

# Message delivery with historical Events and pending notices

## Preregistration

Does retained history and pending notice recovery delay input for a fresh
private Message? Compare the same product revision and observed recipient
in a quiet Ledger and a Ledger with 20,000 historical Events and 64
pending legacy Message notices on the same Node. The legacy notices target
the other window so FIFO in the measured recipient does not explain delay.
Use the real CLI, Server, and Worker from `b80655942` and the existing
isolated Herdr and Codex App Server protocol fixtures. The endpoint records
receipt of `thread/queue/add`, before acknowledgment. No model is called.

Run on one Linux host under the shared check runner, with fresh SQLite
and disposable PostgreSQL 19 databases. Use the test profile. For each
backend run quiet/loaded, then loaded/quiet. Each arm takes two warm-ups
and 12 samples. Record elapsed time starting at the CLI invocation and
from the recorded Message's acceptance timestamp to provider submission.
Keep one CLI invocation outstanding and require the unique body and
destination on every submission. Report p50 and nearest-rank p95 by
backend and cohort. At 24 samples, p99 is descriptive only.

Investigate a loaded increase of at least 50 ms at p95 above the matching
quiet p95 and the within-condition A/A spread. If it reproduces, qualify
the suspected path with timing or count evidence first. Adopt a subset
only if it recovers at least 50 ms at p95 beyond A/A variation on the
affected backend, with matched successful input and no meaningful quiet
regression. A failure to capture the input or establish the intended
backlog invalidates that sample and is recorded. Do not substitute a
transport acknowledgment for the provider submission.

## Conditions

Linux x86-64 7.3.6, 32 logical CPUs, Rust 1.100.1, PostgreSQL 19.0,
unoptimized test profile. Both database files lived on tmpfs for this
run. One-minute system load ranged from 2.80 to 3.06. The shared slot
ran one cohort at a time. No concurrent builds or aggregation ran in
that slot during measurements. CPU utilization and per-stage Server
CPU were not measured. The Server was restarted before each cohort.
The database retained its registrations and, in loaded cohorts, its
64 legacy notices and 20,000 inserted history Events.

The probe sends `message write member` through the CLI, Prepare, Execute
and the live Worker. The simulated local App Server records the
`thread/queue/add` request before it replies. The fixture requires the
measured thread, body marker and matching Delivery ID on each first
submission. The Ledger event's timestamp estimates elapsed time since
the Server recorded the intent. It is sampled inside the write and may
precede COMMIT. All clock readings come from the same host. Millisecond
timestamps do not distinguish events within the same millisecond. The
simulated provider does not start a model turn or send a turn-start
Receipt. The loaded cohort keeps the backlog present but does not force
a particular replay or reservation to overlap each measured send.

Apply the [test-only overlay](fixtures/quick-delivery/fixture.patch)
to a disposable baseline checkout. Run each backend in the order quiet,
loaded, loaded, quiet and retain each output. For a loaded arm set
`AZAMI_QUICK_LOADED=1`. For PostgreSQL additionally set
`AZAMI_QUICK_POSTGRES=1`, `AZAMI_TEST_POSTGRES_DISPOSABLE=1` and
`AZAMI_TEST_POSTGRES_ADMIN_URL` for an isolated PostgreSQL 19 cluster.

```sh
git apply "$FIXTURE_PATCH"
cargo test --locked -p azami --test shared_entry_compat \
  quick_delivery_trial -- --exact --nocapture
```

The exact test binary SHA-256 was
`3252c862a0ca74bf5cb90c903fe57b08f00fe0425ffa4805e3fa0176fa9bc526`.
The product executable SHA-256 was
`5ba0f571c76c186acac62d26c3dc2682c293fccf5a564be3fb22bcf641119d6d`.
All cohorts used this revision. No candidate binary was built.

## Results

Eight cohorts exited 0. All 112 Message submissions were observed.
The first two of each cohort were warm-ups. The table includes 24
observations per cell and 96 total. The pending count was 64 before
and after every loaded cohort and 0 in the quiet cohorts. A quiet SQLite
shakedown succeeded before the comparison and is excluded.

| Backend | Input | CLI start to provider p50 / p95 / max (ms) | Ledger timestamp to provider p50 / p95 / max (ms) |
| --- | --- | ---: | ---: |
| SQLite | Quiet | 30.5 / 38 / 43 | 11 / 15 / 19 |
| SQLite | Loaded | 49 / 75 / 196 | 20 / 28 / 30 |
| PostgreSQL 19 | Quiet | 44.5 / 98 / 101 | 15.5 / 31 / 61 |
| PostgreSQL 19 | Loaded | 44 / 58 / 80 | 16.5 / 21 / 22 |

At this sample count, p99 equals the maximum. The quiet replicate p95s
were 43 and 33 ms on SQLite, and 101 and 78 ms on PostgreSQL. The loaded
replicate p95s were 75 and 196 ms on SQLite, and 80 and 58 ms on PostgreSQL.
Each replicate has 12 observations, so its p95 is its maximum. The
196 ms SQLite sample took 191 ms through CLI reply and 20 ms after the
Ledger timestamp. Its additional time is largely upstream of that
timestamp. The probe does not identify which pre-record stage consumed
the time. CLI reply p50/p95 was 27/34 ms versus 44.5/71 ms on SQLite,
and 40.5/94 ms versus 40/54 ms on PostgreSQL.

### Originals

| Artifact | SHA-256 |
| --- | --- |
| [Sample journal](fixtures/quick-delivery/samples.jsonl) | `1304afb3e43c0495a4578788d9f6bf3e601a86235afb5c877e419ed33ab3f5f2` |
| [Test overlay](fixtures/quick-delivery/fixture.patch) | `0d0e96cad88241370a50f155845852a82a0f654f3b2fed6a51144da5c7fce53d` |
| Restricted pilot log | `48136b926674d6cbedc97542fbf4569d2f69b2cd2648e3ae4e29f9f3e2d9dea8` |
| Restricted machine conditions | `f96f0d9ad9acef53eae40e559ea07cd0e0de57fe41a57913ca450b80acab408b` |
| Restricted runner log | `51a0bcfe72d4cb33f9714385e3017f3ed2c0ed4e38928f432c7d98d4c0a74ef7` |

Contact the maintainers with the checksum for access to restricted logs.

## Decision

Decline the seven candidate commits for this workload. SQLite adds
37 ms at the whole-path p95 and 13 ms between the Ledger timestamp and
provider input. PostgreSQL does not reproduce an increase. Neither
backend reaches the registered 50 ms threshold. The [notification
wake](../../../apps/server/src/workers/direct_delivery.rs#L539) starts
the direct push after the write, and the
[Worker subscription](../../../apps/server/src/workers.rs#L288) selects
live traffic alongside a separately polled recovery stream. The backlog
contains rows eligible for [legacy discovery](../../../apps/server/src/workers/registry/messages.rs#L10).
The probe did not measure whether a legacy scan overlapped each send.
These observations do not settle latency for due Task checks, fenced
reoffers, cancellation notices or disconnects before publication. The
candidate includes changes to all of those paths. With only this
evidence, their scheduling and schema changes have no demonstrated
benefit for the measured Send. There are no product changes to qualify.

The observed values are workload, backend, and machine dependent.

## Revisit conditions

Repeat the same direct Message input measurement while instrumenting a
confirmed overlap with cold history reconstruction, a due Task check,
or cancellation preparation. Record p95 and the A/A spread on both
backends. Use the registered 50 ms threshold for both the reproduced
regression and the candidate gain. For the due Task claim, also measure
the scheduled check against its intended deadline and preserve
per-window ordering and receipt behavior.

### Cleanup

All measured cohorts stopped their Worker, Server, and simulated provider.
The dedicated PostgreSQL 19 cluster was stopped and its disposable
database directory removed. Logs and the tracked sanitized journal were
retained.
