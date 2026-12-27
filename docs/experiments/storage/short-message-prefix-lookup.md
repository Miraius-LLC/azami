+++
date = "2026-12-27"
topic = "storage"
trial_kind = "diagnosis"
title = "Bound short Message prefix lookup on PostgreSQL"
status = "Adopted"
reason = "PostgreSQL 19 used the existing command index with at most two prefix candidates. Both reads returned the same expired metadata in one lookup statement."
revisit_when = "Compare the exact read and short prefix read on the same 30,003-row PostgreSQL 19 fixture. Require one lookup statement, an indexed range, at most two candidates, and identical authorized results."
+++

# Short Message prefix lookup on PostgreSQL

## Preregistration

The exact-ID control and short-reference candidate are both from
`b6eb34c4a`, in
[the Message read](../../../packages/storage/src/ledger/messages.rs#L1521).
This is a comparison of two live lookup paths, with no historical binary
or product build. The synthetic 30,003-row workload repeats the previous
SQLite probe. Use the two product table definitions, omit unrelated
foreign keys, and analyze both tables. Keep the same endpoint and
expired target for both reads. The pass criteria are one lookup statement
per read, an indexed prefix range emitting one candidate for a unique
prefix and two at the collision limit, one identical authorized metadata
row without a body, and no result row for a collision. A sequential
Message scan or any output mismatch blocks accepting the comparison.
Latency is descriptive, with no independent speed threshold.

Use one connection on the macOS runner's two-vCPU, 2 GiB Linux VM, an
isolated PostgreSQL 19 container without a network or host volume, and a
single transaction. Warm both prepared statements five times. Run
20 exact/exact pairs, then 30 exact/short pairs with alternating order,
without concurrency. Record PostgreSQL EXPLAIN JSON execution time in
milliseconds, which is executor time for one lookup excluding preparation,
transaction setup, network and CLI latency. Also collect untimed plans
before and after warm sampling, plus result rows. Treat plan, result or environment failures as failures
or stops, and release the shared slot within two minutes. Yield the slot
if other work queues before the measurement.

## Conditions

Apple M1 Max macOS 27.3 runner, PostgreSQL 19.0 (Debian 19.0-2.pgdg13+1)
on arm64 in the preregistered two-vCPU, 2 GiB disposable VM. The
container image identifier was
`sha256:a3b48114862b375a73475637947e96ac529f8833eb805f85e9b3c7257e5f03e8`.
The host load averages at acquisition were 7.44, 7.50 and 7.12. The
preceding shared check had released the slot; other host activity was not
isolated. The fixture used database collation `en_US.utf8`
and `plan_cache_mode = auto`. One of the two colliding identities had
expired at the read timestamp. There was no product binary in this trial.

Run the [SQL fixture](short-message-prefix-lookup.sql) in a fresh
PostgreSQL 19 database:
`psql -X -v ON_ERROR_STOP=1 -f short-message-prefix-lookup.sql`.
The fixture starts a transaction, creates synthetic tables and rolls it back.
Use the CSV sections of the result for percentiles, with linear
interpolation over the sorted observations. Setup is outside the timing.

## Results

The earlier SQLite fixture recorded one lookup statement for either ID,
one metadata row per authorized read with the body expired, and no final
row for a collision. It used the unique index with one and two candidates.
No comparable latency samples were retained. The original log is available
from the maintainers (SHA-256
`6fbcb88e37f770b440d5824de3ef1a51fdc5ce2c8997f23d42eb6d0e770e5cd2`).

The earlier PostgreSQL attempts yielded no query count or timing. One
disposable VM exceeded the Unix socket path limit, a subsequent launcher
stopped before opening the database, one attempt was canceled during VM
startup, and another reached its queue deadline before startup. The
restricted originals are available by their SHA-256 digests:

- Socket path rejection (`25b77ce25071ec8552c7e3aed680aa4e4f84a3af2e52315799bd227485717095`).
- Launcher failure (`a74218840e50afa6a5aa411589d7aceb4f1490f418cac24efb111c92602ce833`).
- Canceled startup (`352d299a34d099d1bbe8dc67085fdb761a6badda5565ccf94a8d4e2b9746cdda`).
- Queue deadline (`4f893879f356cf110db84de22a890510a6af56c7801b04e0c0da4c454c086566`).

PostgreSQL returned the same metadata row with a null body for the exact
and unique short reads. The ambiguous prefix returned zero rows despite
one candidate having an expired body.

| Lookup | Statements | Message index probes | Prefix candidates | Result rows |
| --- | ---: | ---: | ---: | ---: |
| Exact ID | 1 | 1 | N/A | 1 |
| Unique short ID | 1 | 2 | 1 | 1 |
| Ambiguous short ID | 1 | 1 | 2 | 0 |

Both prepared custom and warmed generic plans used
`azami_messages_command_id_key` on the Message table. The prefix used an
index-only range and a two-row limit. No full Message-table scan was
observed. These are lookup statements, excluding transaction and caller
setup. On a short collision the exact-ID index stage had zero searches.

| Series | Samples | Min (ms) | p50 (ms) | p95 (ms) | p99 (ms) | Max (ms) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| A/A exact, left | 20 | 0.008 | 0.0090 | 0.02470 | 0.03534 | 0.038 |
| A/A exact, right | 20 | 0.008 | 0.0085 | 0.01205 | 0.01281 | 0.013 |
| A/A right minus left | 20 | -0.026 | 0.000 | 0.00020 | 0.00324 | 0.004 |
| A/B exact | 30 | 0.008 | 0.008 | 0.00955 | 0.01497 | 0.017 |
| A/B short | 30 | 0.016 | 0.016 | 0.02165 | 0.03081 | 0.034 |
| A/B short minus exact | 30 | 0.002 | 0.008 | 0.01255 | 0.02152 | 0.025 |

All scheduled pairs completed after five warm-ups per reader. No
samples were excluded. The small-sample percentiles are descriptive.
The SQL shapes and row bounds were observed at this collation.
Timing depends on the machine and load.

The shared slot was held for 36 seconds after 1,264 seconds of queue
wait. The command exited 0. The container, temporary VM profile and
Docker context were removed before the slot was released.

- [SQL input](short-message-prefix-lookup.sql), SHA-256 `0ee455cb4a1ee4bca1969657ab6a3d9e867aeaa3fa8e318720057bd1dbd0c326`
- [PostgreSQL output and raw samples](short-message-prefix-lookup-results.txt).
  Trailing display padding was removed for publication. The original is
  available from the maintainers (SHA-256
  `aff72e7f76f80f2cc1955627f07243da2662c1f5d6b05c81befb1a09ab410a06`).
  The published copy has SHA-256 `365aa3b0303bbff2bc02816df41589da0ad11508863662f45abeee57092ef512`.

## Decision

Keep the indexed prefix lookup. Its extra index probe preserves
Ledger-wide uniqueness without adding another lookup statement. This
fixture qualifies query shape and retained identity behavior on
PostgreSQL 19. It does not establish CLI latency, a throughput effect,
or a portability claim for other collations.

## Revisit conditions

Repeat the same indexed exact/prefix comparison if the query predicate,
index, or deployed collation changes, or the observed plan stops bounding
the candidate scan.
