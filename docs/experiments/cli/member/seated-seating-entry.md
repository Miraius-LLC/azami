+++
[[trials]]
date = "2026-12-24"
topic = "cli"
trial_kind = "latency"
title = "Reuse the Formation connection for seated Member changes"
status = "Adopted"
reason = "Seated changes used one connection and two RPCs, and median PostgreSQL exchanges fell from 108 to 47 for add and from 86 to 34 for move and delete."
anchor = "results"
+++

# Shared Formation entry for Member add, move, and delete

> Historical fixture source at `0f062f052`: [`docs/experiments/cli/fixtures/postgres-command-round-trips`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/fixtures/postgres-command-round-trips).

## Preregistration

Compare the seated coordinator's CLI path at baseline
`f0ca1c9adcaed697567f5850a9d498d2e2b17fe5` and candidate
`c42387559b31db1565a1f72e6ba4c828b9bee2d1`. Require one physical
Server connection, two successful RPCs, and fewer PostgreSQL exchanges
for each fresh write. Preserve the authority, current-plan revision,
destination observation, unresolved input, and delivery checks. Compare
elapsed CLI wall time separately as a descriptive result. Stop a cohort
at its first failed command and retain the failure.

Use the [PostgreSQL command census fixture](../fixtures/postgres-command-round-trips/README.md)
with a fresh disposable database per cohort, six Roles and two initial
seats, a synthetic Worker and terminal observations, and production
Server RPC handlers. Run only the three seating commands from its
scenario in this order:

1. `azami --json member add helper-3@work-c --team run:member-cli`
2. Move the added Member to Role `helper-4` using the measured revisions' positional Role assignment.
3. `azami --json member delete <added Member ID> --team run:member-cli`

The current CLI spells step 2 as
`azami --json member move <added Member ID> --role helper-4 --team run:member-cli`.

Exclude one warm-up round and 20 measured rounds per cohort.
Use the same debug build profile and instruments, with one CLI child at
a time. Count physical connections at the connector and RPCs at HTTP
dispatch. Attribute PostgreSQL Query/Sync cycles to command spans and
cross-check them against the wire proxy and PostgreSQL statements.
Take elapsed time from before the CLI spawn to its exit, excluding
the proxy's sample markers. Summarize each metric with a median and
nearest-rank p95. Keep host load and elapsed time with each cohort.

## Starting path

The [published census](../postgres-command-round-trips.md#results) had
four connections and nine RPCs for all three commands.

| Connection | RPCs in order |
| --- | --- |
| 1 | `Handshake`, `DiscoverMemberSeats` |
| 2 | `Handshake`, `PrepareMemberCredential`, `ExchangeMemberCredential` |
| 3 | `Handshake`, `ReadPickerView` |
| 4 | `Handshake`, `ApplySeatingPlan` |

The old [Worker registration lookup](../../../../packages/storage/src/workers.rs#L8)
ran eight times per command in that census. The indexed
[Team Event range](../../../../packages/storage/src/ledger.rs) ran nine
times for add and eight each for move and delete. With an explicit
Command ID, a missed historical lookup was also followed by another
seating projection read to build the preview.

[The candidate CLI entry](../../../../apps/azami/src/formation_entry.rs)
uses an enrolled Worker connection to prepare the current coordinator's
seat and view together. Execute uses the writer's admission history for
its seating projection. The writer still looks up the Command ID,
consumes the scoped proof, verifies seating revision and target
eligibility, and checks unresolved delivery input. The optional
historical lookup remains available with an explicit Command ID.

## Results

All matched A/B/A cohorts used PostgreSQL 19.0, Linux x86_64 with
32 logical CPUs, Rust 1.100.1, Bun 1.5.0, debug builds, and the shared
resource queue. Background activity outside the queue was
uncontrolled. The fixture runs on loopback, without VM isolation.
Each cohort completed three warm-up calls and 60 measured calls.

The matched run recorded 189 successful calls, including nine warm-up
calls. The one-minute load at start and end was 3.83 to 3.68 for the
baseline, 3.68 to 3.39 for the candidate, and 3.39 to 3.28 for the
baseline control. The host used an AMD Ryzen 9 9955HX.

| Command | Baseline wall p50 / p95 (ms) | Candidate wall p50 / p95 (ms) | Baseline control wall p50 / p95 (ms) |
| --- | ---: | ---: | ---: |
| Member add | 80.69 / 125.99 | 43.69 / 55.04 | 88.77 / 109.13 |
| Member move | 69.99 / 92.37 | 35.88 / 47.49 | 76.86 / 113.28 |
| Member delete | 67.81 / 99.24 | 35.67 / 46.62 | 74.07 / 88.94 |

| Command | Baseline PG exchanges p50 / p95 | Candidate PG exchanges p50 / p95 | Baseline control PG exchanges p50 / p95 |
| --- | ---: | ---: | ---: |
| Member add | 108 / 117 | 47 / 65 | 108 / 117 |
| Member move | 86 / 86 | 34 / 35 | 86 / 86 |
| Member delete | 86 / 86 | 34 / 37 | 86 / 86 |

Every baseline call used four connections and nine RPCs. Every
candidate call used one connection and two RPCs, Prepare and Execute.
Worker-registration SELECTs fell from eight to three per invocation.
The Team range SELECT fell from nine for add and eight each for move
and delete to one per command. A separate bounded Team suffix SELECT
ran once per command on both revisions. The connection and RPC counts
follow the route. Wall time and PostgreSQL synchronization counts may
vary with load, statement preparation, and database connection reuse.

| Instrumented binary | Baseline SHA-256 | Candidate SHA-256 |
| --- | --- | --- |
| CLI | `00c132a038643937068eba3507ecc1a1331e686e0f4accb5f90860688492513f` | `1dc74d932f6bbeb4322ba9c3b56230503df6c147cec61048d9fae7fb3614748a` |
| Server fixture | `d224f2938e916686317daff6bae461e94ffb3315dcf8794d268576f77958f924` | `b7fe6f133115273afea83bf564e1a59c479cd81f66550ebc0983fa011def81fc` |

The repository retains [samples](../fixtures/seated-seating-entry/samples.tsv),
[repeated SELECTs](../fixtures/seated-seating-entry/selects.tsv), and
[checksums](../fixtures/seated-seating-entry/SHA256SUMS). The
[original digests](../fixtures/seated-seating-entry/ORIGINAL-SHA256SUMS)
cover the command, wire, and PostgreSQL logs. The full logs stay in the
isolated experiment's evidence directory.

The comparison was repeated on `3f6fd07937bd560dd95d2770b0bc7a637ce44a8c` after restoring lost-reply reconciliation. The later `d047cea78` pins the same Team when the Team selector is inferred. All timed commands supplied an explicit Team ID, and the inferred selector was outside the measured workload.

Two disk-backed attempts hit the product deadline after issuing a
seating write. The first baseline attempt stopped at round 19 add.
The candidate stopped at round 04 delete, after PostgreSQL logged its
COMMIT. Another baseline cohort completed all 20 rounds. A first
candidate build also stopped in warm-up because its normalization
misclassified the regular move intent. That error was corrected before
the pinned candidate comparison. The matched comparison keeps the
fixture and logging on a disposable RAM-backed filesystem to reduce
disk stalls. It cannot characterize durable production write latency.

## Decision

Adopt the shared route for its lower connection, RPC, and SQL counts.
The wall-time results describe the RAM-backed fixture and its observed load.

## Revisit conditions

Repeat under the same fixture with real storage when comparing latency
on a production-like deployment. Compare connection, RPC, and
PostgreSQL counts independently of host timings.
