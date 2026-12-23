# Reproduce Worker-backed status on an isolated LaunchAgent

Build the control from `2c234ee6f` and the candidate from the change
that added this record (`6f9f6c3f`). In separate disposable checkouts, use
this one build-time substitution in both revisions. It changes only the service
label used by the two release binaries for this trial.

```sh
bun -e '
const file="apps/azami/src/worker_service.rs";
const source=await Bun.file(file).text();
const label=`const LABEL: &str = "org.azami.worker";`;
if(!source.includes(label)) throw Error("expected the managed Worker label");
await Bun.write(file, source.replace(label, `const LABEL: &str = "org.azami.test.node-status";`));
'
run-heavy-check -- cargo build --locked --release -p azami
```

Set `BASELINE` and `CANDIDATE` to the absolute paths of those binaries.
Run the ignored test from the candidate checkout with its original
service label. The test starts the candidate in a disposable HOME
with a temporary Ledger, local Server and fixture adapter. Both
status binaries inspect that same Worker. The test stops the
LaunchAgent and removes its fixture credential.

The recorded binaries preceded the CLI rename and both used
`worker status`. The current fixture uses that spelling for the
pinned control and `node show` for the current candidate. It maps
the two renamed recovery commands before comparing their JSON.

```sh
run-heavy-check -- env AZAMI_STATUS_TRIAL_BASELINE="$BASELINE" \
  AZAMI_STATUS_TRIAL_CANDIDATE="$CANDIDATE" \
  cargo test --locked -p azami --bin azami \
  worker_service::status_trial::paired_worker_status_on_an_isolated_launch_agent \
  -- --ignored --exact --nocapture
```

Keep the `status_sample` and `status_phase` TSV rows. Sample fields are
round, invocation order, arm and elapsed nanoseconds. Run 0 is the
first sample and 1–20 are warm. Phase fields are round, phase name and
elapsed nanoseconds. Phase controls run after the whole-command pairs
and time the same local operations separately. Use an arithmetic
midpoint median, nearest-rank p95 and absolute A/A differences.

## Ownership repeat

Use the earlier `candidate-final` binary as the control and build
`dca690f04` as the candidate with the same label substitution. Run the
same command from `dca690f04` with the original label. The candidate
runs the verified LaunchAgent inspection. The same Ready Worker and
Ledger serve both arms.

- [Whole-command rows](ownership-wall.tsv)
- [Phase rows](ownership-phases.tsv)
- [Binary digests](ownership-build-sha256.txt)
