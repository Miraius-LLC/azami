+++
date = "2026-12-21"
topic = "check"
trial_kind = "wall"
title = "Run the CLI tests without the bundled terminal plugin"
status = "On hold"
result = "After review, the Linux checks took 31.77 s and 43.88 s. Nextest took 66.99 s and passed all 389 eligible tests."
reason = "The follow-up added 35.22 s over the faster check. Its 12.11 s baseline spread also exceeded the registered limit."
+++

# Run the CLI tests without the bundled terminal plugin

## Preregistration

Measure the elapsed wall time of replacing the standalone compile check in
`.github/workflows/ci.yml:98` with a nextest run. Use the same candidate
source for both arms to isolate the command change. Keep the dependency
graph and the standalone CLI help checks. The nextest arm must run every
eligible test successfully.

On one Linux development host, serially prepare three empty Cargo targets
by running the preceding CI command,
`cargo run --quiet --locked -p azami --no-default-features -- team --help`.
Use the checked-in toolchain and default profiles. Use a RAM-backed SQLite
fixture directory as in the workspace CI stage. Keep queue time and help
preparation outside the timed commands. Run A, A, B once, with a separate
prepared target per sample. A is
`cargo check --locked -p azami --no-default-features --tests`; B is
`cargo nextest run --locked -p azami --no-default-features`.
Record command wall time, exit and applicable test counts. If preparation
fails or a command cannot be measured, record the attempt. Adopt the
replacement only if all tests pass and the added wall time relative to
the faster A is at most 30 seconds with an A/A spread at most 10 seconds.
The estimate applies to this host and does not measure a GitHub Actions
runner.

Repeat the same comparison on an ARM64 macOS development machine while
the Linux trial waits for shared capacity. Use its default SQLite
fixture location. That comparison is diagnostic and cannot establish
the cost on the Ubuntu CI host.

## Conditions

The feature-neutral fixture changes are at
`7d1b42c653ca10bcd799ee2b6f6defa2d7b7795d`, based on
`cb5092d22138334b27119d7354149d1c093cedd8`. The timing arms use
separate Cargo targets and the preceding help command as their only build
warm-up. Queue time is excluded. Other workloads can occupy a separate
slot. VM status and CPU clocks are not measured.

## Results

For the original macOS correctness run, nextest reported 400 passed and
99 failed out of 499, with 40 ignored. Two of the failures were stopped
after waiting for Herdr fixture traffic. The corrected macOS run passed
all 409 eligible tests with 40 ignored. Of the 99 failing tests, 90
require bundled Herdr and nine also exercise the standalone CLI. The
focused bundled-feature run passed 56 tests.

The original correctness logs contain workstation paths. The checksums
below identify the restricted originals, available from the maintainers.

| Correctness log | SHA-256 |
| --- | --- |
| Baseline, Herdr off | `a963e59f354473399e48f03d2eb0bb3466a8ec7f1ef753a459962289ff6b0cc8` |
| Corrected, Herdr off | `e0f9090c17abf08fa97df38b152926e87040295ab01d3f080ac38f7a02f053c8` |
| Corrected, bundled selection | `9f7e62d1d4b7891994e2f141df7df6b6e5a7df08c6e386d4d89ec56fd546baf0` |

The macOS diagnostic used 18 logical CPUs, an ARM64 host running macOS
27.3, Rust 1.100.1, and nextest 0.9.154. One-minute load fell from 33.21 to
12.44. The two checks took 34.53 and 22.67 seconds. Nextest took 49.31
seconds, including 17.411 seconds of test execution. The increase over
the faster check was 26.64 seconds, but the 11.86-second A/A spread
exceeded the registered variance limit.

The Linux comparison used 32 logical CPUs on an x86-64 host with kernel
7.3.6, Rust 1.100.1, and nextest 0.9.154. One-minute load fell from 20.23
to 10.02. The checks took 33.75 and 36.75 seconds, a 3.00-second A/A
spread. Nextest took 63.08 seconds, including 16.506 seconds of test
execution. All 387 eligible tests passed, with 32 ignored and exit 0.
The elapsed increase was 29.33 seconds over the faster check and 26.33
seconds over the other check. Both platforms completed two check samples
and one nextest sample, all with exit 0.

The [sample journal](herdr-off-test-execution-samples.tsv) includes the
CLI binary digest after each help warm-up. Its SHA-256 is
`33e80e6e3da3d4984abfdbbc824290e0193910842824ce2319330292474cf7ff`.

The Linux timing log SHA-256 is
`30b4d81c2da86983020f4169470bcf82a392c75e6b5b8d86af2e55bb36f170f3`.
The macOS timing log SHA-256 is
`3ca0cf51d17d4398a9a0b009b2197c408ae1abe9c655fc06f9b362618027d1cc`.

## Decision

Replace the standalone compile-only check with nextest. The Linux
comparison passed the correctness and timing criteria. Set the same
RAM-backed SQLite fixture directory used by the workspace CI stage.
This result depends on the machine, cache state, and parallel load.
It is close to the threshold and does not estimate the elapsed time
of the whole GitHub Actions job.

## Revisit conditions

Compare the same two commands after the same help warm-up on a GitHub
Actions runner if the standalone step routinely adds more than
30 seconds. Check the selected test count and exit status alongside
the elapsed time.

## Follow-up preregistration

After review, repeat the Linux A/A and nextest sample with the native
seated CLI test and the shared managed Worker replacement test. Use the
same entry points, separate prepared targets, and the original
30-second increase and 10-second spread criteria. Confirm the new tests
first on Linux without Herdr and on macOS with Herdr bundled. Record the
Linux result separately from the original qualification.

## Follow-up conditions and correctness

The follow-up used `ae35fb691c3ff569098590ed2f7428b2ef153ba0`.
The native fixture registered two isolated controlling terminals, recorded
a Result, and closed its Assignment from the CLI. After the server's
Message reply was discarded, reconciliation returned the same Command ID,
the Ledger held one Message Event, and the recipient read the original
body. The managed replacement fixture paused the replacement handshake
after the activation was committed. The installer disconnected while
the same Receipt socket remained reachable. Both cases passed with
bundled Herdr on macOS and without bundled Herdr on Linux.

The repeated timing used the same Linux host, Rust and nextest versions.
Both compile checks passed at 31.77 and 43.88 seconds. Their spread was
12.11 seconds, above the preregistered 10-second limit.

Nextest took 66.99 seconds, including 18.279 seconds of test execution.
It passed all 389 eligible tests with 32 ignored and exit 0. The increase
was 35.22 seconds over the faster check and 23.11 seconds over the other.
One-minute load changed from 9.05 to 11.22.

The [follow-up journal](herdr-off-test-execution-follow-up.tsv) has SHA-256
`f0dcac0ceeac17231bb1b56e9ab69fe50a61c13337c760255e645a233fc548b1`.
The restricted Linux follow-up log has SHA-256
`a446fa95e0dbc62e414c8bf600f2ee157b255148a7026cb1bbe65cec5dc7d1d2`.

## Follow-up decision

Keep the CI compile check and the new test coverage. The follow-up did
not meet either timing criterion for replacing the CI step. A new
comparison can use the same help warm-up and command pair on hosted CI
once it can hold the two baseline checks within 10 seconds of each other.
Apply the original 30-second elapsed increase limit.
