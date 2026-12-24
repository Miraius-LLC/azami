# Reproduce the service command latency comparison

> Historical fixture source at `0f062f052`: [`docs/experiments/cli/fixtures/service-pair`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/fixtures/service-pair).

Start with the [experiment record](../../worker/service-command-latency.md).
Use a disposable checkout of each measured source, a short private
results directory, and a Docker context containing a cached PostgreSQL
19 image. Neither executable may target the regular launchd label.
Build each release with the same overlay and copy it before rebuilding.

```sh
fixture="/absolute/path/to/service-pair"
bun "$fixture/overlay.ts" build
run-heavy-check -- cargo build --locked --release -p azami
cp "$CARGO_TARGET_DIR/release/azami" "$RESULTS/arm"
```

Build the probe by running `bun "$fixture/overlay.ts" probe` in the
disposable candidate checkout. Use the executable from the test
compiler's JSON output.

```sh
run-heavy-check -- cargo test --locked --release -p azami --test cli_smoke \
    --no-run --message-format=json > "$RESULTS/probe.jsonl"
probe=$(jq -r 'select(.reason=="compiler-artifact" and .target.name=="cli_smoke" and .executable!=null)|.executable' "$RESULTS/probe.jsonl")

for scope in WORKER SERVER; do
  for mode in ab aa; do
    rounds=10
    if [ "$mode" = aa ]; then rounds=3; fi
    run-heavy-check -- env "AZAMI_PAIR_${scope}_ONLY=1" sh "$fixture/run.sh" \
        "$RESULTS/base" "$RESULTS/candidate" "$probe" "$DOCKER_CONTEXT" \
        "$RESULTS/$mode-$scope" "$rounds" "$mode"
  done
done

bun "$fixture/summarize.ts" "$RESULTS/aa-WORKER/worker.tsv" "$RESULTS/aa-SERVER/server.tsv" \
    "$RESULTS/ab-WORKER/worker.tsv" "$RESULTS/ab-SERVER/server.tsv"
```

Each run owns a PostgreSQL container and a GUI launchd label named
`org.azami.test.service-pair`. The Worker uses a fresh HOME and a
protected-file credential scoped to the fixture's loopback origin.
The Server uses a private administrator socket, generated local TLS
material, and a separate disposable database. It must restart with a
different Ready instance marker and stop with a successful exit.
The raw private logs can contain fixture path and credential details.
Preserve only the timing, phase, load, version, and exit rows in the
public evidence. The summarizer prints paired differences to stderr.

For the Worker exit follow-up, set `AZAMI_PAIR_WORKER_ONLY=1` and
`AZAMI_PAIR_WORKER_STOP=1` for both A/A and A/B. The probe measures
Node delete on the running service after the restart. It restores the
same fixture enrollment, installs and waits for a new Ready Worker
outside the timed window, then measures Worker stop and checks for a
stopped job without a PID. The final unmeasured deletion removes that job.

For the Server executable-preflight follow-up, build the merged
release without the overlay. Use that executable in both arms.
The first pair is warm-up and the five remaining pairs yield ten
restart samples. Select the `server-restart` sample and complete
rows. The complete rows require a new Ready instance.

```sh
run-heavy-check -- env AZAMI_PAIR_SERVER_ONLY=1 sh "$fixture/run.sh" \
    "$RESULTS/merged" "$RESULTS/merged" "$probe" "$DOCKER_CONTEXT" \
    "$RESULTS/server-preflight" 5 aa
```
