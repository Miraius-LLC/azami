+++
date = "2026-12-27"
topic = "storage"
trial_kind = "latency"
title = "Check seat presence for a missing Team without replay"
status = "Adopted"
reason = "The current-seat lookup returns the same presence result without decoding Events. With 37,700 extra Events it cuts the SQLite median from about 314 ms to 0.22 ms and the PostgreSQL median from 191–194 ms to 1.02 ms."
+++

# Check seat presence for a missing Team without replay

## Preregistration

Compare the legacy seat-presence check and the current-seat projection
inside the same read-only Ledger snapshot. Use disposable SQLite and
PostgreSQL 19, a fixed seat, and the same Ledger before and after adding
37,700 inert Message facts. Warm both checks, then run 40 observations
per arm and fixture length. Bracket each current-seat read with two
legacy reads and alternate their A/A labels. Record the median and
nearest-rank p95 and the Event statements and decoded rows. Also verify
the return value and zero history reads at the real storage entry point.
Timing starts at the first SQL call for seat presence and includes SQL,
row transfer and decoding. It excludes CLI, transport, authentication,
name resolution and transaction acquisition. Adopt if the result stays
the same and the missing-name presence check stops decoding Events at
either size. This uses the existing transactional projection and needs
no migration. The earlier current-row trial changed more read and write
paths, including a draft Task projection. Its PostgreSQL p95 is not a
baseline for this lookup.

## Conditions and verification

- Baseline source `712603225443c5ac61c7b8cf547e29d18951d66c`.
  The candidate uses the existing `azami_delivery_seats_by_node` index's
  Node and pane key, filters by session, and compares the normalized binding
  with the same window rule as the existing seat discovery.
- Apple M5 Pro, 18 logical CPUs, Darwin 27.3.0 arm64, Rust 1.100.1, locked
  dependencies, unoptimized test profile with debug information disabled.
  SQLite ran on a disposable local file. PostgreSQL 19.0 ran via loopback
  in a disposable local Linux VM container with a one-CPU limit. No
  production Server, Worker, windows, settings or Ledger were used.
- The shared queue admitted the measurement after 41 seconds. Its
  starting load averages were 25.20, 27.81 and 26.90. Other workloads were
  present. All arms used the same snapshot at each history size. Use A/A
  spread and treat the percentiles as descriptive for this load.
- Both baseline regression tests failed as intended with one history
  statement and two Event rows, against expected zero. Candidate discovery
  tests reported SQLite 7 passed and 10 ignored, targeted PostgreSQL
  presence 1 passed, and PostgreSQL discovery 1 passed. The candidate
  tests cover empty and ended seats, a different session, a committed
  move, pending window identity, and rejection of invalid Worker credentials.
- The native PostgreSQL setup lacked the Server executable. The first
  container probe reached its port before PostgreSQL was ready. The first
  SQLite test build needed fixture borrows corrected. The first candidate
  test exposed a pending-seat fixture that had not registered a Ledger
  reader. The first timing build referenced a macro out of scope. Those
  attempts produced no timing samples and are retained privately. The
  successful timed run passed both cases with no sample exclusions.
- The [timing fixture patch](fixtures/missing-team-seat-presence/paired-seat-presence.patch)
  applies at `90d3bec23bcf83ced51e0e1ed3220c05c8e74b65`, before the
  replay comparator was removed from the active tests. Run
  `cargo test --locked --jobs 2 -p azami-storage --features test-fixtures --lib seat_presence_latency_trial -- --ignored --test-threads=1 --nocapture`
  with the disposable PostgreSQL test service configured. The patch is
  used only for the experiment. The disposable cluster and files were
  released after the run.

## Results

Forty measured samples per arm and size, after one warm sample per arm.
The p99 column is the maximum at this sample count. The Event rows column
counts decoded rows returned for replay and excludes rows in the seat
projection. The legacy path uses one history query per sample and the
current path uses one seat query with zero history queries.

