# Reproduce the Ledger writer contention baseline

> Historical fixture source at `0f062f052`: [`docs/experiments/storage/fixtures/ledger-lock-contention`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/storage/fixtures/ledger-lock-contention).

Build from the pinned baseline into a disposable archive. The probe
adds no product behavior to the worktree. It tags synthetic CLI requests
and times PostgreSQL writer completion events. The primary run used the
default workload. The supplement uses `AZAMI_LOCK_PROBE_SWEEP=1` to observe
one ordinary scheduled sweep after the workload.

From the worktree root, with the repository's pinned Bun and Cargo:

```sh
fixture="$PWD/docs/experiments/storage/fixtures/ledger-lock-contention"
archive=$(mktemp -d)
git archive 911a1ed9 | tar -x -C "$archive"
(
    cd "$archive"
    bun "$fixture/instrument.ts"
    cargo test --locked --release -p azami --test cli_smoke --no-run --message-format=json > build.json
)
test_binary=$(jq -r 'select(.reason == "compiler-artifact" and .target.name == "cli_smoke" and .executable != null) | .executable' "$archive/build.json")
```

Point `postgres_bin` at PostgreSQL 19's executable directory. Put a matching
or compatible `createdb` on PATH. Run through the repository's shared queue
where required.

```sh
sh "$fixture/run.sh" "$postgres_bin" "$test_binary" "$archive/target/release/azami" "$archive/primary"
bun "$fixture/summarize.ts" "$archive/primary"
AZAMI_LOCK_PROBE_SWEEP=1 sh "$fixture/run.sh" "$postgres_bin" "$test_binary" "$archive/target/release/azami" "$archive/supplement"
```

The script creates its own disposable PostgreSQL cluster, builds two
fresh databases, and shuts only that cluster down. It does not use the
deployment Server, native Worker, or user configuration. The gzip-compressed original
outputs contain only synthetic identifiers and timing values. Trace hold
samples require a completed transaction acknowledgement. A cancelled
transaction that drops without an acknowledgement cannot contribute a
complete hold sample.
