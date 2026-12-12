# CLI presentation startup

The experiment checks whether adding CLI diagnostics and JSON output, with a
parsed Fluent catalog shared by help and diagnostics, keeps startup work
within a predefined tolerance. The primary measure is retired user-space
instructions. The threshold was the greater of 5% and the largest relative
difference within a baseline A/A pair. Any changed standard output or failed
invocation would stop the experiment.

## Reproduce

Build the baseline at `48e6546` and the presentation implementation at
`b5dd768` with `CARGO_BUILD_JOBS=8 cargo build --locked -p azami`. The candidate
was built before the documentation-only base update to `79a97fd` and the
OpenSpec checklist update. The measured application sources, catalog and
dependency files match `b5dd768`. Later changes to CLI parsing and
dependencies fall outside this comparison.

Use each debug executable with `azami --lang ja --version`. Give both a
fresh empty directory for `HOME` and `XDG_CONFIG_HOME` and set `LC_ALL=C`
with other preferences unset. Warm up each binary three times. Use
`perf stat --no-big-num -e instructions:u` for each process. Run 20
baseline/baseline pairs, then 40 baseline/candidate pairs alternating
the order. Verify standard output bytes and exit status on every run.

The runs were serial in the shared check queue on an AMD Ryzen 9 9955HX
with 32 logical CPUs, Linux 7.3.6-3-cachyos and Rust 1.100.1. The queue
serializes participating workloads. Other machine load was uncontrolled.

## Results

| Group | Runs | Median instructions | Instruction range | Elapsed p50 (ms) | Elapsed p95 (ms) | Elapsed p99 (ms) |
| --- | ---: | ---: | --- | ---: | ---: | ---: |
| A/A baseline | 40 | 6,935,782.5 | 6,801,301–6,967,771 | 14.354 | 35.519 | 97.544 |
| A/B baseline | 40 | 6,952,387 | 6,767,708–6,964,718 | 12.153 | 15.120 | 22.024 |
| A/B candidate | 40 | 7,226,310.5 | 7,164,051–7,238,990 | 11.836 | 15.537 | 24.741 |

The maximum A/A instruction difference was 1.38%, so the threshold stayed at
5%. The candidate used 3.94% more instructions at the median, within that
threshold. Elapsed times varied widely across the two baseline groups, so
they do not establish a wall-clock improvement. All runs exited zero with
identical standard output and no exclusions. The output digest is
`cb6edc2712ebf02be30977a38de900e331ff9286ad08343d83dc86088398670d`.

Keep the shared catalog for this CLI change. The experiment covers debug
startup for the version command. Release build startup, command execution,
network operations, and ledger reads were unmeasured.

[Raw samples](cli-presentation-startup-samples.csv) have SHA-256 digest
`cf981ce6c2fdd287141450dd01e5204116828a6a3cc99f83aee554f252ca25be`.

## Trial record

| Method and outcome | Target | Baseline and candidate | Machine conditions | Results | Reason | Machine dependence | Originals (SHA-256) | Revisit conditions |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 2026-12-08 · Debug version startup with a shared Fluent catalog · **Adopted** | `apps/azami/src/main.rs:9`, `apps/cli/src/catalog.rs:14` at the candidate | `48e6546` → `b5dd768` (measured source and dependencies) | Linux x86-64, Ryzen 9 9955HX, 32 logical CPUs, serial shared check slot, uncontrolled other load. VM status and affinity not recorded. | 20 A/A and 40 A/B pairs. Maximum A/A instruction difference 1.38%. A/B medians 6,952,387 → 7,226,310.5 instructions (+3.94%). Release startup and network latency: Not measured. | Identical output and exit, with the instruction increase inside the registered 5% tolerance. Wall time varied. | Undetermined outside this build, fixture, and host. | [Sample CSV](cli-presentation-startup-samples.csv) `cf981ce6c2fdd287141450dd01e5204116828a6a3cc99f83aee554f252ca25be` | — |
