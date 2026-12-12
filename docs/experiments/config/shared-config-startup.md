+++
date = "2026-12-09"
topic = "config"
title = "Measure shared configuration startup and resolver cost"
status = "On hold"
reason = "Instruction counts rose on the registered fixtures. The wall time comparisons remained within the registered gates."
revisit_when = "Repeat the same CLI and resolver fixtures with matched output. Compare instruction and batch timing medians to their own A/A p95, and investigate CLI wall p95 only above both 1 ms and its A/A p95."

[[trials]]
date = "2026-12-09"
topic = "config"
trial_kind = "latency"
title = "CLI language override vs. file discovery"
status = "On hold"
reason = "Measured discovery cost relative to the override. Instruction medians exceeded A/A, but no CLI p95 crossed both the 1 ms and A/A criteria."
anchor = "trial-cli-config-discovery"
revisit_when = "Repeat release help/version with all three isolated config fixtures and the same override or discovery inputs. Require matching output. Investigate wall p95 only above both 1 ms and the A/A p95 spread, and compare instruction medians against A/A separately."

[[trials]]
date = "2026-12-09"
topic = "config"
trial_kind = "latency"
title = "Resolver defaults and layered inputs"
status = "On hold"
reason = "Wall medians were within A/A. Instruction counts include harness setup and warm-up, so the batch timing does not attribute that excess to individual resolutions."
anchor = "trial-resolver-batch"
revisit_when = "Repeat both resolution cases with identical typed inputs and output origins. Compare the timed batch median and the whole-process instruction median against their own A/A p95 spreads. Attribute setup separately before drawing a per-resolution conclusion."
+++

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

## Results

The run on 2026-12-09 followed the protocol and runner registration at
`a7b4b1829c5336caac5e7ae0176b5fc4ad8d6928`. It used an AMD Ryzen 9 9955HX
with 32 logical CPUs, x86-64 Linux 7.3.6-3-cachyos, Rust 1.100.1
(`20ddd0171`), and perf 7.3.7-1. Samples ran serially on logical CPU 4
with warmed caches. One shared heavy-check slot was held throughout the
measurement. One-minute host load was 21.73 at the start and 23.15 at
the end. The core was shared with ordinary host activity.

There were 30 pairs per case in each series, or 960 timed observations
across the eight cases. Each A/B series contained 15 AB and 15 BA
pairs. Every sample produced the expected bytes and exit status. The
untimed `config explain --json` probes exited 0 for the absent and valid
files and 78 for the malformed file. The failure had empty stdout, code
`invalid_configuration`, and no fixture value in the diagnostic.

Both help arms produced the same stdout for all three fixtures, as did
both version arms. Resolver values and origins agreed byte for byte
within each case. No samples were excluded. The tables present the
second arm as A in AA and B in AB. Differences use the second arm minus
A. For resolver rows the time is for 10,000 resolutions, and the
instructions include the process around that batch.

| Input or executable | SHA-256 |
| --- | --- |
| CLI and resolver valid user file | `9b8361580b41e8ecbe86d55cc287a1446a1bfc86cfdea602e347524aa605459a` |
| CLI malformed user file | `e23b684b1ab44582b9c1485efb3c788e4477cbdd76b8d0b4f352690213886c14` |
| Resolver system file | `a2699c7954658761bc5a1e60dc6653141343e4ffa41d43a7deddf80ec2d2e36d` |
| Resolver repository file | `261217ffceaa8dca172bb7651e94d494c7d606d6cd206cd64007fb29ef239581` |
| Resolver Formation file | `fc9a00eb046ff366e6daf13ec2f421d2cdda4469d6c28b4b705d138f18a49865` |
| `azami` release executable | `01d2370a8c81b45b7b31c1e31dd5e1df4b5a80f3b9155548ae62fb3e273d4fbf` |
| Resolver A executable | `b6398010d37a2c03a9631a2448f33e2ba42e8c712ba20a6490a6a622fa249dd7` |
| Resolver B executable | `750e03b35e1c2246e893cd9fb36b0cc41deff5a8335167f24273023a76947f67` |

### Wall time (ms)

| Case | Series | A p50 / p95 | Second arm p50 / p95 | p95 absolute pair difference | Median paired difference | p95 difference |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| help-absent | AA | 4.128 / 8.538 | 4.057 / 7.822 | 8.437 | 0.002 | -0.716 |
| help-absent | AB | 3.565 / 5.481 | 3.801 / 7.432 | 2.504 | 0.018 | 1.951 |
| version-absent | AA | 3.526 / 6.083 | 3.654 / 5.431 | 1.275 | 0.161 | -0.651 |
| version-absent | AB | 3.882 / 9.008 | 4.021 / 5.052 | 4.460 | -0.235 | -3.955 |
| help-valid | AA | 3.466 / 4.659 | 3.555 / 4.338 | 1.298 | 0.024 | -0.321 |
| help-valid | AB | 3.741 / 5.539 | 3.862 / 5.348 | 1.450 | 0.145 | -0.191 |
| version-valid | AA | 3.369 / 3.997 | 3.479 / 4.933 | 1.043 | 0.126 | 0.936 |
| version-valid | AB | 2.736 / 3.803 | 2.836 / 3.924 | 1.487 | 0.103 | 0.121 |
| help-malformed | AA | 2.821 / 4.935 | 2.794 / 7.112 | 4.172 | 0.094 | 2.177 |
| help-malformed | AB | 2.697 / 4.362 | 2.732 / 6.100 | 1.782 | 0.111 | 1.739 |
| version-malformed | AA | 3.001 / 6.040 | 2.909 / 6.978 | 2.663 | -0.060 | 0.937 |
| version-malformed | AB | 3.423 / 5.436 | 3.236 / 5.970 | 2.920 | -0.252 | 0.534 |
| resolver-defaults | AA | 0.524 / 0.816 | 0.505 / 0.964 | 0.363 | -0.027 | 0.149 |
| resolver-defaults | AB | 0.525 / 0.642 | 0.531 / 0.660 | 0.219 | -0.003 | 0.019 |
| resolver-layered | AA | 2.145 / 2.557 | 2.067 / 3.272 | 1.093 | -0.049 | 0.715 |
| resolver-layered | AB | 1.907 / 2.405 | 1.891 / 2.020 | 0.443 | -0.044 | -0.385 |

### Retired instructions per process

