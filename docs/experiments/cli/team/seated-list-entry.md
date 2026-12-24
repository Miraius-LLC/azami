+++
[[trials]]
date = "2026-12-16"
topic = "cli"
trial_kind = "latency"
title = "Use shared Formation entry for seated lists"
status = "Adopted"
reason = "All three seated lists used one connection and two RPCs instead of three and seven. Their JSON outputs agreed."
anchor = "results"
+++

# Shared Formation entry for seated lists

> Historical fixture source at `0f062f052`: [`docs/experiments/storage/fixtures/message-shared-entry`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/storage/fixtures/message-shared-entry).

## Preregistration

Compare seated `team list`, `member list --team run:entry-compat`, and
`pane list` in JSON mode before and after moving them to shared entry.
The primary measures are successful connections and application RPCs
including negotiation. Require one connection and two RPCs per candidate
invocation with the same JSON result and actor shape. Compare against
the same three forms in the [command census](../startup/all-commands-census.md),
which used three connections and seven RPCs for each on a larger
fixture. Report wall time for the two pinned builds on the small fixture.
The command forms and RPC counts are comparable with the census.

Use release builds at the pre-change integration point `d8565fec` and
the implementation candidate. Run both on the existing isolated CLI
fixture with its synthetic pane inventory, matching Worker and Server,
fresh PostgreSQL database per side, and one observed coordinator on a
two-seat Team. Warm the services and start a new CLI process each time.
Use loopback, one sample at a time, and the shared resource queue.
Record the build revisions and binary digests, toolchain, platform,
CPU count and competing load. Preserve the raw sample records and
normalized output checks. Normalize only the generated Node ID for the
single Worker. The one-Team comparison expects an empty continuation cursor.

For each command take one warm-up pair, two A/A pairs, and five A/B
pairs, alternating side order across pairs. Stop on output, authorization,
or count discrepancy and keep failed samples. Bound timed sampling to
five minutes after fixture setup. Report median wall time and median
paired saving as descriptive results. Claim an improvement beyond the
local control only if the median saving exceeds the maximum absolute A/A
difference. Adopt on connection and RPC counts and behavioral parity
regardless of timing.

## Results

The 2026-12-16 trial compared baseline `d8565fec` with candidate
`fdd23ee3`. Both used optimized Rust 1.100.1 builds on macOS 27.3,
arm64, with 18 logical CPUs and a disposable PostgreSQL 19.0 instance.
The measured CLI, Server, and Worker used matching binaries on each
side. The shared queue admitted sampling without waiting. One-minute
load was 24.79 before and 24.57 after. There was no quiet window.

The baseline executable SHA-256 was
`3555d11d239837788d28d68cd967606b63f4fc73456e3cba6f690a30c7a28678`
and the candidate SHA-256 was
`7a9a22651808ec7fcf457c49058d244a9a098dc2574ae1f8404e51fba26344ea`.
The baseline build from the Git archive lacked embedded Git identity.
Its source was pinned by the archive revision. Some build steps reported
that stripping debug information failed. Both builds produced usable binaries.

The 48 calls included six warm-ups, 12 A/A samples, and 30 A/B
samples. All exited successfully. Each baseline invocation used three
connections and seven RPCs. Each candidate invocation used one
connection and two RPCs. Full JSON matched within each pair after
normalizing the generated Node ID. The census reported the same
baseline connection and RPC counts for these forms.

| Seated list | A median (ms) | B median (ms) | Median paired saving (ms) | Max absolute A/A difference (ms) |
| --- | ---: | ---: | ---: | ---: |
| Team | 15.310 | 10.670 | 3.147 | 1.298 |
| Member, explicit Team | 15.548 | 10.110 | 5.473 | 2.071 |
| Pane | 16.030 | 12.414 | 2.985 | 2.180 |

Use the connection and RPC reductions as the adoption evidence. All
three paired medians exceeded the measured A/A spread for the two
revisions on the small loopback fixture. The revisions include other
changes, so the timings describe their combined effect. The census used
a larger ledger and provides context for counts and command forms. See the [raw samples](../fixtures/seated-list-entry/samples.csv)
and their [checksums](../fixtures/seated-list-entry/SHA256SUMS).

An untimed development check first included fixture startup requests in
the count because it reset the ordered trace without clearing the
connection counter. The measured run reset the connection and RPC
counter before every sample. The runner stopped both Servers and Workers
and removed the disposable PostgreSQL cluster after sampling.

## Reproduce the comparison

Provide a compatible `psql` and the PostgreSQL 19 Server binary directory
in `AZAMI_TEST_PG_BIN`. Build the baseline archive with the pinned toolchain
and use the existing [disposable fixture runner](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/storage/fixtures/message-shared-entry/postgres.sh).

```sh
mkdir -p target/list-baseline-src target/list-baseline-bin
git archive d8565fec | tar -x -C target/list-baseline-src
run-heavy-check -- sh -c '
    set -eu
    baseline_target="$PWD/target"
    cargo_bin=$(rustup which --toolchain 1.100.1 cargo)
    export RUSTC=$(rustup which --toolchain 1.100.1 rustc)
    export CARGO_TARGET_DIR="$baseline_target"
    cd "$baseline_target/list-baseline-src"
    "$cargo_bin" build --locked --release -p azami
    cp "$baseline_target/release/azami" "$baseline_target/list-baseline-bin/azami"
'
AZAMI_TEST_LIST_BASELINE="$PWD/target/list-baseline-bin/azami" \
    run-heavy-check -- sh docs/experiments/storage/fixtures/message-shared-entry/postgres.sh \
        cargo test --locked --release -p azami --test shared_entry_compat \
        postgres_seated_list_parity_and_authority -- --ignored --exact --nocapture
```
