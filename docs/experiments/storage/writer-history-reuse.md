+++
date = "2026-12-21"
topic = "storage"
trial_kind = "memory"
title = "Reuse writer history under mixed Formation writes"
status = "Adopted"
reason = "All six storage regressions passed. The candidate retained 70–85 MiB less anonymous memory in two matched isolated mixed-write runs."
+++

# Writer history reuse under mixed Formation writes

## Preregistration

Use the 93,256-Event PostgreSQL 19 fixture from the deployment-scale
Server trial. It has 29 Teams with nine active and two long histories.
Compare the deployed revision `5d7fa58a` and the writer change with the
same diagnostic overlay and driver. Run the shared Prepare and Execute
RPCs for synthetic Member Messages, Task creates and Result writes,
and real Team renames at a lower rate. Record wall-clock write p50 and
p95 from Prepare through Execute, RSS and anonymous memory after
warming, immediately after processing and after 15 seconds idle.
Repeat the main comparison in reverse order. Screen the original
binary once each with `MALLOC_ARENA_MAX=2` and
`MALLOC_TRIM_THRESHOLD_=131072`. Keep the writer and authorization
behavior fixed. Assess delivery retry and reoffer separately with
history row counters on both backends because they are contingent
paths. Keep measurements inside the disposable environment.

## Source census

At `5d7fa58a`, a fresh Member Message uses projected current
seats, and an explicitly selected Team's prepared Task and Result
use writer history. A normal Worker receipt or input admission
also has an existing validated-history route. The prior Event
census recorded 10,075 delivery Receipts, 7,585 Messages, 4,519
Reports, and 2,947 Task issues. These are counts of persisted
Events, with no count of attempts that wrote nothing. Full reads
remain in the narrower paths below.

| Path under the writer fence | What explains its opportunity |
| --- | --- |
| Task reoffer and generation retirement | The shared writer helper fully decoded and replayed the Team for one candidate or retirement check. A reconnect can reoffer several Tasks on the same Team. The historical fenced-offer total includes first reservations and cannot rank the reoffers separately. |
| Pre-bind Message notice retry | The full Team was decoded before finding the original retry ID or applying the next retry. The earlier aggregate contained 61 retry facts. |
| Worker deferral | The original full-history admission check also handles conflicting evidence and unconfirmed outcomes. The older aggregate contained eight generic deferral facts. |
| Exact-ID recovery of an existing Member Command | The writer reads the whole Team, including an original-prefix replay for a role selector. Successful lookups typically write no Event. Its frequency cannot be inferred from persisted Events. |
| Team rename | The old writer performed a full decode and replay even after a Team had been warmed. The prior name-change trial measured its effect directly. |

The change reuses writer history for Task reoffer, Message notice
retry and Team rename. Message and Report bodies, the event codec,
credential checks, same-ID handling and the database writer fence
continue through the established paths. Reoffer discovery is a
separate read path. The recorded Member Command path still needs
an exact original prefix when recovering a role alias.

## Regression evidence

The test-only delta ran against the original storage on both
SQLite and PostgreSQL 19. The warm rename fixture decoded all
five rows, the Message notice retry decoded all nine rows and the
Task reoffer decoded all 28 rows. All six checks failed the new
row assertions. The fixed build passes the six checks with at
most one decoded row in each observed operation. The checks
exercise stale or unauthorized delivery input, rolled-back
reservation, role and name conflicts, exact-ID retries and
preservation of the ledger prefix. An initial PostgreSQL test
preflight required its disposable marker. The six recorded
failures are from the next run with that marker and a local
disposable cluster.

## Workload and reproduction

