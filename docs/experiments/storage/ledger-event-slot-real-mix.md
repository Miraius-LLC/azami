+++
date = "2026-12-21"
topic = "storage"
trial_kind = "memory"
title = "Shrink Ledger Event slots on a mixed Team history"
status = "Adopted"
reason = "Boxing rare Start facts reduced slot size from 768 to 592 bytes and saved 14.84 to 15.12 MiB in the mixed PostgreSQL fixture."
revisit_when = "Use matched Linux A/A and A/B samples, preserving cold and warm response costs and full replay results."
+++

# Ledger Event slots on a mixed Team history

## Preregistration

Use `4ed5798d` as the baseline. Inspect Rust layouts first. Move only
rare large seating or start payloads out of the inline transition
slot. Keep the persisted format and ordering, current seat checks,
wait proof bytes, and error classification. Separate the effect from
the decoded-vector capacity change.

Use a synthetic PostgreSQL 19 Ledger with 29 Teams, 20 ended Teams,
about 93,000 Events, and one Team around 45,700 Events. Match the
aggregate Event kind counts using valid legacy deliveries, Message
facts and notices, and Task issue/report/close histories. Use fixed
synthetic payload lengths, no production payloads, and no model calls.
Record any omissions and the actual generated mix before comparing.

Compare identical logical histories per process on Linux x86-64.
Record cold and warm Team reads, process RSS and anonymous RSS,
decoded Event counts, and cache occupancy. Run an A/A repeat for
baseline variation and two ordered crossover pairs if the shared
window permits. After each cold/warm phase reuse the same workload
inputs and record response digests, elapsed operations, load,
incomplete runs and excluded samples. Use the shared execution
queue outside the other memory measurements. Keep only a candidate
that saves live memory beyond A/A variation without a warm/cold
latency regression beyond observed baseline variation or a
behavior change. This trial cannot assign the whole deployment RSS
to the same allocation owners.

## Allocation priorities

The reported approximately 502 MiB is a deployed process observation.
There is no matched live allocator attribution for that process, so
the four-way RSS accounting is currently **502 MiB unassigned**.
This is not an estimate of waste. The 80,000-Event macOS fixture and
the mixed Linux fixture measure different processes and cannot be
subtracted from the deployed total.

### Remove waste

| Owner or field | Measured or estimated size | Removal condition |
| --- | ---: | --- |
| Unused vector capacity | The earlier synthetic macOS fixture freed 38.47 MiB of live allocations with a 0.09 MiB immediate RSS change | The separate capacity change can remove slots without changing retained Events or read work. Keep it outside this comparison. |
| Inline space reserved for rare start facts | Linux baseline is 768 B per slot, of which the transition occupies 376 B. Moving the two start payloads out of line targets 176 B per slot, or 15.61 MiB at 93,000 occupied slots before the small allocation for each start. | Compare exact answers and cold/warm costs. The serialized events and historical consumers are unchanged. |
| Repeated strings | For 93,000 Events, one repeated Team ID per row at an assumed 20–40 bytes is 1.77–3.55 MiB of raw character bytes before allocator rounding and the cost of sharing. Per 14,000 Delivery Events, a repeated 16–48 byte field accounts for 0.21–0.64 MiB. Some strings distinguish different Delivery epochs and cannot share. | Measure actual repetition. Reuse existing ownership or share within a Team. Do not add an independent lifetime cache for these strings. |
| Fields not read from committed Events | For example, the decoded actor's `expected_placement_event` is always absent. Its 24-byte descriptor would occupy up to 2.13 MiB of 93,000 slots on this target. | This field is still a write precondition. Measure the actual slot difference before separating stored and command provenance, and keep authorization and replay semantics. Do not add the estimate to any measured RSS saving. |
| Freed allocator pages that remain resident | The earlier fixture observed a 37.56 MiB mapped-minus-live gap, which includes address space and cannot be counted as resident waste. The Linux retained amount is unknown. | Compare Linux live allocations and anonymous RSS after an identical workload drains. A distinct allocator treatment must preserve read and write latency. |
| Finished Teams and terminal delivery bookkeeping | Ended Teams are preferred eviction victims under weight pressure, but can remain below the cap. The count of recently cached ended Events is unknown. Each 1,000 ended Events actually resident would account for 0.73 MiB of baseline occupied slots or about 0.56 MiB after the start-payload change. Other terminal-key counts are unknown. | Preserve late Receipt reads and complete history. Dropping an ended prefix that is still read restores a cold replay. Remove terminal keys only when durable evidence retires their responsibility, and measure those counts separately. |

### Keep needed capacity

- The shared Team projection and its Event chunks keep warm reads
  from fetching and decoding tens of thousands of committed Events.
- Current seat, cursor and Delivery facts preserve access boundaries,
  idempotency, and late Receipt behavior.
- Open Worker channels, a small database connection pool and bounded
  admission state avoid reconnect, handshake and authorization churn
  on every operation.
- The durable Ledger remains the authority for visibility,
  credential revocation and retained content.

### Consider adding capacity after removing waste

