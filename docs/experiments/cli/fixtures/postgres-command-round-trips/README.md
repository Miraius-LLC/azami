# PostgreSQL command census fixture

> Historical fixture source at `0f062f052`: [`docs/experiments/cli/fixtures/postgres-command-round-trips`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/fixtures/postgres-command-round-trips).

Use the revision and conditions in the
[experiment record](../../postgres-command-round-trips.md). The
fixture instruments a disposable checkout and a copy of the exact
SQLx PostgreSQL crate. Keep the copies outside product development
branches. All measured SQL goes through a loopback proxy to a fresh
PostgreSQL 19 cluster. Use an installed PostgreSQL Server distribution
with its matching `initdb`, `pg_ctl` and `psql`.
Bun, Rust, `jq` and GNU `timeout` are also required.

To reproduce the attributed run, copy this fixture into the same
repository-relative directory of a disposable checkout at the recorded
baseline. Set `AZAMI_CENSUS_DRIVER` to the absolute path of a private
copy of `sqlx-postgres-0.9.1` from Cargo's registry cache, and
`PG_BIN` to the absolute PostgreSQL 19 Server binary directory.
Run the following from the checkout root.

```sh
fixture=docs/experiments/cli/fixtures/postgres-command-round-trips
bun "$fixture/instrument.ts"
cargo --config "patch.crates-io.sqlx-postgres.path=\"$AZAMI_CENSUS_DRIVER\"" \
  test --locked -p azami --test cli_smoke --no-run \
  --message-format=json-render-diagnostics > build.jsonl
probe=$(jq -r 'select(.reason=="compiler-artifact" and .target.name=="cli_smoke" and .executable!=null) | .executable' build.jsonl)
bash "$fixture/run.sh" "$PG_BIN" "$probe" "$PWD/census-run" 20
bun "$fixture/attribute.ts" census-run census
```

Make sure both the checkout and SQLx copy are unmodified before each
instrumentation. For the interval cohort, start from a second fresh
checkout, unset `AZAMI_CENSUS_DRIVER`, omit Cargo's patch configuration
argument and use `summarize.ts` against the new run. Both cohorts use
round 00 as warm-up and save PostgreSQL and wire originals separately.
The runner stops the database cluster on exit. Its temporary cluster
directory is disposable after the run. The logs should be kept private
until their paths and local deployment identifiers have been reviewed.
