# Shared configuration startup latency

## Registered protocol

Measure two boundaries on one Linux host with warmed caches and one sample
running at a time. Build with the same Rust toolchain and the Cargo release
profile. Keep the measuring process and its children on logical CPU 4.
Hold the shared heavy-check slot for the measurement and record the host
load before and after it. Emit the CPU model, kernel, compiler, binary and
fixture SHA-256 digests, and unfiltered sample rows.

### Native CLI startup

Use the `azami` binary from
`8171cd5f57a64f57d6a1ba06cbe0ac06d5256d04` for both arms. Compare the
English preference override with config discovery in that executable.
The only arm-specific input is the environment variable `AZAMI_LANG`.
Arm A sets it to `en` and bypasses the user file. Arm B leaves it unset.
Compare `azami --help` and `azami --version` separately under each fixture.

Use an empty working directory with its own Git marker, an isolated
`HOME`, an absolute `XDG_CONFIG_HOME`, and `LANG=C` and `LC_ALL=C`. Keep
all other environment inputs absent for the executable. Create each
fixture before warming the caches. The user path is
`XDG_CONFIG_HOME/azami/config.toml`. The fixtures are an absent file, the
UTF-8 bytes `version = 1\nlang = 'en'\n`, and the malformed UTF-8 bytes
`version = 1\nlang = ['private-fixture'\n`, where `\n` denotes LF.

Require identical stdout and stderr bytes between arms, an exit
status of zero, and empty stderr. Compare one untimed
`azami config explain --json` response per fixture with the override
absent. Require success with a JSON result and empty stderr for the
first two and exit 78 with `invalid_configuration`, empty stdout, and
no fixture value in the diagnostic for the malformed file. Run on a
host without `/etc/azami/config.toml` so this verification uses the
intended fixtures. Report the probe outcomes separately.

The process measurement includes argument parsing and captured output,
and the paired difference includes the work of selecting English through
each path. Both arms use the current executable, so the comparison
estimates the cost of discovery relative to an explicit language
override. It does not compare release binaries.

### In-process resolver

Compare A at `d51c2b1d6856d1c0e2fef5784323f935c5202b55` (the first
resolver with Formation workflow parsing) with B at
`8171cd5f57a64f57d6a1ba06cbe0ac06d5256d04`. Build `azami-config` with
`cargo build --locked --release -p azami-config --lib` at each revision.
Link the same Rust harness with `rustc --edition=2024 -C opt-level=3`,
passing each release library via `--extern azami_config=<rlib>` and its
dependency directory via `-L dependency=<deps>`.

The harness takes the fixture directory and `defaults` or `layered` as
arguments. Use one fixture directory for both arms. For the default case
use empty resolver inputs and no overrides. For the layered case load the
files in the following fixture and replace the check selection with a
typed invocation for `check-invocation`. Require byte-identical debug
output for the complete resolved values and origins. Black-box the input
and each resolved value in the timed loop. Run 100 untimed resolutions
inside each harness process, then 10,000 resolutions timed with
`Instant`. Keep the fixture loads, one-time output comparison, and
serialization outside the timed interval. Retired instructions for this
series include the whole harness process, including setup and warm-up.
Report that count per sample and use the in-process wall time per batch
for the resolver interval.

| Fixture file | Contents, with LF after each displayed line |
| --- | --- |
| `system.toml` | `version = 1`, `[client]`, `unary_deadline_ms = 1200`, `[guidance.roles]`, `operator = 'system.md'` |
| `azami/config.toml` | `version = 1`, `lang = 'en'` |
| `.config/azami.toml` | `version = 1`, `[guidance.roles]`, `operator = 'repository.md'`, `[shipping.checks]`, `full_suite = 'check-repository'` |
| `formation.toml` | `version = 1`, `[workflow.guidance.roles]`, `operator = 'formation.md'`, `[workflow.shipping.checks]`, `full_suite = 'check-formation'` |

The harness uses the public resolver and its typed invocation. It does not
execute checks, use a network, or resolve credential storage. Explanation
serialization, standalone verification preflight, Formation parsing, and
server setup are outside the measured intervals.

### Sampling and interpretation

For each boundary and case, use five untimed pairs before each series.
Collect 30 A/A pairs, then 30 A/B pairs, in the order AB, BA, repeated
15 times. Record pairs by arm so the difference is always second arm
minus baseline, regardless of execution order. Run
`perf stat --no-big-num -e instructions:u -o <record> -- <argv>` for each
timed sample. Use its command elapsed time for native CLI startup and
the harness interval for resolver wall time. Check the effective output
and exit status on every sample. Stop on output drift, failed commands,
missing counters, multiplexing, or a sample timeout of five seconds.

Use nearest-rank p50 and p95, plus p95 of the absolute paired A/A
difference and the median signed A/B difference. Report instruction
counts separately from time. Compare the paired median magnitude against
the A/A p95 spread. A CLI p95 increase over both 1 ms and the A/A p95
spread warrants investigation. Time effects inside the A/A spread are
inconclusive. Keep outliers, report any uncontrolled host load, and
limit conclusions to the chosen fixtures and build profile.

The registered runner source digests are
`f437873a483d5da4743bd5c565952bfe05ab7ae0535c920815a8b8ece8b22617`
for the Rust resolver harness and
`4074080037bca28854c738dfa05aa6dbf109ed326af22d9d1605b46f05226e99`
for the Python collector. These identify the harnesses used for this run.
