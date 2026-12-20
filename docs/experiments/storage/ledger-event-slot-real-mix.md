+++
date = "2026-12-21"
topic = "storage"
trial_kind = "memory"
title = "Shrink Ledger Event slots on a mixed Team history"
status = "In progress"
reason = "Compare variant layout and isolated Linux memory under the observed mix of legacy delivery, Message and Task Events."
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