| Case | Series | A p50 / p95 | Second arm p50 / p95 | p95 absolute pair difference | Median paired difference | p95 difference |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| help-absent | AA | 1,349,470 / 1,350,157 | 1,349,148 / 1,350,367 | 2,426 | -165 | 210 |
| help-absent | AB | 1,349,548 / 1,350,229 | 1,352,112 / 1,353,153 | 4,348 | 2,521 | 2,924 |
| version-absent | AA | 1,221,528 / 1,222,541 | 1,221,132 / 1,222,321 | 1,783 | -234 | -220 |
| version-absent | AB | 1,221,381 / 1,222,602 | 1,224,167 / 1,224,784 | 4,056 | 2,800 | 2,182 |
| help-valid | AA | 1,349,751 / 1,350,547 | 1,349,286 / 1,350,563 | 1,297 | -264 | 16 |
| help-valid | AB | 1,349,354 / 1,350,479 | 1,363,516 / 1,364,744 | 15,728 | 14,191 | 14,265 |
| version-valid | AA | 1,221,500 / 1,222,004 | 1,221,298 / 1,222,067 | 1,120 | -152 | 63 |
| version-valid | AB | 1,221,548 / 1,222,807 | 1,235,643 / 1,236,950 | 15,353 | 14,194 | 14,143 |
| help-malformed | AA | 1,349,573 / 1,350,516 | 1,349,558 / 1,350,186 | 1,093 | -65 | -330 |
| help-malformed | AB | 1,349,571 / 1,350,320 | 1,359,816 / 1,360,691 | 11,268 | 10,152 | 10,371 |
| version-malformed | AA | 1,221,411 / 1,222,297 | 1,221,516 / 1,222,406 | 1,483 | 140 | 109 |
| version-malformed | AB | 1,221,220 / 1,221,944 | 1,231,704 / 1,232,706 | 11,554 | 10,569 | 10,762 |
| resolver-defaults | AA | 6,022,984 / 6,023,551 | 6,023,089 / 6,023,778 | 948 | 184 | 227 |
| resolver-defaults | AB | 6,023,214 / 6,023,656 | 6,073,563 / 6,074,213 | 51,330 | 50,488 | 50,557 |
| resolver-layered | AA | 32,501,834 / 32,502,483 | 32,501,848 / 32,502,428 | 1,242 | -30 | -55 |
| resolver-layered | AB | 32,501,766 / 32,502,652 | 32,582,871 / 32,583,625 | 82,134 | 81,144 | 80,973 |

## Outcome

All eight paired median wall-time differences were inside their A/A
p95 spread. No startup case crossed both the 1 ms and A/A thresholds
for p95. In particular, help with an absent file increased by 1.951 ms
at p95, with an A/A spread of 8.437 ms. Wall-time effects remain
inconclusive under the observed host load.

Startup discovery added about 2.5–2.8 thousand retired instructions
for the absent file, 14.2 thousand for the valid file, and 10.2–10.6
thousand for the malformed file, using the signed paired medians. These
differences exceeded the A/A instruction spread in each case. The
absent-file help case only narrowly exceeded its A/A spread. The effects
include language selection and startup work for the registered fixtures.

The full resolver harness process retired about 50 thousand more
instructions in the default case and 81 thousand more in the layered
case, again beyond A/A variation. These counts include setup and
warm-up. The in-process timing places no separate estimate on those
parts. The experiment establishes a reference for these workloads and
does not establish a release-to-release startup or production latency
regression.

## Trial record

