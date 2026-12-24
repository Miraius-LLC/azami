# Reproduce the write latency baseline

> Historical fixture source at `0f062f052`: [`docs/experiments/cli/fixtures/writes-latency`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/fixtures/writes-latency).

Start with the [experiment record](../../startup/writes-latency.md). Use
an expendable worktree at the pinned revision with this directory
available and a short, new absolute results directory. Keep the
untouched release binary and the separate service build distinct.
The main CLI can be copied from a verified release build of the revision.
Do not use the installed CLI as the executable for service operations.

```sh
fixture="$PWD/docs/experiments/cli/fixtures/writes-latency"
export CARGO_TARGET_DIR="$RESULTS/target"
mkdir -p "$RESULTS/dist/bin" "$RESULTS/dist/share/azami/herdr"
cp plugins/herdr/popup/* "$RESULTS/dist/share/azami/herdr/"
cp "$PINNED_RELEASE_BINARY" "$RESULTS/dist/bin/azami"

bun "$fixture/instrument-service.ts"
run-heavy-check -- cargo build --locked --release -p azami
cp "$CARGO_TARGET_DIR/release/azami" "$RESULTS/dist/bin/azami-service"
git restore -- apps/azami/src/worker_service.rs

bun "$fixture/overlay.ts"
run-heavy-check -- cargo test --locked --release -p azami --test cli_smoke \
    --no-run --message-format=json > "$RESULTS/build.jsonl"
probe=$(jq -r 'select(.reason=="compiler-artifact" and .target.name=="cli_smoke" and .executable!=null)|.executable' "$RESULTS/build.jsonl")
```

The source-only service overlay changes the launchd label and adds opt-in
timestamps around launchctl. Its manual cleanup target, if interrupted,
is the specific fixture label in the current user's GUI domain. The test
requires that label to be unused before it starts and verifies that it is
unloaded after deleting each fixture registration. The test overlay
extends an existing Server/Worker/Herdr fixture. Restore the two
overlaid files before staging an experiment record.

Run the following serially, in the shared queue and with a local Docker
context containing a cached PostgreSQL 19 image. The source fixture uses
a separate, bounded test Server and disposable database, real CLI
processes, and a scripted subscribed Worker with an isolated Herdr
socket. The Node cohort uses a real launchd Worker and pre-seeded
protected-file credentials. It uses the isolated address and never
needs access to the current user's keychain.

```sh
for cohort in agent setup plugin; do
    run-heavy-check -- sh "$fixture/quiet.sh" "$RESULTS/$cohort-load.tsv" \
        bun "$fixture/local.ts" "$RESULTS/dist/bin/azami" "$RESULTS/dist/bin/azami-service" \
        "$RESULTS/$cohort-home" "$cohort" > "$RESULTS/$cohort.tsv"
done

run-heavy-check -- sh "$fixture/quiet.sh" "$RESULTS/formation-load.tsv" \
    sh "$fixture/run-postgres.sh" "$RESULTS/dist/bin/azami" "$probe" "$DOCKER_CONTEXT" \
    "$RESULTS/formation" formation

run-heavy-check -- env AZAMI_WRITES_TRACE=1 \
    AZAMI_CUTOVER_SERVICE_CLI="$RESULTS/dist/bin/azami-service" \
    sh "$fixture/quiet.sh" "$RESULTS/node-load.tsv" \
    sh "$fixture/run-postgres.sh" "$RESULTS/dist/bin/azami" "$probe" "$DOCKER_CONTEXT" \
    "$RESULTS/node" node

bun "$fixture/summarize.ts" "$RESULTS/agent.tsv" "$RESULTS/setup.tsv" \
    "$RESULTS/plugin.tsv" "$RESULTS/formation/samples.tsv" "$RESULTS/node/samples.tsv"
```

Record only the cohorts whose load log shows zero build/test processes in
each check. The raw phase data for Formation records the interval to the
closure offer and the Worker acknowledgement RPC elapsed time.
The optional service trace identifies each launchctl request and its
wall time. A fixture preflight with `AZAMI_WRITES_ROUNDS=0` or
`AZAMI_WRITES_LOCAL_ROUNDS=0` qualifies the input without producing a
warm series. Do not publish the raw diagnostic logs, which can contain model
fixture arguments or temporary configuration. Publish timings, load,
versions, exit counts, and sanitized phase rows.

For service attribution, use the phase rows from the same successful
cohort and subtract their sum per invocation before aggregating.

```sh
bun "$fixture/summarize-service.ts" "$RESULTS/node/samples.tsv" "$RESULTS/node/phases.tsv"
```

If a build overlaps a long Node cohort, discard that cohort and use
shorter independent blocks. Set `AZAMI_CUTOVER_ROUNDS=3` for four
samples per case in each block. Retain the individually clean blocks
and their load logs. Re-index in collection order by adding four to
the index for every preceding accepted block. Keep sample zero separate
and include the subsequent block starts in the warm pool. Every
iteration already provisions a fresh service, private home, and
enrolled identity. Regenerate the sample and phase summaries from the
same block order.

On a host where builds frequently begin between service samples, the
same release fixture can wait out builds between commands. This wait
is outside the measured invocation. The port and Ledger stay up.
The monitor keeps approximately 100 ms process observations, and each
sample carries its own wall-clock interval. Use only intervals with
idle observations on both sides and no intervening busy observation
or gap over 250 ms.

```sh
run-heavy-check -- env AZAMI_WRITES_INDIVIDUAL=1 AZAMI_WRITES_TRACE=1 \
    AZAMI_CUTOVER_SERVICE_CLI="$RESULTS/dist/bin/azami-service" \
    bun "$fixture/monitor.ts" "$RESULTS/node-timed-load.tsv" \
    sh "$fixture/run-postgres.sh" "$RESULTS/dist/bin/azami" "$probe" "$DOCKER_CONTEXT" \
    "$RESULTS/node-timed" node
bun "$fixture/assemble-node.ts" "$RESULTS" "$RESULTS/quiet-node-block" "$RESULTS/node-timed"
```

The first argument after the output directory is an already accepted
quiet block. Additional arguments are individually checked blocks
in collection order. The assembler uses each elapsed interval once,
numbers accepted invocations per command, and records eligibility
separately from elapsed times. Verify the required sample count after
filtering.

To measure the private PTY becoming input-ready with simulated Claude,
use the clean release and the `claude` cohort. In that cohort the
second binary argument is unused. Use `agent` for a Codex fixture
control on the same release. Compare `ready_ns` after excluding index
zero. The `ns` column runs through the scripted exit.

```sh
run-heavy-check -- bun "$fixture/local.ts" "$release" "$release" \
    "$RESULTS/claude-ready" claude > "$RESULTS/claude-ready.tsv"
run-heavy-check -- bun "$fixture/local.ts" "$release" "$release" \
    "$RESULTS/codex-ready" agent > "$RESULTS/codex-ready.tsv"
```
