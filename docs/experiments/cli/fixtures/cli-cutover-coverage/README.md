# Reproduce the CLI cutover coverage trial

> Historical fixture source at `0f062f052`: [`docs/experiments/cli/fixtures/cli-cutover-coverage`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/fixtures/cli-cutover-coverage).

Start with [the experiment record](../../startup/cli-cutover-coverage.md).
The product revision is `ca06ea977`. Use a disposable checkout, a new
absolute scratch directory, and the shared check runner. The checkout's
product source must start clean. The test overlay only adds calls to
existing isolated Formation and enrollment fixtures.

```sh
fixture="$PWD/docs/experiments/cli/fixtures/cli-cutover-coverage"
export CARGO_TARGET_DIR="$RESULTS/target"
run-heavy-check -- cargo build --locked --release -p azami
cp "$CARGO_TARGET_DIR/release/azami" "$RESULTS/azami"

bun "$fixture/overlay.ts"
run-heavy-check -- cargo test --locked --release -p azami --test cli_smoke \
  --no-run --message-format=json > "$RESULTS/probe.jsonl"
probe=$(jq -r 'select(.reason=="compiler-artifact" and .target.name=="cli_smoke" and .executable!=null)|.executable' "$RESULTS/probe.jsonl")
```

Keep the previously copied product binary. The test compile can replace
the binary in Cargo's target directory. Assemble the plugin distribution
layout without touching a live installation.

```sh
mkdir -p "$RESULTS/dist/bin" "$RESULTS/dist/share/azami/herdr"
cp "$RESULTS/azami" "$RESULTS/dist/bin/azami"
cp plugins/herdr/popup/* "$RESULTS/dist/share/azami/herdr/"

for cohort in formation admin startup; do
  run-heavy-check -- sh "$fixture/run-postgres.sh" "$RESULTS/azami" \
    "$probe" "$DOCKER_CONTEXT" 20 "$RESULTS/$cohort" "$cohort"
done
```

For the macOS Node and Worker cases, build a second copy at the same
revision with only the launchd label changed. Use a checkout or isolated
copy where the change can be discarded afterwards.

```sh
bun -e '
const file="apps/azami/src/worker_service.rs";
const source=await Bun.file(file).text();
const label="const LABEL: &str = \"org.azami.worker\";";
if (source.split(label).length !== 2) throw new Error("expected the original label");
await Bun.write(file, source.replace(label, "const LABEL: &str = \"org.azami.test.cli-cutover-latency\";"));
'
run-heavy-check -- cargo build --locked --release -p azami
cp "$CARGO_TARGET_DIR/release/azami" "$RESULTS/azami-service"
cp "$RESULTS/azami-service" "$RESULTS/dist/bin/azami-service"
run-heavy-check -- bun "$fixture/local.ts" "$RESULTS/dist/bin/azami" \
  "$RESULTS/local-homes" > "$RESULTS/local.tsv"
run-heavy-check -- env AZAMI_CUTOVER_SERVICE_CLI="$RESULTS/azami-service" \
  sh "$fixture/run-postgres.sh" "$RESULTS/azami" "$probe" "$DOCKER_CONTEXT" \
  20 "$RESULTS/node" node
```

Site-wide builds or test suites must finish before sampling. Record
load averages with samples or at both ends of the cohort. The shell
runner owns one PostgreSQL container and stops it on exit. The Node test
uses a dedicated LaunchAgent label, temporary HOME and loopback origin.
Plugin installation also uses the dedicated label because it reads
service-manager state while rendering its result.
Fixture process output and diagnostic logs can contain temporary
connection details. Publish only the timing, load, digest and exit files.

For local and startup runs the load columns contain the sample's
one-, five- and fifteen-minute load. In the Rust-based cohorts the
load file contains the corresponding before/after observations. The
exit column for `server-start-fresh-postgres` classifies readiness
before the eight-second fixture deadline. All other exit values are
process exit values.

```sh
bun "$fixture/summarize.ts" "$RESULTS/local.tsv" \
  "$RESULTS/formation/formation.tsv" "$RESULTS/admin/admin.tsv" \
  "$RESULTS/startup/startup.tsv" "$RESULTS/node/node.tsv"
```

## Attribute a slow Worker restart

From a clean copy of the pinned product source, apply
`instrument-restart.ts` in place of the label-only substitution. Build
and copy the release executable exactly as above. Restore the service
source before compiling the test overlay.

```sh
bun "$fixture/instrument-restart.ts"
run-heavy-check -- cargo build --locked --release -p azami
cp "$CARGO_TARGET_DIR/release/azami" "$RESULTS/azami-restart-profile"
git restore -- apps/azami/src/worker_service.rs
run-heavy-check -- env AZAMI_CUTOVER_RESTART=1 \
  AZAMI_CUTOVER_SERVICE_CLI="$RESULTS/azami-restart-profile" \
  sh "$fixture/run-postgres.sh" "$RESULTS/azami" "$probe" "$DOCKER_CONTEXT" \
  2 "$RESULTS/restart" node
awk -F '\t' '$1=="phase" && NF==6' "$RESULTS/restart/node.private"
```

Use the probe compiled with the current overlay. Each round starts a
fresh registered Worker, waits 11 seconds after readiness, measures
restart, checks the new Ready PID, and immediately restarts again.
Check Ready and a distinct PID after each restart. The phase rows carry
case, round, launchctl verb, exit and elapsed nanoseconds. Keep these
diagnostic samples separate from the uninstrumented command baseline.
