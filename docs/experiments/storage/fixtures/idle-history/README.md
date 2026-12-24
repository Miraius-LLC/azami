# Reproduce the idle history reads

> Historical fixture source at `0f062f052`: [`docs/experiments/storage/fixtures/idle-history`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/storage/fixtures/idle-history).

Use PostgreSQL 19, compatible PostgreSQL clients on PATH, Bun, and the
repository's pinned Rust toolchain. Where applicable, run the builds and
the test runner through the shared heavy-check queue. From the worktree
root, use two disposable source archives and independent target directories.

```sh
fixture="$PWD/docs/experiments/storage/fixtures/idle-history"
lab=$(mktemp -d)
for variant in current before; do
    case "$variant" in current) rev=df164d9f;; before) rev=f83582b4;; esac
    mkdir "$lab/$variant"
    git archive "$rev" | tar -x -C "$lab/$variant"
    (
        cd "$lab/$variant"
        bun "$fixture/instrument.ts"
        cargo test --locked --release -p azami --test cli_smoke --no-run --message-format=json > "$lab/$variant.json"
    )
done
current=$(jq -r 'select(.reason == "compiler-artifact" and .target.name == "cli_smoke" and .executable != null) | .executable' "$lab/current.json")
before=$(jq -r 'select(.reason == "compiler-artifact" and .target.name == "cli_smoke" and .executable != null) | .executable' "$lab/before.json")
sh "$fixture/run.sh" "$pg_bin" "$current" "$before" "$lab/results"
bun "$fixture/summarize.ts" "$lab/results/"*.txt
```

Pass case names after the output directory to restrict the run. The
runner starts its own cluster, creates an independent database per case
and relays only those Server connections. The seed connection bypasses
the relay. The relay records total PostgreSQL backend TCP payload and
DataRow bytes, with SSL disabled inside the disposable loopback fixture.
No credentials or query contents are retained. The runner stops its
relay and cluster.

SQLx accounting counts completed, logged statements and rows. Server loop
CPU is the thread CPU accrued inside each profiled poll. Process CPU also
includes shared runtime, client-side fixture tasks and trace handling.
Event DataRow bytes use the fixed 17-column binary PostgreSQL projection
and include framing. Aggregate wire counters additionally capture other
queries and protocol bytes. No Server or PostgreSQL timings rely on
synchronized wall clocks. See the [experiment record](../../idle-history-reads.md)
for the cohort conditions and known limits.