An index over already retained facts could keep the last placement or
Report positions without repeatedly scanning the in-memory chunks.
An illustrative maximum of one 8–16-byte position per Event is
0.71–1.42 MiB for 93,000 Events before any key or allocation overhead.
It removes **zero SQL statements** and up to a full in-process scan
for each covered operation. The actual CPU and end-to-end savings
are unknown. Add only the indexes whose measured work clears A/A
variation, and keep eviction coupled to the same history.

A Worker display-name view containing 512 entries at an assumed
100–300 bytes each costs about 0.05–0.15 MiB before map overhead and
could save one SQL statement per Team show. It would have to remain
coherent across servers and registration changes. With current
ownership, keep that SQL and use the measured database round-trip
distribution before considering this trade. No added memory is
recommended from the evidence so far.

## Mixed PostgreSQL results

The Linux x86-64 development host had 32 logical CPUs. The test
process used Rust 1.100.1, the debug test profile with debug
information disabled, and loopback PostgreSQL 19.0 in a fresh
cluster. The runner acquired the shared queue with no other job
registered. Observed one-minute loads ran from 2.08 to 2.28. The
initial build stopped before any sample because the fixture needed
explicit ID imports and the project's hex encoder. The corrected
build and six processes completed. Cold means a fresh Storage cache
in each process. PostgreSQL and OS file caches stayed warm from seed
and prior reads. HTTP, TLS, a release binary and Worker traffic are
outside these measurements.

The fixture produced 92,229 Events across 29 Teams. The largest Team
had 45,940 Events. The nine measured active Teams held 86,069 Events.
The 20 ended Teams held 6,160 Events and participated in the untimed
correctness check. The ten target counts matched except for 14,045
binds versus 14,046. Start, seat and end facts supply the remaining
rows. Exact counts and mean persisted transition bytes by kind are
in the samples. Message payloads outside this history path are not
seeded. Reports and Task fields use fixed synthetic strings. The
fixture does not reproduce every historical variant or deployed
payload size.

RSS is from Linux `VmRSS` and `RssAnon` after the nine initial reads.
Read timings are in milliseconds, with nine cold reads and 144 warm
reads in each process. The largest Team was read first. Each warm
and cold read counted one application history statement. Each arm
decoded 86,069 Events during the nine cold reads and zero during all
warm reads. The ordered Event digest and full replay comparison
matched for every process and all 29 Teams.

| Pair | RSS (MiB) | Anonymous RSS (MiB) | Cold median (ms) | Largest cold read (ms) | Warm median / p95 (ms) |
| --- | ---: | ---: | ---: | ---: | ---: |
| A1 → A2 (A/A) | 133.58 → 132.99 | 116.28 → 115.69 | 48.255 → 47.828 | 640.143 → 631.451 | 0.415 / 0.526 → 0.400 / 0.485 |
| A3 → B1 | 133.69 → 118.57 | 116.40 → 98.74 | 54.445 → 49.396 | 650.522 → 660.338 | 0.420 / 0.539 → 0.427 / 0.538 |
| B2 → A4 | 119.04 → 133.88 | 99.24 → 116.59 | 49.849 → 54.469 | 646.384 → 633.944 | 0.436 / 0.596 → 0.422 / 0.596 |

`LedgerEvent` is 768 → 592 B and `RunTransition` is 376 → 200 B.
That is 14.45 MiB less occupied slot space at 86,069 Events, excluding
the 29 small start allocations, allocator rounding and any unused
vector capacity. The two pairs saved 14.84 and 15.12 MiB of process
RSS, and 17.35 and 17.66 MiB of anonymous RSS, beyond the 0.59 MiB
A/A difference. The cache's estimated weight fell from 210.57 to
181.68 MiB. That accounting charges twice the inline slot size and
is not an RSS measure. The measured RSS savings do not allocate a
share of the deployed 502 MiB total, and the change could also alter
how many Teams fit under the same weight cap.

All 6,160 ended-Teams slots would account for 4.51 MiB of occupied
slot space in the baseline and 3.48 MiB in the candidate if held at
once. Both figures omit unused capacity, heap fields, projections
and allocator behavior. The measured warm RSS above held nine active
Teams. No deployed ended-prefix residency or headroom was measured.

**Decision: adopt `2b280813`.** Warm p95 stayed within paired baseline
variation and the cold median improved in both comparisons. The
largest cold read took 9.816 and 12.440 ms longer, compared with
8.692 ms between the registered A/A pair and 19.071 ms across all
four baseline processes. The initial recommendation was to hold for
another cold comparison. The integration decision accepted the
observed cost of less than 2% on a roughly 640 ms cold load, against
14.84–15.12 MiB of warm RSS savings and one net product line. The cold
cost occurs on materialization, rather than on each warm invocation.
An optimized Server comparison was waived. The layout result is
architecture and compiler dependent. The process RSS and timing
describe this Linux allocator, workload, profile and cache state.

The [Linux compiler layout extract](fixtures/ledger-event-slot-real-mix/layouts.txt)
has SHA-256 `04128098204fbd085c502b97f052ba32a5388ac3ee1bd4ddca71d18646132769`.
In historical verification, 87 focused tests passed, including SQLite
compatibility checks. The all-target check and Clippy passed.
