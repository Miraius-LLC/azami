# Reproduce the command census

> Historical fixture source at `0f062f052`: [`docs/experiments/cli/fixtures/all-commands-census`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/fixtures/all-commands-census).

Start from the [experiment record](../../startup/all-commands-census.md). Apply
the measurement overlay to a disposable archive of the baseline.

```sh
fixture="$PWD/docs/experiments/cli/fixtures/all-commands-census"
bun_bin=$(mise which bun)
cargo_bin=$(rustup which cargo)
rustc_bin=$(rustup which rustc)
mkdir -p target/census-source
git archive ec282484 | tar -x -C target/census-source
(
    cd target/census-source
    "$bun_bin" "$fixture/instrument.ts"
    RUSTC="$rustc_bin" "$cargo_bin" test --locked --release -p azami --test cli_smoke --no-run --message-format=json
) > target/census-build.jsonl
probe=$(jq -r 'select(.reason == "compiler-artifact" and .target.name == "cli_smoke") | .executable' target/census-build.jsonl)
cli=$(jq -r 'select(.reason == "compiler-artifact" and .target.name == "azami" and .executable != null) | .executable' target/census-build.jsonl | tail -1)
sh "$fixture/run.sh" "$pg_bin" "$probe" "$cli" "$PWD/target/census-results" 12
bun "$fixture/summarize.ts" target/census-results/base-1.txt target/census-results/half.txt target/census-results/double.txt target/census-results/base-2.txt
```

Use the repository's Rust toolchain, a PostgreSQL 19 bin directory,
and a compatible createdb on PATH.
Acquire the shared resource slot for the build and the run where
applicable. The runner owns its loopback listeners, disposable database
cluster, synthetic credentials, and three Worker streams. Each CLI
uses the smoke fixture's isolated HOME and XDG directories.
Worker join uses fresh XDG directories per round. Pairing uses a
disposable PTY and discards its output.

Round 0 is the warm-up. The runner records the compiled clap inventory,
per-process and per-request observations, and each cohort's exit.
The synthetic tag travels as an HTTP header so the Server can
attribute foreground events. SQL counts are logged SQLx statements.
Full history reads start from the beginning of the Team history.
Local Worker socket operations, PostgreSQL wire protocol frames, and
asynchronous Server work without the tag are outside the foreground
counts. A successful readiness request counts as one connection
through its independent health client. Publish the filtered evidence
and hashes. Keep private diagnostics outside the repository.

The summary reports SQLx's logged count and a transaction-adjusted
count with one inferred BEGIN per logged COMMIT or ROLLBACK if it
was not already logged. The latter matches the SQL exchange
convention in the seated latency profile. The history count includes
full-range reads, named lookups, and each complete Team history
yielded by the grouped streaming reader. It excludes incremental tail
queries.
