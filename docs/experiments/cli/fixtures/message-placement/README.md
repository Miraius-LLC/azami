# Message placement census fixture

> Historical fixture source at `0f062f052`: [`docs/experiments/cli/fixtures/message-placement`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/fixtures/message-placement), [`docs/experiments/cli/fixtures/postgres-command-round-trips`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/fixtures/postgres-command-round-trips).

Start with the
[PostgreSQL command census fixture](../postgres-command-round-trips/README.md).
For each checkout at the revisions in the
[Message experiment](../../message/write-placement-events.md), use a
pristine copy of the census fixture and the exact SQLx 0.9.1 driver source.

Before running the census instrumentation, narrow its scenario to the
Message write and add CLI wall time and result output. Use the instrumented
CLI and test binary from the same checkout. Keep copies of both artifacts
if the two builds use one Cargo target directory.

```sh
message_fixture=docs/experiments/cli/fixtures/message-placement
census=docs/experiments/cli/fixtures/postgres-command-round-trips
bun "$message_fixture/specialize.ts" "$census/scenario.rs"
bun "$census/instrument.ts"
cargo --config "patch.crates-io.sqlx-postgres.path=\"$AZAMI_CENSUS_DRIVER\"" \
  test --locked -p azami --test cli_smoke --no-run \
  --message-format=json-render-diagnostics > build.jsonl
```

For A1, B1, B2 and A2 in that order, set `AZAMI_CENSUS_CLI` to the
corresponding CLI binary. Use the same PostgreSQL binary directory and
a distinct output path for each run. Run the census fixture under one
shared-queue admission after both builds finish.

```sh
bash "$census/run.sh" "$PG_BIN" "$probe" "$cohort" 10
bun "$census/attribute.ts" "$cohort" "$cohort/census"
# Once all four cohorts are complete:
bun "$message_fixture/compare.ts" . message
```

The first row in each cohort is an excluded warm-up. The comparer requires
ten timed calls and exact JSON agreement after substituting generated IDs
and the acceptance time. It records SQL and PostgreSQL exchange counts
from the census attribution outputs.

To measure the stack-overflow fixture's future layout, start from a
disposable checkout of each revision cited in the experiment. Run the
following from each checkout. The probe constructs the futures and
prints their sizes in bytes. It only polls the database setup.

```sh
bun "$message_fixture/future-layout.ts"
cargo test --locked -p azami-storage --features test-fixtures --lib \
  ledger::member_discovery_tests::member_discovery_history_and_command_exchange_budgets_are_constant \
  -- --exact --nocapture
```