| DB | Extra Events | Arm | Samples | Median ms | p95 ms | p99 ms | Event rows |
| --- | ---: | --- | ---: | ---: | ---: | ---: | ---: |
| sqlite | 0 | legacy-a | 40 | 0.068 | 0.092 | 0.110 | 2 |
| sqlite | 0 | legacy-b | 40 | 0.068 | 0.105 | 0.116 | 2 |
| sqlite | 0 | current | 40 | 0.077 | 0.102 | 0.113 | 0 |
| sqlite | 37,700 | legacy-a | 40 | 313.926 | 435.449 | 468.873 | 37,702 |
| sqlite | 37,700 | legacy-b | 40 | 314.552 | 393.900 | 441.782 | 37,702 |
| sqlite | 37,700 | current | 40 | 0.220 | 0.330 | 1.855 | 0 |
| postgres | 0 | legacy-a | 40 | 0.470 | 0.611 | 0.695 | 2 |
| postgres | 0 | legacy-b | 40 | 0.444 | 0.830 | 2.390 | 2 |
| postgres | 0 | current | 40 | 0.379 | 0.612 | 0.655 | 0 |
| postgres | 37,700 | legacy-a | 40 | 194.311 | 240.367 | 269.275 | 37,702 |
| postgres | 37,700 | legacy-b | 40 | 191.263 | 233.983 | 278.257 | 37,702 |
| postgres | 37,700 | current | 40 | 1.020 | 2.812 | 7.968 | 0 |

The [normalized samples](fixtures/missing-team-seat-presence/samples.tsv)
retain the warm observation as sample zero. SHA-256
`39071eb56f2b7a7cc80fbb1bef010f02bf1aa3c9f9c0868c8cf3659970bec091`.

## Decision

Use the transactional seat projection for the existence check. The two
long-history legacy medians differ by less than 1 ms on SQLite and by
about 3 ms on PostgreSQL. Both differences are small relative to the
observed reduction. The two-Event fixture shows no meaningful absolute
gain. The measured time is the seat-presence stage, so these values do
not estimate end-to-end CLI latency. No schema, index, authorization,
retry, or public interface changes are needed.

## Storage replay inventory

The audit followed calls that stream or decode whole Team histories,
current-history cache entry points, and SQL that selects Event rows.
A history query can exclude unrelated Teams and still read every Event
in a selected Team. Current seat rows carry the active binding and its
placement. They do not include Task state, actor authority, the earlier
placement, or Receipt history.

| Storage path | What the read supplies | Disposition |
| --- | --- | --- |
| `ledger/member_entry.rs`, missing explicit Team | Active seat presence when the selected Team yields no placement | Use the same indexed binding lookup as seat discovery, including exact session and pending window identity |
| `ledger/member_entry.rs`, selected-Team Prepare, Member proof, status and wait | Placement revision, actor authority, ended-Team exception, Task selection and output; some reads use a committed prefix | Keep the history read. A seat row lacks these facts and a missing named Team still follows the same rejection path |
| `ledger.rs` and `ledger/member_entry.rs`, Team directories | Active Teams, creator/owner scope, coordinator status and directory output; seated reads can reuse committed snapshots | Keep the history read. The seat projection does not cover unoccupied Teams or creator scope |
| `ledger/team_names.rs`, rename placement and name lookup | Rename verifies current coordinator Role and binding; named status reads the selected Team | Keep the history read. Point reads need a separate coordinator authority proof, and the name lookup returns history |
| `ledger/reconnect.rs`, stale-seat candidate and recorded retry | Initial candidate selection reads current bindings, then a write validates the old placement and transition. Recorded retries match the original actor, rebind Event and current placement | Keep the history read. Qualify the candidate phase separately before changing command-recovery semantics |
| `ledger/rebind.rs`, `continuation.rs` and `managed_restart.rs` | Lineage, original and current placements, affected occupants, replacement authority and outstanding work | Keep the history read. The write and recovery checks need more than seat presence |
| `ledger.rs` and `ledger/seating.rs`, write and command-result reads | State needed to validate a new transition or replay the original command boundary | Keep the history read. Current seats cannot reconstruct a past result |
| `ledger.rs`, `ledger/recovery.rs` and `ledger/messages.rs`, Delivery reservation/reoffer and Message replay | Attempt and generation, cancellation, FIFO ordering, outcome and Receipt evidence; current Message placement reads already use the projection | Keep the history read. A seat row cannot determine whether input may already have happened |
| `ledger/writer_history.rs` and low-level Event readers | Cached prefixes and suffixes with whole-history fallback, or explicit ordered Event results | Keep these readers for callers that need history |

The remaining callers that start from current occupancy or placement
can use the seat projection as a candidate source. Replacing their
authority, output, or replay checks requires a separate change.
