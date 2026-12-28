+++
[[trials]]
date = "2026-12-28"
topic = "server"
trial_kind = "latency"
title = "Bound the recorded Message write reply wait"
status = "Adopted"
reason = "With a 250 ms reply budget, uncontended dispatch peaked at 3.812 ms on SQLite and 12.530 ms on PostgreSQL 19. The blocked reply returned a recorded receipt and both committed bodies were offered once in order."

[[trials]]
date = "2026-12-28"
topic = "server"
trial_kind = "latency"
title = "Coalesce Message wakeups behind a held destination gate"
status = "Adopted"
reason = "An unrelated Team could write while one Node gate was held, and an unknown COMMIT returned its existing error. Uncontended p95 rose to 2.489 ms on SQLite and 10.765 ms on PostgreSQL 19, within the 250 ms budget."
anchor = "coalesced-dispatch-follow-up"
+++

# Message write reply budget

## Preregistration

A committed Message write can wait on its destination's direct dispatch gate.
Cap only the reply's wait for dispatch at 250 ms and keep the same dispatch
running. Use the existing recorded response and Delivery stages. Keep the cap
if every uncontended sample is below it with useful headroom and both builds
report the same initial and reconciled stages. If a sample reaches the cap or
changes the response, inspect the fixture and repeat before choosing a value.

Use the same fixture for baseline `365c55b6c` and the candidate. Use one
local sender and one subscribed local recipient with SQLite and a disposable
PostgreSQL 19 instance on the same machine. Stage one committed Message at a
time. Time `WorkerTransport::finish_message_delivery` from entry after the
write commits through its return, then receive the offer and record a fixture
handoff on the same stream. Verify the initial and subsequent recorded
receipts. This measures Server dispatch and response construction, with a
fixture Worker, and excludes preparation, the Message commit, and agent
input.

On each backend run two 25-sample cohorts per version, with five untimed
warm-ups per cohort and a fresh Ledger for each cohort. Run baseline and
candidate in alternating pair order (A1, B1, B2, A2). Compare the two baseline
cohorts for ordinary variation. Report median, nearest-rank p95 and p99, and
maximum. Keep invalid runs and their reason if the fixture does not receive
the expected offer or receipt.

## Conditions

Measured on 2026-12-28 using an Apple M1 Max workstation with macOS 27.3
(26C62) on arm64 and Rust 1.101.0 (4fe83d837). PostgreSQL 19.0 ran in a
three-vCPU, 3 GiB local VM using SCRAM and a loopback port. SQLite used a
temporary local Ledger. Both executables used Cargo's unoptimized test
profile, built into distinct target directories before sampling. There was
one active test at a time. One-minute host load ranged from 23.64 to 24.23
during the short sampling window. Unrelated work outside the test runner
was not controlled. CPU utilization was not measured.

The baseline executable SHA-256 was
`f579ec8354d0071afc28a1abd31cbc277b935b2846f0a7c562a8d1891f79041e`.
The candidate executable SHA-256 was
`84da3fb373c0f7706403615656b794d0a818404d8fe29c39b76ab67e51aaaae7`.
The candidate for the initial trial is `58152b876`. Both builds used
the same test fixture on the same base revision. One build also included
the reply budget and retained dispatch handle.