| Method and outcome | Target | Baseline and candidate | Machine conditions | Results | Reason | Machine dependence | Originals (SHA-256) | Revisit conditions |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| <a id="trial-cli-config-discovery"></a> 2026-12-09 · CLI language override vs. file discovery · **On hold** | `apps/cli/src/lib.rs:92` and `packages/config/src/resolve.rs:504` at `8171cd5f` | `8171cd5f` in both arms. Only `AZAMI_LANG` differs. | Linux x86-64, Ryzen 9 9955HX, 32 logical CPUs. One sample at a time on logical CPU 4 with warmed caches and a shared queue slot. Host load 21.73 → 23.15 (one minute). Other host activity continued. VM status not recorded. | 30 A/A and 30 A/B pairs per case. [Case-level wall times](#wall-time-ms) and [instructions](#retired-instructions-per-process). A/A absolute p95 1.043–8.437 ms and 1,093–2,426 instructions. A/B paired medians −0.252 to +0.145 ms and +2,521 to +14,194 instructions per launch. | Measured discovery cost relative to the override. Instruction medians exceeded A/A, but no CLI p95 crossed both the 1 ms and A/A criteria. | Undetermined beyond this host. Wall time was sensitive to load. | [Paired CSV](#reproduction-data) `095255186bb28ff65121e1e59cf10f563052bfcd96b4ac8c9366997b2a58d02a` | Repeat release help/version with all three isolated config fixtures and the same override or discovery inputs. Require matching output. Investigate wall p95 only above both 1 ms and the A/A p95 spread, and compare instruction medians against A/A separately. |
| <a id="trial-resolver-batch"></a> 2026-12-09 · Resolver defaults and layered inputs · **On hold** | `packages/config/src/resolve.rs:168` at A and `packages/config/src/resolve.rs:169` at B | `d51c2b1d` → `8171cd5f` | Same serial Linux run on logical CPU 4 as CLI discovery, warmed caches, shared host load 21.73 → 23.15 (one minute). VM status not recorded. | 30 A/A and 30 A/B pairs per case, 10,000 timed resolutions per process. Defaults/layered: A/A absolute p95 0.363/1.093 ms and 948/1,242 instructions. A/B paired medians −0.003/−0.044 ms and +50,488/+81,144 instructions per process. | Wall medians were within A/A. Instruction counts include harness setup and warm-up, so the batch timing does not attribute that excess to individual resolutions. | Undetermined beyond this host and harness. | [Paired CSV](#reproduction-data) `095255186bb28ff65121e1e59cf10f563052bfcd96b4ac8c9366997b2a58d02a`. Resolver harness and collector checksums are in [the protocol](#sampling-and-interpretation). | Repeat both resolution cases with identical typed inputs and output origins. Compare the timed batch median and the whole-process instruction median against their own A/A p95 spreads. Attribute setup separately before drawing a per-resolution conclusion. |

## Reproduction data

Build the current CLI with `cargo build --locked --release -p azami --bin azami`.

For Cargo layouts without a single release `deps` directory, pass the
hashed `libazami_config-*.rlib` from the package's output directory to
`--extern` and add each dependency output directory with
`-L dependency`. Add the native build output directories with
`-L native` when linking the harness. Use a different target directory
for each revision.

<details>
<summary>Resolver harness source</summary>

```rust
use azami_config::{
    CheckSelection, Environment, Execution, Invocation, ResolveInputs, load_repository_config,
    load_system_config, load_user_config, parse_formation_workflow, resolve,
};
use std::{env, fs, hint::black_box, path::Path, time::Instant};

fn main() {
    let arguments: Vec<_> = env::args().collect();
    let root = Path::new(&arguments[1]);
    let environment = Environment::default();
    let mut invocation = Invocation::default();

    let system;
    let user;
    let repository;
    let formation;
    let inputs = match arguments[2].as_str() {
        "defaults" => ResolveInputs::default(),
        "layered" => {
            system = load_system_config(&root.join("system.toml")).unwrap().unwrap();
            user = load_user_config(Some(root), None).unwrap().unwrap();
            repository = load_repository_config(root).unwrap().unwrap();
            let definition = root.join("formation.toml");
            formation = parse_formation_workflow(&definition, &fs::read_to_string(&definition).unwrap())
                .unwrap().unwrap();
            invocation.workflow.shipping.checks = Some(CheckSelection {
                mode: None,
                full_suite: Some("check-invocation".into()),
            });
            ResolveInputs {
                system: Some(&system),
                execution: Execution::Local(Some(&user)),
                repository: Some(&repository),
                formation: Some(&formation),
            }
        }
        _ => panic!("unknown fixture"),
    };

    let resolve_once = || resolve(black_box(inputs), black_box(&environment), black_box(&invocation)).unwrap();
    let expected = resolve_once();
    for _ in 0..100 {
        black_box(resolve_once());
    }
    let start = Instant::now();
    for _ in 0..10_000 {
        black_box(resolve_once());
    }
    let elapsed = start.elapsed();
    println!("{}\n{expected:?}", elapsed.as_nanos());
}
```

</details>

<details>
<summary>Timed observations paired by sample</summary>

Pairs are zero-indexed. In AB, even pairs ran A then B, and odd
pairs ran B then A. The LF-terminated CSV block has SHA-256
`095255186bb28ff65121e1e59cf10f563052bfcd96b4ac8c9366997b2a58d02a`.

```csv
case,series,pair,a_ms,second_ms,a_instructions,second_instructions
help-absent,AA,0,11.205555,2.768272,1349886,1350426
help-absent,AA,1,2.677102,2.562267,1349212,1349675
help-absent,AA,2,2.826281,2.7092319999999996,1349581,1349068
help-absent,AA,3,2.7524509999999998,2.567627,1349634,1349252
help-absent,AA,4,3.042605,2.818384,1349501,1348909
help-absent,AA,5,8.538272,6.5478439999999996,1349085,1348041
help-absent,AA,6,4.89735,7.399574,1348532,1349110
help-absent,AA,7,3.127503,4.88715,1350120,1349249
help-absent,AA,8,2.643589,3.640892,1350157,1349592
help-absent,AA,9,3.689102,3.9990110000000003,1349093,1349143
help-absent,AA,10,3.027647,2.741964,1348682,1349363
help-absent,AA,11,3.3499689999999998,3.425329,1350032,1349915
help-absent,AA,12,3.298493,3.995112,1349470,1349690
help-absent,AA,13,4.567693,3.1664060000000003,1350008,1348588
help-absent,AA,14,3.735237,4.276609,1348884,1350096
help-absent,AA,15,4.395331,4.357380999999999,1348211,1349800
help-absent,AA,16,4.128112,4.580197,1348559,1349592
help-absent,AA,17,4.4795490000000004,3.6113880000000003,1350060,1349098
help-absent,AA,18,7.561135,4.7975520000000005,1350242,1349130
help-absent,AA,19,6.614217,4.732531,1349416,1347806
help-absent,AA,20,4.753661999999999,4.841645000000001,1349536,1348367
help-absent,AA,21,4.361088,7.8218630000000005,1348687,1349138
help-absent,AA,22,4.299913,4.769601,1348479,1349148
help-absent,AA,23,5.841463,5.729725,1348364,1350285
help-absent,AA,24,7.491888,15.977780000000001,1349792,1349579
help-absent,AA,25,5.362699,4.887992,1347941,1350367
help-absent,AA,26,6.312984,4.312596999999999,1349807,1346648
help-absent,AA,27,3.48437,4.056838999999999,1349984,1349022
help-absent,AA,28,3.2219599999999997,3.42558,1349206,1349998
help-absent,AA,29,2.947988,2.989305,1349579,1349087
help-absent,AB,0,3.386768,3.1664660000000002,1349809,1352405
help-absent,AB,1,3.305275,4.064544,1350138,1352309
help-absent,AB,2,3.350459,2.897954,1350462,1352126
help-absent,AB,3,2.918843,2.67609,1350229,1350858
help-absent,AB,4,2.965811,2.98702,1349548,1350629
help-absent,AB,5,2.518797,2.819157,1349564,1352601
help-absent,AB,6,2.728768,2.503838,1349413,1351669
help-absent,AB,7,3.0347500000000003,2.976741,1348875,1353297
help-absent,AB,8,3.169291,5.67363,1349240,1352947
help-absent,AB,9,3.544342,3.508254,1349655,1351024
help-absent,AB,10,3.313431,2.8314,1350074,1351895
help-absent,AB,11,2.5576980000000002,3.800651,1349937,1351857
help-absent,AB,12,4.333576,2.748244,1350001,1351874
help-absent,AB,13,3.800961,3.279607,1349845,1352107
help-absent,AB,14,3.5857799999999997,5.833238,1349822,1351620
help-absent,AB,15,4.712175,3.95048,1349587,1352033
help-absent,AB,16,3.819946,4.327615,1348955,1352375
help-absent,AB,17,3.924462,3.6857159999999998,1348420,1351293
help-absent,AB,18,3.5191749999999997,4.5475460000000005,1348805,1353153
help-absent,AB,19,3.5651010000000003,3.579799,1349116,1351155
help-absent,AB,20,4.201499,3.861214,1349559,1352378
help-absent,AB,21,3.435138,4.26054,1348354,1352112
help-absent,AB,22,4.532217,3.543961,1349612,1352824
help-absent,AB,23,4.261361,6.117558000000001,1349319,1352394
help-absent,AB,24,4.567944,4.842868,1349389,1352349
help-absent,AB,25,5.48128,5.559546999999999,1349016,1352734
help-absent,AB,26,10.469529999999999,8.220778,1349089,1352155
help-absent,AB,27,4.825736,7.431864,1349979,1352035
help-absent,AB,28,5.415157000000001,5.953302,1349463,1351631
help-absent,AB,29,3.7015149999999997,4.353092999999999,1349231,1352799
version-absent,AA,0,4.327956,4.499556,1219829,1221358
version-absent,AA,1,4.156325,5.4314480000000005,1222054,1221028
version-absent,AA,2,4.175381,3.423286,1221100,1221032
version-absent,AA,3,3.526459,3.872605,1221979,1220854
version-absent,AA,4,3.5256060000000002,3.9809479999999997,1221245,1220997
version-absent,AA,5,4.243157,3.198156,1221579,1221486
version-absent,AA,6,3.463581,4.065476,1222053,1221448
version-absent,AA,7,3.8678459999999997,4.570087,1221569,1221832
version-absent,AA,8,4.149993,4.031983,1221137,1221132
version-absent,AA,9,6.082884,4.588703000000001,1221387,1221505
version-absent,AA,10,6.457475,5.531233,1222375,1220592
version-absent,AA,11,3.125058,4.337103,1221514,1221100
version-absent,AA,12,3.336242,3.170824,1221040,1221597
version-absent,AA,13,3.295557,3.381748,1222541,1222321
version-absent,AA,14,4.347943,5.230893,1221750,1221961
version-absent,AA,15,3.072019,3.627307,1220875,1222403
version-absent,AA,16,3.0815170000000003,3.02399,1221891,1220749
version-absent,AA,17,4.14795,3.3071390000000003,1220657,1220223
version-absent,AA,18,4.648454,3.695584,1222557,1220338
version-absent,AA,19,3.345611,3.5352349999999997,1221852,1221132
version-absent,AA,20,3.134576,3.310645,1221874,1222029
version-absent,AA,21,3.0231670000000004,2.8260899999999998,1221467,1221142
version-absent,AA,22,3.126801,3.76276,1220861,1221380
version-absent,AA,23,2.798138,3.6831609999999997,1222389,1221580
version-absent,AA,24,3.710581,3.246705,1220619,1221473
version-absent,AA,25,3.179701,3.330182,1221955,1221105
version-absent,AA,26,3.354818,3.15799,1221528,1221053
version-absent,AA,27,3.8039359999999998,3.055118,1221410,1220764
version-absent,AA,28,3.605607,4.490029000000001,1221010,1221012
version-absent,AA,29,3.4432329999999998,3.6541870000000003,1222007,1221926
version-absent,AB,0,3.35089,4.040358,1221980,1223372
version-absent,AB,1,2.950362,4.600404,1220705,1223923
version-absent,AB,2,3.882314,3.20608,1220505,1224086
version-absent,AB,3,3.696316,3.893835,1220807,1223618
version-absent,AB,4,3.6131789999999997,5.052438,1221062,1224541
version-absent,AB,5,5.338052,4.5936520000000005,1222717,1224192
version-absent,AB,6,8.273247,3.8131839999999997,1221736,1225788
version-absent,AB,7,4.961149,4.280418,1220811,1223376
version-absent,AB,8,4.790830000000001,4.199706,1221086,1224635
version-absent,AB,9,3.4171549999999997,3.564158,1221649,1223953
version-absent,AB,10,3.72582,4.061467,1221881,1224367
version-absent,AB,11,3.625242,4.0208520000000005,1220307,1224361
version-absent,AB,12,4.340068,3.9715389999999995,1221987,1224784
version-absent,AB,13,3.9193320000000003,4.036020000000001,1221562,1223848
version-absent,AB,14,4.317095,4.108745,1222092,1223649
version-absent,AB,15,4.424756,4.107515,1221034,1223475
version-absent,AB,16,4.405751,3.488979,1222059,1224028
version-absent,AB,17,4.28731,3.553588,1221419,1224415
version-absent,AB,18,3.371228,4.314932,1221387,1224455
version-absent,AB,19,3.553137,4.892449999999999,1221187,1224119
version-absent,AB,20,3.387489,3.1258190000000003,1221382,1223388
version-absent,AB,21,4.055756,3.317538,1221147,1224781
version-absent,AB,22,4.394661,3.1575499999999996,1221989,1224332
version-absent,AB,23,9.007729000000001,10.629408,1221196,1224388
version-absent,AB,24,16.358041,5.014969,1220279,1224335
version-absent,AB,25,3.46285,3.1231240000000002,1222602,1224357
version-absent,AB,26,3.1049900000000004,3.33426,1222215,1223835
version-absent,AB,27,3.813385,3.095984,1221365,1224167
version-absent,AB,28,3.957654,4.032975,1220399,1224557
version-absent,AB,29,3.249672,3.783759,1221381,1223417
help-valid,AA,0,4.658994,4.338234,1350114,1350072
help-valid,AA,1,3.259679,4.030581,1349637,1349001
help-valid,AA,2,3.522571,3.874968,1349068,1349555
help-valid,AA,3,3.566844,3.683382,1350150,1349650
help-valid,AA,4,3.360508,3.8996560000000002,1350336,1349199
help-valid,AA,5,3.0051639999999997,3.04024,1349239,1348989
help-valid,AA,6,3.45777,3.739717,1349651,1349551
help-valid,AA,7,3.549572,4.002128,1351037,1350771
help-valid,AA,8,3.44647,3.448623,1350034,1348960
help-valid,AA,9,3.5271489999999996,3.825647,1349047,1349101
help-valid,AA,10,3.656932,3.6697859999999998,1349171,1349376
help-valid,AA,11,3.4607449999999997,3.825086,1350334,1350421
help-valid,AA,12,3.465865,3.108307,1349908,1349491
help-valid,AA,13,3.778078,3.622428,1349208,1348680
help-valid,AA,14,3.728966,3.470845,1350009,1350364
help-valid,AA,15,3.3875379999999997,3.130729,1349780,1349258
help-valid,AA,16,4.657762,3.359926,1349751,1349488
help-valid,AA,17,3.167968,2.9739269999999998,1349325,1349170
help-valid,AA,18,3.220907,3.216889,1349245,1348281
help-valid,AA,19,3.239963,3.108277,1349089,1348337
help-valid,AA,20,3.079974,3.4595730000000002,1349981,1348684
help-valid,AA,21,2.9937829999999996,3.7812639999999997,1348734,1350209
help-valid,AA,22,3.169572,3.4621679999999997,1349961,1350563
help-valid,AA,23,3.4829269999999997,2.976581,1349951,1348991
help-valid,AA,24,4.168688,3.153311,1350092,1349546
help-valid,AA,25,3.981928,3.175011,1348580,1349286
help-valid,AA,26,3.471395,4.097375,1348935,1350148
help-valid,AA,27,4.113745000000001,4.82257,1350044,1349241
help-valid,AA,28,3.443044,3.5546610000000003,1348839,1348940
help-valid,AA,29,5.194696,3.744796,1350547,1349959
help-valid,AB,0,3.891219,4.069784,1348296,1363342
help-valid,AB,1,3.6444989999999997,4.019469,1349577,1363326
help-valid,AB,2,3.812784,3.219604,1348862,1363062
help-valid,AB,3,3.452751,3.6681130000000004,1350479,1363764
help-valid,AB,4,3.561543,3.1954599999999997,1348766,1362948
help-valid,AB,5,3.16861,3.7728979999999996,1348604,1364332
help-valid,AB,6,3.501502,3.666902,1349159,1363802
help-valid,AB,7,3.57041,3.6737330000000004,1349245,1363353
help-valid,AB,8,4.0184169999999995,4.887732,1349072,1363423
help-valid,AB,9,5.539309,4.463108,1349102,1363883
help-valid,AB,10,4.976037,5.726578000000001,1348905,1363832
help-valid,AB,11,4.479269,3.758913,1349465,1363516
help-valid,AB,12,4.096132,3.861894,1349857,1364751
help-valid,AB,13,3.898174,5.348212,1349197,1363909
help-valid,AB,14,5.166343,3.902241,1349730,1363825
help-valid,AB,15,3.3952129999999996,3.94921,1348765,1363201
help-valid,AB,16,3.560072,3.521219,1350497,1363539
help-valid,AB,17,4.033606000000001,3.958405,1349354,1363574
help-valid,AB,18,4.407023000000001,4.275216,1349708,1362950
help-valid,AB,19,4.004742,3.319682,1349437,1363126
help-valid,AB,20,3.592552,3.672532,1348601,1364744
help-valid,AB,21,3.786855,4.049866,1349327,1363381
help-valid,AB,22,3.480703,4.343214,1349542,1364011
help-valid,AB,23,3.505289,3.725821,1349703,1363407
help-valid,AB,24,3.069183,3.7015849999999997,1349838,1363345
help-valid,AB,25,3.6708190000000003,4.155474,1349787,1363854
help-valid,AB,26,3.66702,3.886911,1348408,1363662
help-valid,AB,27,3.748624,3.181323,1349437,1363469
help-valid,AB,28,16.210335,3.6927190000000003,1349702,1363945
help-valid,AB,29,3.741189,3.865031,1349623,1363311
version-valid,AA,0,3.604726,3.2654810000000003,1221449,1221217
version-valid,AA,1,3.428625,3.1140679999999996,1220628,1221141
version-valid,AA,2,4.427620999999999,4.932525,1221462,1220988
version-valid,AA,3,3.996807,3.352252,1222004,1221827
version-valid,AA,4,3.2686070000000003,3.525135,1221205,1222067
version-valid,AA,5,3.185241,3.383631,1222072,1221840
version-valid,AA,6,3.013639,3.0549869999999997,1221875,1222048
version-valid,AA,7,3.8332409999999997,5.31504,1221500,1220481
version-valid,AA,8,3.2117809999999998,3.707696,1221395,1221308
version-valid,AA,9,3.960038,2.91734,1221905,1221972
version-valid,AA,10,3.191142,3.952654,1221773,1221117
version-valid,AA,11,3.5278300000000002,3.4862930000000003,1221957,1222234
version-valid,AA,12,3.314292,3.478619,1221694,1221263
version-valid,AA,13,3.513084,3.688201,1221435,1220617
version-valid,AA,14,3.289085,4.098507000000001,1221719,1221193
version-valid,AA,15,3.621647,3.83271,1221478,1221650
version-valid,AA,16,3.6701170000000003,3.2693380000000003,1221045,1221271
version-valid,AA,17,3.595028,3.378532,1221521,1220401
version-valid,AA,18,3.295106,3.514146,1221171,1221384
version-valid,AA,19,3.448913,3.9787829999999995,1221961,1220646
version-valid,AA,20,3.187094,2.86926,1221180,1220530
version-valid,AA,21,3.5594110000000003,3.079524,1221925,1221933
version-valid,AA,22,3.1393150000000003,3.606388,1221525,1221183
version-valid,AA,23,3.0117070000000004,3.032656,1221032,1221529
version-valid,AA,24,3.427192,2.876334,1221898,1221298
version-valid,AA,25,3.3123470000000004,3.181984,1221391,1221878
version-valid,AA,26,2.881584,3.61348,1221630,1221504
version-valid,AA,27,3.6530349999999996,3.739847,1220995,1221162
version-valid,AA,28,3.368614,3.620183,1221129,1221544
version-valid,AA,29,2.960832,2.83697,1221840,1221632
version-valid,AB,0,2.894437,3.2184530000000002,1221185,1236333
version-valid,AB,1,2.990196,3.2441,1221942,1236255
version-valid,AB,2,3.3359829999999997,3.004133,1220611,1235059
version-valid,AB,3,2.987922,2.838583,1222082,1235606
version-valid,AB,4,2.646174,2.561115,1221541,1235332
version-valid,AB,5,3.0002549999999997,2.685357,1222964,1235799
version-valid,AB,6,2.832562,2.9840050000000002,1221778,1235455
version-valid,AB,7,3.34057,2.870463,1221617,1235763
version-valid,AB,8,3.802976,2.984326,1221634,1235898
version-valid,AB,9,5.0016549999999995,4.086014,1221953,1236950
version-valid,AB,10,2.889499,2.752211,1222807,1235158
version-valid,AB,11,2.428047,2.546799,1221962,1235760
version-valid,AB,12,2.744278,3.175411,1221978,1237138
version-valid,AB,13,3.476245,2.908604,1220568,1235921
version-valid,AB,14,3.225767,3.644017,1221548,1235455
version-valid,AB,15,3.217901,3.6260749999999997,1221486,1236881
version-valid,AB,16,2.981338,2.6973190000000002,1220977,1235285
version-valid,AB,17,2.3995729999999997,3.9236310000000003,1221769,1235527
version-valid,AB,18,2.3931999999999998,3.8797089999999996,1221507,1235790
version-valid,AB,19,2.346793,2.615096,1221966,1235223
version-valid,AB,20,2.04969,2.8364000000000003,1221515,1235778
version-valid,AB,21,2.348709,2.5404859999999996,1221160,1235140
version-valid,AB,22,2.3889940000000003,2.6532270000000002,1221400,1235643
version-valid,AB,23,2.622029,3.025463,1221662,1235214
version-valid,AB,24,2.736412,2.258099,1222128,1235266
version-valid,AB,25,2.2634589999999997,2.23764,1222120,1234972
version-valid,AB,26,2.357675,2.405885,1221506,1236089
version-valid,AB,27,2.507704,2.3909170000000004,1221455,1235962
version-valid,AB,28,2.18966,2.4291780000000003,1221073,1235931
version-valid,AB,29,2.327709,2.415292,1221318,1235290
help-malformed,AA,0,2.2694,2.7941200000000004,1349201,1349521
help-malformed,AA,1,2.323071,2.438745,1349492,1349997
help-malformed,AA,2,2.96549,2.205149,1350204,1350084
help-malformed,AA,3,6.027000999999999,4.113224000000001,1349300,1349976
help-malformed,AA,4,2.481487,2.6284210000000003,1348945,1349985
help-malformed,AA,5,2.246858,2.351012,1350516,1349445
help-malformed,AA,6,2.273047,2.141591,1348762,1348525
help-malformed,AA,7,2.1970449999999997,2.129188,1349246,1349599
help-malformed,AA,8,2.192646,2.7127079999999997,1349629,1350220
help-malformed,AA,9,3.449385,3.200619,1350426,1348503
help-malformed,AA,10,3.139666,3.07273,1349794,1349550
help-malformed,AA,11,3.2585480000000002,2.603895,1349310,1349550
help-malformed,AA,12,3.028949,2.651474,1349918,1349716
help-malformed,AA,13,3.269158,2.994104,1349048,1349816
help-malformed,AA,14,3.0224670000000002,2.555103,1349011,1350013
help-malformed,AA,15,2.504489,9.170874000000001,1348716,1348856
help-malformed,AA,16,2.8462259999999997,2.45695,1350248,1349155
help-malformed,AA,17,2.6274599999999997,2.942758,1349635,1349615
help-malformed,AA,18,2.940414,7.112007,1349301,1349218
help-malformed,AA,19,2.711477,2.79449,1349594,1349490
help-malformed,AA,20,3.04043,3.040902,1349706,1349558
help-malformed,AA,21,4.93475,4.838009,1350682,1350186
help-malformed,AA,22,3.916848,6.259384,1349573,1348975
help-malformed,AA,23,3.377269,3.7850409999999997,1349963,1349380
help-malformed,AA,24,3.419909,3.6496380000000004,1349031,1349582
help-malformed,AA,25,2.82131,3.271783,1349561,1349514
help-malformed,AA,26,2.752161,3.249662,1349903,1349626
help-malformed,AA,27,2.370228,3.396245,1349574,1349677
help-malformed,AA,28,2.323992,2.701677,1349536,1350093
help-malformed,AA,29,2.7730810000000004,2.248671,1349714,1349263
help-malformed,AB,0,3.326434,2.713129,1349292,1359401
help-malformed,AB,1,2.515431,2.8998779999999997,1349960,1359292
help-malformed,AB,2,2.188548,2.104231,1349614,1360121
help-malformed,AB,3,2.116544,2.497956,1350231,1359816
help-malformed,AB,4,2.41953,2.438526,1349424,1360281
help-malformed,AB,5,2.557738,2.8131760000000003,1349571,1359342
help-malformed,AB,6,2.2169619999999997,2.291151,1350114,1359791
help-malformed,AB,7,2.253601,2.469283,1349531,1359883
help-malformed,AB,8,2.101858,2.1399790000000003,1350405,1360253
help-malformed,AB,9,2.171646,2.340011,1349498,1360236
help-malformed,AB,10,2.2088759999999996,2.181905,1349052,1359887
help-malformed,AB,11,4.404839,3.494879,1349951,1360095
help-malformed,AB,12,3.457068,3.24866,1349491,1359611
help-malformed,AB,13,2.9033029999999997,2.7670199999999996,1349575,1359914
help-malformed,AB,14,2.9860379999999997,3.305286,1348608,1359876
help-malformed,AB,15,2.974797,3.108497,1348552,1359281
help-malformed,AB,16,2.6968500000000004,2.39831,1349737,1359561
help-malformed,AB,17,2.3878,2.5128749999999997,1349581,1359509
help-malformed,AB,18,2.5216700000000003,2.303434,1349159,1359945
help-malformed,AB,19,2.2281419999999996,2.325995,1350320,1360376
help-malformed,AB,20,2.08181,2.3070999999999997,1349571,1358841
help-malformed,AB,21,3.427364,2.732304,1349633,1359793
help-malformed,AB,22,2.696709,2.976371,1349012,1359450
help-malformed,AB,23,3.954338,3.193567,1348527,1359955
help-malformed,AB,24,4.361528,5.492470999999999,1350312,1360691
help-malformed,AB,25,4.318728,6.100497,1349449,1360231
help-malformed,AB,26,4.101573,3.6821,1349652,1359626
help-malformed,AB,27,3.325252,17.192329,1349927,1360807
help-malformed,AB,28,3.023157,3.331203,1349040,1359079
help-malformed,AB,29,2.8323620000000003,2.984716,1350094,1359327
version-malformed,AA,0,2.642537,3.0949720000000003,1222297,1220700
version-malformed,AA,1,2.361432,2.664117,1221003,1222009
version-malformed,AA,2,2.588806,2.388061,1220578,1221905
version-malformed,AA,3,3.2472659999999998,2.475997,1222068,1221531
version-malformed,AA,4,3.199637,4.033957,1221636,1220940
version-malformed,AA,5,3.4235849999999997,3.5325,1221730,1222452
version-malformed,AA,6,3.2535480000000003,2.849253,1220988,1221089
version-malformed,AA,7,2.578217,2.577225,1222086,1220864
version-malformed,AA,8,2.6476960000000003,2.929404,1221641,1221239
version-malformed,AA,9,2.760328,2.968576,1221607,1221787
version-malformed,AA,10,3.1075959999999996,2.82123,1221045,1222406
version-malformed,AA,11,3.001227,2.865553,1221411,1222093
version-malformed,AA,12,2.860324,2.74054,1221478,1221978
version-malformed,AA,13,3.573235,3.108206,1221641,1221848
version-malformed,AA,14,2.686749,2.5127550000000003,1221238,1220797
version-malformed,AA,15,2.450587,2.909425,1222233,1220805
version-malformed,AA,16,2.4130279999999997,2.2864619999999998,1220640,1221239
version-malformed,AA,17,2.489511,2.774985,1222433,1220950
version-malformed,AA,18,2.726093,2.9066389999999998,1221145,1220676
version-malformed,AA,19,3.102646,2.6985910000000004,1221484,1221999
version-malformed,AA,20,2.997259,2.788048,1221506,1221082
version-malformed,AA,21,3.130058,3.9266250000000005,1221223,1221124
version-malformed,AA,22,2.960119,4.70523,1221310,1221605
version-malformed,AA,23,4.6260829999999995,6.058058,1220581,1221206
version-malformed,AA,24,4.829122,6.464016,1220963,1221733
version-malformed,AA,25,4.397475,7.060361,1220945,1222055
version-malformed,AA,26,6.040475,5.333934999999999,1220857,1222093
version-malformed,AA,27,4.262352,3.386036,1221004,1220028
version-malformed,AA,28,4.160212,3.708327,1221935,1221744
version-malformed,AA,29,24.334152,6.977757,1221746,1221516
version-malformed,AB,0,5.943714999999999,4.8658410000000005,1222018,1232356
version-malformed,AB,1,4.760484,4.4821729999999995,1221194,1232003
version-malformed,AB,2,5.032872,3.885098,1221155,1231853
version-malformed,AB,3,5.436337,5.0081869999999995,1221910,1231059
version-malformed,AB,4,5.143077,3.190461,1221445,1232235
version-malformed,AB,5,2.9776529999999997,3.236105,1221107,1231630
version-malformed,AB,6,3.085595,3.1652139999999997,1220705,1231704
version-malformed,AB,7,2.687461,2.980599,1221814,1230799
version-malformed,AB,8,3.743544,4.2296119999999995,1221518,1231364
version-malformed,AB,9,3.519014,3.00793,1220773,1230903
version-malformed,AB,10,2.9810280000000002,2.682721,1220805,1231602
version-malformed,AB,11,2.689725,3.037124,1221126,1231057
version-malformed,AB,12,5.19188,4.835815,1221067,1231844
version-malformed,AB,13,2.836048,2.75683,1221333,1232123
version-malformed,AB,14,2.398752,2.805,1220997,1231504
version-malformed,AB,15,4.037313,3.283363,1220908,1232462
version-malformed,AB,16,3.3378069999999997,4.109127,1221944,1231388
version-malformed,AB,17,3.379703,6.299921,1221295,1231403
version-malformed,AB,18,3.813885,4.076716,1221220,1232706
version-malformed,AB,19,3.480642,4.847176,1221517,1231572
version-malformed,AB,20,3.5787649999999998,3.314912,1221504,1232372
version-malformed,AB,21,4.756867,4.082207,1221640,1233192
version-malformed,AB,22,3.582512,3.092047,1219920,1231865
version-malformed,AB,23,3.475262,3.0597670000000003,1220614,1231993
version-malformed,AB,24,2.933741,2.694344,1221421,1231522
version-malformed,AB,25,3.423115,3.073762,1221705,1231294
version-malformed,AB,26,2.776907,3.06148,1221205,1231820
version-malformed,AB,27,2.987903,5.970264,1221736,1232513
version-malformed,AB,28,3.2356759999999998,2.890762,1221516,1231764
version-malformed,AB,29,2.766619,3.299574,1221135,1231146
resolver-defaults,AA,0,0.446704,0.527956,6023185,6023344
resolver-defaults,AA,1,0.525762,0.48738,6022631,6022770
resolver-defaults,AA,2,0.519971,0.428521,6022959,6023167
resolver-defaults,AA,3,0.569404,0.485917,6022279,6022764
resolver-defaults,AA,4,0.455592,0.445382,6022712,6023049
resolver-defaults,AA,5,0.430163,0.536422,6022575,6022564
resolver-defaults,AA,6,0.447746,0.475989,6023265,6023038
resolver-defaults,AA,7,0.669259,0.509832,6022985,6023423
resolver-defaults,AA,8,0.571669,1.423689,6023176,6022904
resolver-defaults,AA,9,0.578211,0.558193,6022684,6022593
resolver-defaults,AA,10,0.815603,0.593599,6023253,6022892
resolver-defaults,AA,11,0.54555,0.651045,6023443,6022795
resolver-defaults,AA,12,0.581236,0.515583,6023160,6023857
resolver-defaults,AA,13,0.525011,0.494744,6023216,6023514
resolver-defaults,AA,14,0.660424,0.533066,6022761,6023303
resolver-defaults,AA,15,0.539849,0.586306,6023256,6022363
resolver-defaults,AA,16,0.481619,0.509532,6023464,6023778
resolver-defaults,AA,17,0.540209,0.504934,6022571,6023529
resolver-defaults,AA,18,0.484576,0.466952,6023551,6022603
resolver-defaults,AA,19,0.482823,0.505364,6022280,6023081
resolver-defaults,AA,20,0.51428,0.508159,6022704,6023435
resolver-defaults,AA,21,1.3275,0.964171,6023241,6022724
resolver-defaults,AA,22,0.602114,0.473354,6023723,6023431
resolver-defaults,AA,23,0.490166,0.465679,6022874,6023089
resolver-defaults,AA,24,0.487892,0.445491,6022984,6022498
resolver-defaults,AA,25,0.523819,0.471092,6023487,6023369
resolver-defaults,AA,26,0.439511,0.453627,6022791,6023155
resolver-defaults,AA,27,0.484024,0.412872,6022761,6023546
resolver-defaults,AA,28,0.526304,0.459178,6023349,6023203
resolver-defaults,AA,29,0.450973,0.676304,6022795,6023211
resolver-defaults,AB,0,0.56753,0.56746,6023251,6073934
resolver-defaults,AB,1,0.556148,0.556751,6023414,6073563
resolver-defaults,AB,2,0.564154,0.660474,6024067,6073460
resolver-defaults,AB,3,0.561279,0.500435,6023214,6073188
resolver-defaults,AB,4,0.489274,0.55103,6022760,6074021
resolver-defaults,AB,5,0.817367,0.522436,6022964,6073438
resolver-defaults,AB,6,0.52485,0.63159,6023564,6074213
resolver-defaults,AB,7,0.456202,0.52454,6023147,6073950
resolver-defaults,AB,8,0.536113,0.530721,6023576,6074086
resolver-defaults,AB,9,0.576607,0.523818,6022668,6073507
resolver-defaults,AB,10,0.583891,0.524801,6022754,6074156
resolver-defaults,AB,11,0.49764,0.476479,6022769,6073187
resolver-defaults,AB,12,0.515243,0.733852,6022839,6074169
resolver-defaults,AB,13,0.641519,0.575916,6023417,6073314
resolver-defaults,AB,14,0.566229,0.50825,6023558,6073418
resolver-defaults,AB,15,0.590223,0.584503,6023656,6073299
resolver-defaults,AB,16,0.485958,0.595233,6023412,6073386
resolver-defaults,AB,17,0.500174,0.485447,6023126,6073628
resolver-defaults,AB,18,0.453025,0.56179,6023373,6072933
resolver-defaults,AB,19,0.467914,0.473375,6023201,6074040
resolver-defaults,AB,20,0.468265,0.57872,6022399,6073729
resolver-defaults,AB,21,0.550288,0.626231,6023415,6073556
resolver-defaults,AB,22,0.536982,0.50294,6023032,6073608
resolver-defaults,AB,23,0.523959,0.489454,6023408,6073654
resolver-defaults,AB,24,0.600022,0.469447,6023410,6073362
resolver-defaults,AB,25,0.523538,0.555848,6023144,6074389
resolver-defaults,AB,26,0.504082,0.541762,6022840,6073364
resolver-defaults,AB,27,0.490045,0.459178,6023519,6073772
resolver-defaults,AB,28,0.486148,0.546181,6023238,6073277
resolver-defaults,AB,29,0.53489,0.508821,6023013,6074113
resolver-layered,AA,0,2.236529,2.262557,32501913,32502344
resolver-layered,AA,1,2.519907,2.066551,32501916,32501334
resolver-layered,AA,2,2.423769,2.279829,32502063,32502224
resolver-layered,AA,3,2.457451,2.53158,32502264,32501848
resolver-layered,AA,4,2.275743,2.36024,32500991,32502310
resolver-layered,AA,5,2.145448,2.024212,32502276,32501919
resolver-layered,AA,6,2.325135,1.919656,32501879,32501839
resolver-layered,AA,7,2.088162,2.071771,32501249,32501192
resolver-layered,AA,8,2.330675,2.116034,32501573,32501616
resolver-layered,AA,9,2.147432,2.028008,32501804,32501783
resolver-layered,AA,10,1.947438,2.168611,32501834,32502305
resolver-layered,AA,11,3.646783,2.037967,32501610,32501643
resolver-layered,AA,12,2.386289,2.150949,32502377,32502243
resolver-layered,AA,13,2.405475,3.498316,32502612,32502651
resolver-layered,AA,14,2.557077,2.556968,32501271,32501174
resolver-layered,AA,15,2.369767,3.271993,32501900,32502351
resolver-layered,AA,16,2.324282,2.119771,32502140,32501022
resolver-layered,AA,17,2.131962,2.390025,32501643,32501993
resolver-layered,AA,18,2.048628,2.027559,32501737,32502378
resolver-layered,AA,19,1.90548,2.09808,32502022,32501325
resolver-layered,AA,20,2.386528,1.925257,32501647,32501291
resolver-layered,AA,21,1.998142,1.866136,32501638,32501798
resolver-layered,AA,22,2.016507,1.909467,32501545,32501192
resolver-layered,AA,23,1.768313,2.072371,32501777,32501470
resolver-layered,AA,24,1.838916,1.71267,32501585,32502428
resolver-layered,AA,25,2.137704,1.869222,32502036,32501273
resolver-layered,AA,26,1.919686,1.842401,32501878,32501997
resolver-layered,AA,27,1.758156,1.763575,32502191,32501913
resolver-layered,AA,28,1.685639,1.89448,32502483,32501967
resolver-layered,AA,29,1.716878,1.874281,32501079,32502321
resolver-layered,AB,0,1.797157,1.942949,32501502,32582737
resolver-layered,AB,1,1.912604,1.927291,32502019,32582872
resolver-layered,AB,2,1.808869,1.760299,32501840,32583412
resolver-layered,AB,3,1.893187,1.79846,32502688,32582085
resolver-layered,AB,4,1.854826,1.764786,32501529,32583112
resolver-layered,AB,5,1.790414,1.876846,32501462,32582368
resolver-layered,AB,6,1.887988,1.936728,32501982,32582360
resolver-layered,AB,7,1.854966,2.019833,32502283,32583053
resolver-layered,AB,8,2.422976,1.980189,32502652,32583917
resolver-layered,AB,9,1.938681,1.913785,32502320,32582586
resolver-layered,AB,10,1.886494,2.004855,32501711,32582161
resolver-layered,AB,11,1.988025,2.160497,32501656,32582856
resolver-layered,AB,12,2.190232,1.832112,32501860,32582665
resolver-layered,AB,13,1.972686,1.865225,32501188,32583091
resolver-layered,AB,14,2.090054,1.859703,32502283,32582882
resolver-layered,AB,15,1.982484,1.868701,32501381,32583515
resolver-layered,AB,16,1.844996,1.954081,32502522,32582908
resolver-layered,AB,17,1.817185,1.930527,32501968,32582639
resolver-layered,AB,18,2.404552,1.890543,32501783,32582871
resolver-layered,AB,19,1.983416,1.943631,32501766,32583611
resolver-layered,AB,20,2.064808,1.770377,32502576,32582361
resolver-layered,AB,21,1.963629,1.7716,32501228,32582979
resolver-layered,AB,22,1.907073,1.777661,32501459,32582851
resolver-layered,AB,23,2.026947,1.822746,32501848,32582881
resolver-layered,AB,24,1.910209,2.019884,32501431,32583187
resolver-layered,AB,25,1.834328,1.938441,32501258,32582539
resolver-layered,AB,26,1.89496,1.915328,32501142,32583625
resolver-layered,AB,27,1.780136,1.78275,32501592,32582067
resolver-layered,AB,28,1.895171,1.791707,32501568,32582796
resolver-layered,AB,29,1.982774,1.917722,32501907,32583488
```

</details>
