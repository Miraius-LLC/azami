+++
date = "2026-12-15"
topic = "storage"
trial_kind = "diagnosis"
title = "Scope enrolled Team creation occupancy reads"
status = "Adopted"
reason = "With 32 closed Teams, both backends return 4 events for replay instead of 104. A PostgreSQL CLI create still uses 44 application SQL exchanges."
+++

# Enrolled Team creation occupancy reads

## Preregistration

Compare the full-history occupancy read at `7ed20fe4` with the candidate's
active Team and pane filter. Use an identical fixture on SQLite and local
disposable PostgreSQL. Start with four live Teams, of which two held one of
the candidate pane pairs. Add 32 closed Teams whose old seat matched a third
candidate. Count history statements, Teams and event rows delivered for
replay. Adopt if no closed or unrelated Team is returned, live occupancy
agrees with the fixture, and each nonempty check still uses one statement.

Run each database and population once with the same rows for both queries.
The baseline fixture calls the previous history query and replays its
results. The candidate uses its actual query. The separate CLI fixture
counts application SQL statements and successful transaction boundaries for
the first unseated Team creation. It excludes fixture setup, pool
housekeeping and transport protocol overhead. Count each logged COMMIT and
the corresponding BEGIN, which SQLx does not log. Use a separate empty
PostgreSQL database for the same CLI test at each revision.
These deterministic checks do not estimate wall-clock variation or physical
network round trips. A failed fixture is recorded and diagnosed before
counting results.

## Conditions

- Baseline: `3f590168` (the existing occupancy code at `7ed20fe4` with the
  updated Team naming test base integrated). The baseline checkout received
  only the CLI fixture's SQL counter.
- Candidate: `0392993c`, with the read in
  [enrolled_seats.rs](../../../packages/storage/src/ledger/enrolled_seats.rs)
  and the controlled fixture in
  [member_discovery_tests.rs](../../../packages/storage/src/ledger/member_discovery_tests.rs).
- Local arm64 macOS 27.3, Rust 1.100.1, Cargo test profile. The SQLite
  fixture used an in-memory database. PostgreSQL 18.7 used an isolated
  local cluster and Unix socket. Background work was not controlled.
- Run `cargo test --locked -p azami-storage --lib -- enrolled_occupancy_loads_only_relevant_active_histories --nocapture`
  for SQLite. For PostgreSQL, set the disposable database URL and marker
  described in [Development](../../development.md#continuous-integration),
  and use the PostgreSQL-prefixed test with `--ignored`. For the CLI, run
  `cargo test --locked -p azami --test cli_smoke -- --ignored --exact worker_connection::postgres_enrolled_team_create_uses_saved_origin --nocapture`.

## Results

One observation per population on each backend. Both backends returned the
same counts:

| Closed Teams | Occupancy statements, before → after | Histories delivered, before → after | Event rows delivered, before → after |
| ---: | ---: | ---: | ---: |
| 0 | 1 → 1 | 4 → 2 | 8 → 4 |
| 32 | 1 → 1 | 36 → 2 | 104 → 4 |

The PostgreSQL CLI fixture measured one fresh create per revision on an
empty ledger. Both completed with 34 statements and five transactions,
for 44 application SQL exchanges including BEGIN and COMMIT. The SQLite
CLI creation passed, and the occupancy statement count was verified in the
storage fixture. The full CLI exchange count was measured on PostgreSQL
only. SQLite's embedded database has no network exchange.
A repeat on a used database hit the fixture's fixed command ID and produced
no sample. A fresh database reproduced the candidate's count.


The [count output](fixtures/enrolled-create-occupancy/counts.txt) has
SHA-256 `88ae45f1296b56b2d66bb99cfb6dd64b84cbecc5e9705b93e014df0a096ea267`.
The first candidate compile was rejected because the SQL strings were
assembled dynamically; static SQL with bound pane pairs replaced it
before sampling. No elapsed time or A/A timing spread was measured.

## Decision

Adopt the scoped occupancy read for both the inventory and the writer
transaction. The named Team projection supplies active named Teams. The
legacy start and end records admit unnamed active Teams, and the Ledger's
Run index supports lookup of candidate binding records and histories.
Only Teams with a matching Node and pane pair reach replay, which still
determines final occupancy. The number of exchanges stays constant, and
the reduction in returned rows is independent of machine speed.

## Revisit conditions

Measure database execution time separately if searching historical
placement records becomes expensive. This trial counts returned rows and
application SQL exchanges; it does not measure the database's internal
scan cost.