Run the ignored `sqlite_message_dispatch_reply_samples` and
`postgres_message_dispatch_reply_samples` Server tests with `--nocapture
--test-threads=1`. Use the same test module in a detached checkout of
`365c55b6c` for the baseline. Supply the disposable PostgreSQL service
described in the [development guide](../../development.md#continuous-integration).
Each test prints the attempt number, microseconds, initial stage and notice,
and lookup stage. The measured entry is
[`finish_message_delivery`](../../../apps/server/src/workers/team_messages.rs#L269);
the [sampling fixture](../../../apps/server/src/workers/team_directory_tests/direct_delivery.rs#L8074)
uses synthetic bodies and records a Worker handoff on the same host.

## Results

Each version completed 50 of 50 timed dispatches per backend. All recorded
receipts had the same `waiting` stage and `pending` notice immediately
after a fresh write. The original Command ID looked up as `handed_off`
after the Worker handoff outcome in every sample. There were no excluded samples.

| Database | Cohort | Samples | Median (ms) | p95 (ms) | p99 (ms) | Max (ms) |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| SQLite | A1 | 25 | 1.350 | 1.511 | 1.544 | 1.544 |
| SQLite | B1 | 25 | 1.221 | 1.552 | 1.607 | 1.607 |
| SQLite | B2 | 25 | 1.159 | 1.491 | 3.812 | 3.812 |
| SQLite | A2 | 25 | 1.198 | 1.278 | 1.711 | 1.711 |
| SQLite | Baseline | 50 | 1.238 | 1.511 | 1.711 | 1.711 |
| SQLite | Candidate | 50 | 1.186 | 1.552 | 3.812 | 3.812 |
| PostgreSQL 19 | A1 | 25 | 7.225 | 10.590 | 11.038 | 11.038 |
| PostgreSQL 19 | B1 | 25 | 6.301 | 12.164 | 12.530 | 12.530 |
| PostgreSQL 19 | B2 | 25 | 7.024 | 11.722 | 12.051 | 12.051 |
| PostgreSQL 19 | A2 | 25 | 6.161 | 8.182 | 9.874 | 9.874 |
| PostgreSQL 19 | Baseline | 50 | 6.815 | 9.874 | 11.038 | 11.038 |
| PostgreSQL 19 | Candidate | 50 | 6.578 | 12.051 | 12.530 | 12.530 |

The baseline cohorts differed by 0.152 ms (SQLite) and 1.064 ms
(PostgreSQL) at the median. The median and p95 differences between
the pooled builds are within the corresponding baseline cohort spread.
The small-sample tails are descriptive.

[Raw samples](fixtures/message-dispatch-reply-budget/samples.tsv) have
SHA-256 `32932a2d4667fe421515281af3b4798a3400f829fe2d4181632717b1a32ec2be`.

## Decision

Adopt the 250 ms reply budget. Both databases passed the gate regression.
The recorded response arrived before releasing the gate. Releasing it
during Server quiescing produced one offer per body in Ledger order, and
lookup of each original Command ID later reported handoff. A definitively
refused write sent no offer, and a lost COMMIT acknowledgement still
returned its existing error. Both databases also preserved the offline
and moved-recipient receipts.

The highest uncontended candidate sample, 12.530 ms, used about 5% of the
budget. These tests establish room for a same-host direct dispatch and
preservation of the existing receipt states. The times depend on the
machine, storage, and network path. Existing delivery evidence continues
to determine whether the response can report a handoff.

## Revisit conditions

Repeat the same dispatch check with representative retained Ledgers and
network delay if uncontended sends routinely reach the reply budget or
if the initial receipt diverges from the unbounded version in ordinary use.

## Coalesced dispatch follow-up

### Preregistration

The first reply budget let each background dispatch retain an independent
write slot and queue for the same Node gate. Coalesce wakeups into the existing
Node-generation retry runner. Keep separate request admission through COMMIT
and preserve a representative drain admission until the runner finishes.
Return COMMIT uncertainty as an error while its wake continues.

Repeat the uncontended experiment with `58152b876` as the baseline and the
coalescing patch as the candidate. Keep the same fixture, units, warm-ups,
sample counts, and A1, B1, B2, A2 order on both databases. Retain 250 ms if
the receipt states still match and every sample remains below that budget
with useful headroom.

### Conditions

The platform, toolchain, VM, test profile, and serialized test execution
matched the initial trial. One-minute workstation load ranged from 3.96 to
4.21 during sampling. Other workstation activity and CPU utilization were
not measured. The baseline executable SHA-256 was
`1bfb64e8bfb9b72eef4e81cebc7164fc3d4bcfcd88e873e74d3d52e2b7669025`.
The coalescing executable SHA-256 was
`86fef3747100f34d8e3f0332a7a60d1df47b08066e1c5ea344c2e2e5018856d0`.
Use the same ignored samples command, copying the test module to the
detached checkout of `58152b876` for this baseline.

An initial verification run stopped before sampling when a retention test
observed an expired-offer withdrawal before a Report withdrawal. The same
race reproduced on `58152b876`. The fixture now joins the observation-triggered
dispatch before injecting the offers whose withdrawals it checks.

### Results

Each version completed 50 of 50 timed dispatches per backend. Initial
receipts still reported `waiting` and `pending`. Each original Command ID
looked up as `handed_off` after the Worker handoff outcome. There were no
excluded samples.

| Database | Cohort | Samples | Median (ms) | p95 (ms) | p99 (ms) | Max (ms) |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| SQLite | A1 | 25 | 1.222 | 1.365 | 1.366 | 1.366 |
| SQLite | B1 | 25 | 1.899 | 2.489 | 2.516 | 2.516 |
| SQLite | B2 | 25 | 1.513 | 2.335 | 2.562 | 2.562 |
| SQLite | A2 | 25 | 1.235 | 1.481 | 1.690 | 1.690 |
| SQLite | Baseline | 50 | 1.229 | 1.399 | 1.690 | 1.690 |
| SQLite | Coalesced | 50 | 1.646 | 2.489 | 2.562 | 2.562 |
| PostgreSQL 19 | A1 | 25 | 7.109 | 9.463 | 9.699 | 9.699 |
| PostgreSQL 19 | B1 | 25 | 8.196 | 10.414 | 11.221 | 11.221 |
| PostgreSQL 19 | B2 | 25 | 6.671 | 10.765 | 10.974 | 10.974 |
| PostgreSQL 19 | A2 | 25 | 6.010 | 9.310 | 9.534 | 9.534 |
| PostgreSQL 19 | Baseline | 50 | 6.580 | 9.463 | 9.699 | 9.699 |
| PostgreSQL 19 | Coalesced | 50 | 8.053 | 10.765 | 11.221 | 11.221 |

Baseline median spread was 0.013 ms on SQLite and 1.099 ms on PostgreSQL.
The pooled medians rose by 0.417 ms and 1.473 ms respectively. The pooled
p95 values rose by 1.090 ms and 1.302 ms. Tails remain descriptive at this
sample size. [Raw samples](fixtures/message-dispatch-reply-budget/coalesced-samples.tsv)
have SHA-256 `6fc25cabacdab423e278dac5a9cb2780a325a5611c71419a43a992b13606c021`.

### Decision

Adopt the coalesced runner. A four-slot fixture filled the baseline's write
admission while a Node gate was held. A different Team's Message write,
Task create, and Task write all returned 503. With coalescing all three
returned 200, and one dispatch waited for the held gate. Both backends
showed the same change. A waiter's reply timer does not own the dispatch.
The runner shares one completion signal per pass, keeps a representative
drain guard, and does not retain any passed write slot.

An unknown COMMIT returned its original error while the gate was held and
the existing wake continued. The baseline timed out in that test. The
direct delivery suite passed all 31 default database tests and all 19
disposable PostgreSQL 19 tests after the fixture synchronization.

Keep 250 ms. The coalesced path added about one millisecond at p95 on each
backend and preserved the response and lookup states. The largest candidate
sample used 4.5% of the wait budget. These measurements cover a local Server
and local databases. The results depend on the machine, database, and
network conditions.

### Revisit conditions

Repeat the same held-gate checks when changing the runner, write-slot
ownership, or shutdown ordering. Repeat the same time samples with retained
Ledgers and representative network delay if uncontended dispatch approaches
the reply budget.
