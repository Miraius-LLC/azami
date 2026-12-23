# Reproduce the installed CLI latency baseline

Start from [the experiment record](../../startup/command-latency-baseline.md).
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

### Latency attribution traces

The trace archive retains the sampled rows from the earlier 100 ms
screen. The baseline now marks candidates at 500 ms or more based
on warm p50 or p95.

Build the wait diagnostic CLI with `instrument-wait.sh` as above, then
apply `instrument-delay.sh cli` before building. Keep the resulting
binary at `$delay_cli`. Apply `instrument-fixture.sh` and
`instrument-delay.sh server` to the disposable fixture checkout
before compiling `cli_smoke`. The Server overlay records the notice
push and receipt-wait endpoints while the CLI records the outstanding
Task wait request and local Worker status probes.

```sh
rustc --edition=2024 "$fixture/run-delay-live.rs" -o "$RESULTS/run-delay-live"
rustc --edition=2024 "$fixture/summarize-delay.rs" -o "$RESULTS/summarize-delay"
run-heavy-check -- "$RESULTS/run-delay-live" "$delay_cli" "$TEAM" "$REPORTED_TASK" "$PENDING_TASK" \
    > "$RESULTS/delay-live.raw"
run-heavy-check -- env AZAMI_DELAY_PROFILE=1 sh "$fixture/run-isolated.sh" \
    "$delay_cli" "$probe" "$DOCKER_CONTEXT" 4 "$RESULTS/delay-formation"
run-heavy-check -- env AZAMI_DELAY_PROFILE=1 AZAMI_LATENCY_MODE=subscribed-close sh "$fixture/run-isolated.sh" \
    "$delay_cli" "$probe" "$DOCKER_CONTEXT" 4 "$RESULTS/delay-subscribed"
```

The two isolated runs each use a separate disposable PostgreSQL 19
service and remove it on exit. Keep only `DELAY_SAMPLE`, `DELAY_PHASE`
and `DELAY_WAIT` lines from their private per-backend outputs. The
published rows retain the flagged cases together with their Server wait
intervals. Merge the live traces with the paired existing-Result wait
trace before summarizing. The first live pass is indexed from five.
Its timeout rows are excluded because the canceled RPC lacked a span.

```sh
ev="$fixture/evidence"
summary="$RESULTS/summarize-delay"
{
    cat "$ev/delay-live.raw"
    awk '($1=="DELAY_SAMPLE" || $1=="DELAY_PHASE") && $2!="task-wait-timeout" {$3+=5; print}' \
        "$ev/pilot-delay-live.raw"
    awk '$1=="sample" && $3=="probe" {print "DELAY_SAMPLE task-wait-existing",$2,$4,$5,$6}
         $1=="phase" {i=$2; $1=""; $2=""; sub(/^ +/,""); print "DELAY_PHASE task-wait-existing",i,$0}' \
        "$ev/wait-phase.raw"
} | "$summary" | awk '{print "live\t" $0}' > "$RESULTS/delay-cohort-live.tsv"
for case in formation-sqlite formation-postgres subscribed-sqlite subscribed-postgres; do
    cohort=$case
    case "$case" in subscribed-*) cohort="subscribed-close-${case#subscribed-}";; esac
    "$summary" < "$ev/delay-$case.raw" | awk -v cohort="$cohort" '{print cohort "\t" $0}' \
        > "$RESULTS/delay-cohort-$case.tsv"
done
sh "$fixture/select-delay.sh" "$ev/summary.tsv" "$RESULTS"/delay-cohort-*.tsv \
    > "$RESULTS/delay-selected.tsv"
```

### December 16 census comparison

Use the instrumented CLI from the latency attribution trial. Pick the
latest existing Message from the live read-only inbox before timing.
The runner checks that both forms returned that ID in every sample.
The ID and Message body remain private.

```sh
message=$("$delay_cli" --lang en message read --team "$TEAM" --history --page-size 1 --json |
    jq -er '.result.messages[0].message_id')
rustc --edition=2024 "$fixture/run-message-read-comparison.rs" -o "$RESULTS/run-message-read-comparison"
run-heavy-check -- "$RESULTS/run-message-read-comparison" "$delay_cli" "$TEAM" "$message" \
    > "$RESULTS/message-read-comparison.private"
```

For the isolated PostgreSQL seating cohort, apply `instrument-fixture.sh`
and `instrument-census-seed.sh` to the disposable source checkout before
compiling `cli_smoke`. The second overlay reuses the historical seed and
starts three connected Workers with 24 historical registrations per
Node. It adapts the seed to the current writer API and uses the first
Member's actual seeded binding. The measured commands run add, move,
and delete in the historical argument order. A warm-up and 12 samples
per command use the same 11,800 starting Events and seven-second unary
budget as the historical base. Other foreground commands from the old
census are outside the targeted run.

```sh
run-heavy-check -- env AZAMI_LATENCY_MODE=member-census sh "$fixture/run-isolated.sh" \
    "$delay_cli" "$probe" "$DOCKER_CONTEXT" 12 "$RESULTS/census-current-members"
```

For both cohorts retain only the numeric TSV rows and the allowlisted
`DELAY_SAMPLE` and `DELAY_PHASE` lines. Retain `CENSUS_SEED` for the
seating run. Use `summarize.sh` for timing and count the `connection`
and `rpc` markers per sample. The tests only write to the disposable
harness databases.

### Count PostgreSQL and external round trips

Apply `instrument-seat.sh`, `instrument-wait.sh` and
`instrument-round-trips.sh cli` to the diagnostic client checkout.
The optional `instrument-round-trips.sh local-status` overlay adds
fixed labels for launchctl, Worker IPC and the Codex help probe.
Build that release CLI. In the disposable fixture checkout apply
`instrument-fixture.sh` and `instrument-round-trips.sh server`, then
build the release `cli_smoke` test as above.

```sh
run-heavy-check -- env AZAMI_LATENCY_MODE=round-trips sh "$fixture/run-isolated.sh" \
    "$round_trip_cli" "$probe" "$DOCKER_CONTEXT" 0 "$RESULTS/round-trips"
run-heavy-check -- sh "$fixture/run-local-round-trips.sh" \
    "$round_trip_cli" "$RESULTS/round-trip-local"
```

The Server layer attributes SQL events only inside requests marked
by diagnostic CLI processes. The per-command fixture is serial and
its ordinary Worker and Server background calls carry no marker.
The reducer counts SQLx statements and adds an inferred BEGIN for each
logged transaction completion without a logged BEGIN, as in the
December 16 census. This is a database exchange convention, rather
than a PostgreSQL wire-packet capture. Retain the SQLite transport
counts as reference. The SQLite test emits no tagged SQL accounting
through this layer. Leave that column unmeasured.

For each backend retain `ROUND_TRIP` rows from the private outputs.
Strip the `ROUND_TRIP ` prefix and use the nine-column header in
`evidence/round-trips-postgres.tsv`. The generated matrix keeps the
runtime coverage status next to each command. Empty coverage is
marked with an em dash.

```sh
ev="$fixture/evidence"
sh "$fixture/summarize-round-trips.sh" \
    "$fixture/../../startup/all-commands-census.md" "$fixture/coverage.tsv" \
    "$ev/round-trips-postgres.tsv" "$ev/round-trips-sqlite.tsv" "$ev/round-trips-local.tsv"
```
