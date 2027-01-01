+++
date = "2027-01-01"
topic = "application"
trial_kind = "latency"
title = "Read a Task's Reports in one Ledger view"
status = "Adopted"
reason = "Task read authorizes and reads Report bodies in one transaction instead of two. The paired median saving was 2.288 ms on PostgreSQL 19 and 0.159 ms on SQLite."
+++

# Read a Task's Reports in one Ledger view

## Preregistration

Task read opened one Ledger view to select Report metadata and another
to read the bodies. Each view loaded the Member snapshot, authorized the
caller, and confirmed the live seat. The candidate selects metadata and
reads bodies in one view through `Storage::with_report_bodies_history`
([member_entry.rs](../../../packages/storage/src/ledger/member_entry.rs)),
called by `read_selected_task_reports`
(`packages/application/src/run_reads.rs:765`).

Each sample times five warm `read_task_reports_with_entry` calls for a
Task with four Reports behind 64 Messages. Collect 25 A/A and 25 A/B
pairs per database, alternating the order in each pair, with one fresh
process per sample and three warm-up reads. Adopt if the read
transactions, Member snapshots, authorizations, and live seat checks each
fall from two to one, and the median paired saving is positive on both
databases and exceeds the absolute A/A median difference. Keep failed
samples and stop on the first one. The p95 of 25 samples is descriptive.

## Conditions

The baseline is `549804fd2` with the same test-only counters. The
candidate is the commit that adds this record. Both are debug Rust test
binaries (rustc 1.101.0), run one at a time on a shared Apple M1 Max with
macOS 27.3. The one-minute load was 7.46 at the start and 7.33 at the
end. SQLite used a local file. PostgreSQL 19.0 ran in a disposable ARM64
guest with two CPUs and 3 GiB of RAM. Per-core use was not recorded.
The binary SHA-256 values were `d3f82692747612c422da8ab93945cdb84dddae27e32f20d993c643401b554801`
(baseline) and `332c999378c7e9ff393254c5c1e40b22d6f0be3ef4771ec7df10f57c934d65b8`
(candidate).

The timed [probe](fixtures/task-read-single-view/probe.patch) applies to
the candidate. The count check stays in the test suite:

```sh
cargo test --locked -p azami-application --lib task_read_uses_one_read_transaction
```

Add `-- --ignored` and the [disposable PostgreSQL
setup](../../development.md#continuous-integration) for PostgreSQL.

## Results

Times are milliseconds per read. All 200 samples completed and returned
the same four Reports.

| Database | Cohort | First arm p50 / p95 | Second arm p50 / p95 | Paired saving p50 | Pairs faster |
| --- | --- | ---: | ---: | ---: | ---: |
| SQLite | A/A | 0.464 / 0.533 | 0.439 / 0.692 | 0.005 | 14 of 25 |
| SQLite | A/B | 0.491 / 0.737 | 0.319 / 0.478 | 0.159 | 25 of 25 |
| PostgreSQL 19 | A/A | 5.603 / 6.167 | 5.506 / 6.200 | -0.056 | 11 of 25 |
| PostgreSQL 19 | A/B | 5.459 / 6.540 | 3.163 / 4.000 | 2.288 | 25 of 25 |

Before the change, the count check failed on both databases:

```text
read_task_reports_with_entry (reads, member_snapshots, authorizations, confirm_live)
  left: (2, 2, 2, 2)
 right: (1, 1, 1, 1)
```

In the seated CLI check on PostgreSQL 19, which excludes history ranges,
`task read` fell from 10 statements and four transactions to eight and
three. A `task wait` that returns a Result fell from 12 and five to 10 and
four, and one with a continuation from 14 and six to 12 and five.

[Raw samples](fixtures/task-read-single-view/samples.tsv) SHA-256
`c60ad1ec1ee49404d6ad26e95d018d67efc2f1fb86d40f75975d8727a51693dc`.

## Decision

Adopt the single view. The metadata, authority, and bodies now come from
the same snapshot, and the live seat is confirmed after the bodies are
read. The same test checks that a seat failure still takes precedence
over a denied caller, that a rejected Worker credential or stale
placement stops before the seat check, and that an unauthorized Member
receives no body.

A targetless `task wait` keeps its separate recheck before reading the
body, and the test pins its two transactions. When a proof is consumed by
the read, the bodies are now read inside that writer transaction. The
counts do not depend on the machine. The times do, and they exclude the
CLI, Server RPC, and network.

## Revisit conditions

Repeat with the same fixture if Report bodies grow enough to hold the
writer noticeably longer, or if Task read starts opening another view.
