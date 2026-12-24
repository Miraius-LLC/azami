# Reproduce the seated latency profile

> Historical fixture source at `0f062f052`: [`docs/experiments/storage/fixtures/live-read-latency`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/storage/fixtures/live-read-latency).

Use the same baseline revision and isolated fixture described in the
[experiment record](../../live-read-latency.md). The instrumentation is
applied only to a disposable archive.

```sh
fixtures="$PWD/docs/experiments/storage/fixtures"
archive=$(mktemp -d)
git archive df164d9f | tar -x -C "$archive"
(
    cd "$archive"
    bun "$fixtures/ledger-lock-contention/instrument.ts"
    bun "$fixtures/live-read-latency/profile.ts"
    cargo test --locked --release -p azami --test cli_smoke --no-run --message-format=json > build.json
)
probe=$(jq -r 'select(.reason == "compiler-artifact" and .target.name == "cli_smoke" and .executable != null) | .executable' "$archive/build.json")
cli="$archive/target/release/azami"
```

Point `pg_bin` at PostgreSQL 19 and use a compatible `psql` and `createdb`
on PATH. Use the shared heavy-check queue for builds and lab runs when
required. The database runner creates an isolated cluster and shuts it
down after the experiment. The database link is loopback and its relay
does not log traffic or accept nonlocal connections.

```sh
sh "$fixtures/live-read-latency/lab.sh" "$pg_bin" "$probe" "$cli" "$archive/api" api
sh "$fixtures/live-read-latency/lab.sh" "$pg_bin" "$probe" "$cli" "$archive/db" db
bun "$fixtures/live-read-latency/summarize.ts" "$archive/api/cohort-0.txt" api
```

The following command uses the current verified seat and the installed
CLI as a timing control. It makes 16 read-only invocations per operation.
Supply an existing sender-owned Message Command ID if available. Without
one, the script looks up an intentionally unknown Command ID and verifies
the unavailable outcome. The script discards response bodies and saves
only numeric, typed timing records.

```sh
bun "$fixtures/live-read-latency/live.ts" "$cli" "$(command -v azami)" "$team" > "$archive/live.txt"
```

The RPC remainder excludes measured connector time, injected timer time
and any available Server handler spans. For live calls it still contains
Server and network time together. The SQL count adds one implicit BEGIN
per logged COMMIT. That convention measures application exchanges rather
than packets or PostgreSQL protocol frames.