The release binaries use the same Linux glibc and PostgreSQL 19.
The isolated Node has a synthetic credential. The driver uses
the real WorkerService requests and protobuf framing, and checks
the verified Message source and recipient, Task ID and Result ID.
The renamed Teams alternate between the two long histories. Each
arm verifies durable counts of 240 new Message bodies, 110 Task
and 110 Result Command ranges, and 10 rename Command ranges.
The driver also runs 120 status reads concurrently. The write
timer includes Prepare and Execute for the three shared-entry
routes and the unary round trip for the rename route. All
reported percentiles use nearest rank.

The source fixture and diagnostic observer are the
deployment-scale memory trial at `be521a7b`. For these runs
the synthetic actor seats use stock pane/session bindings.
The seed normalizes those seats and their synthetic Delivery
destinations. The driver refreshes the synthetic Worker's
observations to agree with the updated placement. The stopped
pilots identified client framing and fixture window mismatches
before the timed matrix. They are retained as diagnostics.

The two measured release binaries used the same overlay and had
the following SHA-256 values.

| Source branch state | Binary SHA-256 |
| --- | --- |
| Original writer | `4af467830812c92caf42bf8c0b7539c6920c15c3c70e5d55bb5141efc204f029` |
| Writer history reuse | `7bfd3d7ca1b6996f2ac4accb3e958e0a20be6050e015937eab1a8b6c1ba48d47` |

Start with the original writer, then the candidate, then the two
original-binary environment settings. Run the candidate and
original again in reverse order. Build both variants with
`cargo build --release --locked -p azami --bin azami`.
The original archive contains the generated driver, protobuf
workload, seed and adapter overlay alongside the raw samples.
All measurements used new loopback Server processes and disposable Ledgers.

## Results

All six completed arms saved the full write inventory and exited
normally. In the first comparison the base ran first. The reverse
comparison used a fresh cluster and ran the candidate first.
An earlier candidate-arm attempt stopped before the measured
writes. The fixture's query to retrieve 720 waiting deliveries on
subscription took 11.944 seconds and reached the diagnostic
12-second acknowledgment window. The reverse run used the same
fixture and window. The stopped arm is retained in the originals.

| Arm | Warm anonymous MiB | Anonymous after 15 seconds MiB | Write p50 ms | Write p95 ms |
| --- | ---: | ---: | ---: | ---: |
| Before, first | 198.4 | 424.4 | 70.7 | 276.9 |
| After, first | 191.7 | 354.1 | 59.2 | 272.1 |
| Before, arena cap 2 | 206.9 | 409.3 | 78.0 | 373.3 |
| Before, trim threshold 128 KiB | 191.6 | 372.5 | 86.5 | 561.6 |
| After, reverse | 198.3 | 348.1 | 67.8 | 307.1 |
| Before, reverse | 191.7 | 433.2 | 74.2 | 416.2 |

The code change left 70.3 and 85.2 MiB less anonymous memory in the
two matched mixed runs. Team rename p95 ranged from 145–180 ms
before and 19–20 ms after. There were ten renames per arm. The
other regular writes use the existing fast paths. The overall
write p95 fell in both comparisons and the change varied by route.
The synthetic mix leaves real reconnect incidence and the separate
memory contribution of notice retry and reoffer unmeasured. The
backend regression counters establish their shorter read paths.

The arena cap and trim threshold were single-arm operational
screens. The later runs shared a host with variable load.
The high trim-threshold write p95 in this screen does not
determine its deployment effect. The numbers warrant treating
environment settings as a separate comparison from the source fix.
The everyday workload's absolute savings remain unmeasured.

[Boundaries and per-operation results](writer-history-reuse/measurements.tsv)
include the sampled anonymous peak and the retained cache size.
[SHA-256 checksums](writer-history-reuse/SHA256SUMS) cover the
published table. The restricted raw archive SHA-256 is
`9c4f56bbb26f5e2b2dfb3c9edbe989793f7ee3a337520c6a0ab8767f4d2f323c`.
Source revision `19f26fc1` adds 23 and removes 17 product
lines, with 97 added and 11 removed test lines. The default
storage test suite and storage Clippy passed on macOS.
