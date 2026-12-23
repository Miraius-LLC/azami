# Reproduce the installed CLI latency baseline

Start from [the experiment record](../../command-latency-baseline.md).
Use an absolute path to the installed CLI. The live run requires the
same authorized Member seat, an existing Result and a Task with no
Report. Publish only time, status and generic case names. The raw TSV
columns contain case, sample index, process exit value and wall
nanoseconds. Sample zero is the first invocation in that case.
A summary row is partitioned by exit value and includes the first time,
warm sample count, p50, nearest-rank p95, min–max, and
the medians of samples 1–10 and 11–20.
For the two foreground startup cases, 0 denotes classification
as ready before the eight-second fixture bound. The readiness
observer samples at 15 ms intervals and terminates the owned
child after the timestamp.

```sh
fixture="$PWD/docs/experiments/cli/fixtures/command-latency-baseline"
cli=$(command -v azami)
run-heavy-check -- sh "$fixture/run-live.sh" "$cli" "$TEAM" "$REPORTED_TASK" "$PENDING_TASK" "$RESULTS/live"
run-heavy-check -- sh "$fixture/run-local.sh" "$cli" "$RESULTS/local"
```

The local runner creates isolated HOME and XDG paths. Set RESULTS
to a dedicated absolute directory and preserve only the sanitized TSV.
The scratch folders contain the generated test CA and test homes.
The stub in the fixture's PATH answers only the Herdr plugin commands.
Its failures remain in the evidence with their actual exit statuses.

Use the source commit reported by `azami --version` for a disposable
source checkout. The overlay only touches existing Rust test files.
The production executable comes from the explicit CLI path. The
Server code is the pinned source, built in the optimized test profile.

```sh
git worktree add --detach "$RESULTS/source" "$PRODUCT_COMMIT"
(
    cd "$RESULTS/source"
    sh "$fixture/instrument-fixture.sh"
    run-heavy-check -- cargo test --locked --release -p azami --test cli_smoke \
        --no-run --message-format=json
) > "$RESULTS/build.jsonl"
probe=$(jq -r 'select(.reason=="compiler-artifact" and .target.name=="cli_smoke" and .executable!=null) | .executable' "$RESULTS/build.jsonl")
run-heavy-check -- sh "$fixture/run-isolated.sh" "$cli" "$probe" "$DOCKER_CONTEXT" 20 "$RESULTS/formation"
run-heavy-check -- env AZAMI_LATENCY_MODE=supplement sh "$fixture/run-isolated.sh" "$cli" "$probe" "$DOCKER_CONTEXT" 20 "$RESULTS/supplement"
run-heavy-check -- env AZAMI_LATENCY_MODE=tls sh "$fixture/run-isolated.sh" "$cli" "$probe" "$DOCKER_CONTEXT" 20 "$RESULTS/tls"
run-heavy-check -- env AZAMI_LATENCY_MODE=services sh "$fixture/run-isolated.sh" "$cli" "$probe" "$DOCKER_CONTEXT" 20 "$RESULTS/services"
run-heavy-check -- env AZAMI_LATENCY_MODE=subscribed-close sh "$fixture/run-isolated.sh" "$cli" "$probe" "$DOCKER_CONTEXT" 20 "$RESULTS/subscribed-close"
```

The Docker context must support a disposable local PostgreSQL 19
container on loopback. Each run stops only its own container.
Files ending in `.private` contain test diagnostic output with
setup arguments. Publish the sanitized TSV.

Run `sh "$fixture/summarize.sh" FILE.tsv` on each raw result independently.
The corresponding headings in the [combined summary](evidence/summary.tsv)
give the cohort. Check the [coverage matrix](coverage.tsv) against the
new help inventory each time. Keep new, retired, refused and unmeasured
paths distinct when comparing release changes.

## Repeat the existing-Result wait trace

Use a new disposable source checkout of the installed revision.
The installed control binary stays in place. The overlay adds
diagnostics to a separate binary built from the same revision.
The pair runner prints timestamps and fixed phase names, and
compares actual response bytes in memory.

```sh
git worktree add --detach "$RESULTS/wait-source" "$PRODUCT_COMMIT"
(
    cd "$RESULTS/wait-source"
    sh "$fixture/instrument-wait.sh"
    run-heavy-check -- cargo build --locked --release -p azami --message-format=json
) > "$RESULTS/wait-build.jsonl"
probe=$(jq -r 'select(.reason=="compiler-artifact" and .target.name=="azami" and .executable!=null) | .executable' "$RESULTS/wait-build.jsonl")
rustc --edition=2024 "$fixture/run-wait-profile.rs" -o "$RESULTS/run-wait-profile"
rustc --edition=2024 "$fixture/summarize-wait-profile.rs" -o "$RESULTS/summarize-wait-profile"
run-heavy-check -- "$RESULTS/run-wait-profile" "$cli" "$probe" "$TEAM" "$REPORTED_TASK" > "$RESULTS/wait-phase.raw"
"$RESULTS/summarize-wait-profile" < "$RESULTS/wait-phase.raw" > "$RESULTS/wait-phase.tsv"
```

### Member binding profile

Apply `instrument-seat.sh` to a disposable checkout of the same product
revision. It adds only diagnostic spans, gated by `AZAMI_SEAT_PHASE_PROBE`.
Compile the release CLI as above and preserve a copy at `$seat_cli` before
building the isolated fixture. The spans report fixed phase names and
nanoseconds. Herdr request rows are counts and have zero duration. Parent
and child spans overlap.

```sh
run-heavy-check -- sh "$fixture/run-seat-profile.sh" "$seat_cli" "$TEAM" "$REPORTED_TASK" "$RESULTS/seat-live"
```

Build the isolated `cli_smoke` executable using `instrument-fixture.sh`
as above. Use its SQLite formation fixture with the synthetic sender
and recipient. The fixture starts an isolated Server and simulated
Herdr and Worker peers. The real diagnostic CLI sends the Messages.

```sh
AZAMI_LATENCY_CLI="$seat_cli" AZAMI_LATENCY_ROUNDS=20 AZAMI_LATENCY_SEAT_PROFILE=1 \
    AZAMI_SEAT_PHASE_PROBE=1 "$probe" \
    worker_connection::coordinator_assigns_and_assignee_reads_and_reports_from_verified_panes \
    --exact --nocapture > "$RESULTS/seat-message.private"
{
    printf 'case\tindex\tphase\tns\n'
    awk -F '\t' 'NF == 4 && $1 == "message-write" && $2 ~ /^[0-9]+$/ && \
        $3 ~ /^[a-z_]+([.][a-z_]+)?$/ && $4 ~ /^[0-9]+$/' "$RESULTS/seat-message.private"
} > "$RESULTS/seat-message.tsv"
```

For each case, check every sample for successful exit and count each
phase separately within an invocation. Count the first sample separately
when reporting warm timings. Sum durations within the same phase and
invocation before taking percentiles across invocations.

### Formation transport-count recheck

Use the CLI built with `instrument-wait.sh` and the isolated test
executable built with `instrument-fixture.sh`. The HTTPS probe records
connection opens and RPCs. The runner measures existing live reads and
uses a fresh SQLite fixture for each set of writes. It keeps exit
statuses alongside the counts. It makes no live writes.

```sh
run-heavy-check -- sh "$fixture/run-formation-transport.sh" \
    "$seat_cli" "$TEAM" "$probe" "$RESULTS/formation-transport"
```
