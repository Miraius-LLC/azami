# Workspace check and developer wait before v0.0.1

## Question and decision criteria

A cold Cargo target should spend more CPU work compiling than a warm
target. Separate shared admission from active check time. Compare the
workspace check, build phases, and individual nextest tests. Prefer
user-mode retired instructions for CPU work and use elapsed time for
developer wait. Investigate changes that exceed A/A variation and preserve
the same validation and test outcomes. Series A flagged phases above 10%
or 1 s of warm wall time. Series B required an estimated saving of at least
10% and 1 s before pursuing an improvement. Both treat different validation
or test outcomes as a reason to stop the comparison.

Both series measured revision `98f5b9d3595d09d77410770a9ee5e25ea8261c48`
independently. They used the same shared-development entry point,
`mise run check:shared`, and retained the repository's
[validation sequence](https://github.com/Miraius-LLC/azami/blob/98f5b9d3595d09d77410770a9ee5e25ea8261c48/xtask/src/main.rs#L46-L60).
Both reused a downloaded Cargo registry and the host's OS caches. Cold
means an empty compilation target. Warm means reusing its previous build
artifacts with the same inputs. The serial samples share an active
development machine with other workloads. Both used the same Cargo.lock digest, SHA-256
`bce3847d08e55c18515c2656fd9da98ebdb89cfa59e5ce21d42726ce0ddfd012`.
Later release fixes were outside this measured baseline.

## Conditions

| Setting | Series A | Series B |
| --- | --- | --- |
| Machine | AMD Ryzen 9 9955HX, x86_64, 32 eligible logical CPUs | Same CPU model, 32 eligible logical CPUs, 53 GiB RAM |
| OS and toolchain | Linux 7.3.6-3-cachyos, ext4, Rust 1.100.1 (`20ddd0171`), nextest 0.9.152, mise 2026.12.3, perf 7.3.7-1 | Same kernel and Rust and nextest versions, ext-family filesystem |
| Build profile | Default debug profile | Debug profile with debug information disabled |
| Test concurrency | CPU affinity 0–7, eight Cargo jobs and eight nextest workers | Independently configured; the record does not identify a CPU pin or worker count |
| Check order | Cold A, warm A1, warm A2, cold B, with warm runs on the same target A | Cold then two warm runs; build and check used separate targets |
| Output check | The same 46 successful test identities in all completed samples; PostgreSQL integration skipped; six OpenSpec items passed | Same test counts; sorted passing test names had SHA-256 `56e2b64c82d3b8f739f4b36d1747339a7e2f1c986c51b9d906ebfb4e8bd8549e` |

Series A compares cold A with warm A1, then reverses order with warm A2
and cold B. Warm A1 and A2 form the A/A control. Series B's warm A and B
form its A/A control. Its single cold sample is descriptive. Cross-series
differences reflect distinct profiles, workloads, and shared-machine
conditions. They do not isolate the effect of removing debug information.

## Workspace check

For the shared admission and active spans, use the queue's own elapsed
time. Series A also measured complete entry-point wall time and wrapped
`cargo xtask check` with `perf stat -e instructions:u`. Counter coverage
was 100% for the recorded samples. Series B measured whole-check wall
time and instrumented CPU instructions on the separately run build below.

### Series A check

| Sample | Queue (s) | Active (s) | Total (s) | User instructions | Load at exit |
| --- | ---: | ---: | ---: | ---: | ---: |
| Cold A | 1,149 | 182 | 1,332.91 | 1,399,588,309,428 | 67.50 |
| Warm A1 | 973 | 8 | 982.69 | 8,162,490,584 | 47.42 |
| Warm A2 | 380 | 32 | 412.85 | 8,162,825,147 | 77.00 |
| Cold B | 154 | 197 | 352.47 | 1,399,617,618,158 | 62.88 |

| Phase (s) | Cold A | Warm A1 | Warm A2 | Cold B |
| --- | ---: | ---: | ---: | ---: |
| Cargo metadata | 0.055 | 0.035 | 0.032 | 0.034 |
| OpenSpec, bracketed | 1.281 | 0.749 | 0.574 | 0.699 |
| rustfmt | 0.264 | 0.177 | 0.765 | 1.484 |
| Clippy command | 57.643 | 2.460 | 5.191 | 72.614 |
| nextest command | 112.100 | 2.729 | 16.061 | 107.180 |
| nextest test execution | 0.627 | 0.730 | 2.195 | 0.649 |
| Doc-test command | 3.841 | 1.827 | 8.270 | 5.993 |

Time subprocesses without changing their arguments. Bracket OpenSpec with
the end of Cargo metadata and the start of rustfmt; that interval also
contains the dependency policy evaluation. Cargo's cold Clippy and nextest
build markers were 57.40 and 110 s in cold A, and 72 and 102 s in cold B.
The corresponding warm markers were 2.35 and 1.36 s in A1 and 5.08 and
9.67 s in A2. Command timing includes work beyond compilation, and nextest
execution is part of the nextest command time.

The four admission waits have nearest-rank p50/p95/p99 of
380/1,149/1,149 s. Cold active time was 182/197/197 s (n=2) and warm active
time was 8/32/32 s (n=2). At these sample sizes p95 and p99 are maxima.
The two ordered cold-minus-warm active differences were 174 and 165 s.
Warm A/A differed by 24 s in active wait while its instructions differed by
334,563, about 0.0041%. Cold target checks do about 171 times the CPU work
of the warm samples in this matrix.

To reproduce Series A's scheduling, use `mise run check:shared` with
`CARGO_BUILD_JOBS=8`, `NEXTEST_TEST_THREADS=8`, and CPU affinity 0–7.
Set `CARGO_TARGET_DIR` per the sample order. Use empty directories for the
cold samples, retain A's artifacts for both warm runs, and leave the
compiler cache disabled. Instrument `cargo xtask check` inside the shared
queue, so the PMU measurement begins after admission.

### Series B check and standalone build

| Check sample | Queue (s) | Active (s) | Clippy compile reported (s) | nextest compile reported (s) | nextest tests (s) | Doctest compile reported (s) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Cold | 1,109 | 103 | 46.99 | 39.79 | 0.619 | 3.78 |
| Warm A | 1,148 | 8 | 2.44 | 0.71 | 0.545 | 0.29 |
| Warm B | 376 | 12 | 5.38 | 0.75 | 0.663 | 0.25 |

Series B's whole-check active A/A difference was 4 s. The queue took
91.5–99.3% of queue-plus-active time across the three checks. The queue
p50/p95/p99 was 1,109/1,148/1,148 s (n=3). The single cold observation was
103 s active, and warm active p50/p95/p99 was 8/12/12 s (n=2). Series A
measured higher cold active times (182–197 s) and a wider warm range
(8–32 s). The build profiles and machine load varied between series. The standalone
build used `cargo build --locked --offline -p azami --bin azami` with JSON
output and a separate target. The one-minute load checkpoints during the
build and startup block ranged from 67.43 to 69.22. All standalone PMU
samples reported 100% coverage.

| Standalone build | Wall (s) | User instructions | Maximum RSS (KiB) |
| --- | ---: | ---: | ---: |
| Empty target | 43.27 | 424,233,669,321 | 505,928 |
| Warm A | 7.46 | 477,483,428 | 68,404 |
| Warm B | 0.78 | 477,420,984 | 72,476 |

Warm build A/A differed by 6.68 s but by only 0.013% in instructions.
This supports retaining elapsed time as a developer-wait metric while
using instructions for comparisons of CPU work.

## Nextest timing

Test timing was collected with `NEXTEST_STATUS_LEVEL=pass`. Rank by the
median of the four Series A timings, after deduplicating repeated output.
Each row retains the run order.

| Series A test | Cold A / warm A1 / warm A2 / cold B (ms) |
| --- | --- |
| [Binding regeneration](https://github.com/Miraius-LLC/azami/blob/98f5b9d3595d09d77410770a9ee5e25ea8261c48/packages/protocol/tests/generated.rs#L16) | 563 / 672 / 1,676 / 588 |
| [Release tag guard](https://github.com/Miraius-LLC/azami/blob/98f5b9d3595d09d77410770a9ee5e25ea8261c48/xtask/tests/release_version_guard.rs#L87) | 237 / 376 / 1,129 / 277 |
| [Create and migrate SQLite](https://github.com/Miraius-LLC/azami/blob/98f5b9d3595d09d77410770a9ee5e25ea8261c48/packages/storage/tests/sqlite.rs#L9) | 100 / 246 / 367 / 76 |
| [SQLite restart and replay](https://github.com/Miraius-LLC/azami/blob/98f5b9d3595d09d77410770a9ee5e25ea8261c48/packages/storage/tests/ledger.rs#L8) | 110 / 233 / 483 / 40 |
| [SQLite compatibility](https://github.com/Miraius-LLC/azami/blob/98f5b9d3595d09d77410770a9ee5e25ea8261c48/packages/storage/src/sqlite.rs#L112) | 126 / 180 / 563 / 103 |

| Series B test | Cold / warm A / warm B (ms) |
| --- | --- |
| [Binding regeneration](https://github.com/Miraius-LLC/azami/blob/98f5b9d3595d09d77410770a9ee5e25ea8261c48/packages/protocol/tests/generated.rs#L16) | 615 / 543 / 661 |
| [Release tag guard](https://github.com/Miraius-LLC/azami/blob/98f5b9d3595d09d77410770a9ee5e25ea8261c48/xtask/tests/release_version_guard.rs#L87) | 338 / 268 / 293 |
| [SQLite restart and replay](https://github.com/Miraius-LLC/azami/blob/98f5b9d3595d09d77410770a9ee5e25ea8261c48/packages/storage/tests/ledger.rs#L8) | 141 / 153 / 155 |
| [SQLite compatibility](https://github.com/Miraius-LLC/azami/blob/98f5b9d3595d09d77410770a9ee5e25ea8261c48/packages/storage/src/sqlite.rs#L112) | 148 / 144 / 145 |

Series B's independent OpenSpec wall samples were 3.17, 1.12, 4.88, and
0.61 s. Its independent formatting samples were 0.40, 1.41, 0.55, and
2.51 s.

## Follow-up decisions

- **Hold tuning shared check admission pending a scheduling decision.**
  Record queue and active time separately. Queue waits exceeded 11 minutes
  in two of four checks in Series A and two of three in Series B.
  Instrumentation is low effort. A scheduling change requires comparison
  at fixed workload and capacity.
- **Hold changing build-cache defaults.** Both series saw less active
  build work after warming the target. Try a controlled comparison with
  the existing [optional cached entry point](https://github.com/Miraius-LLC/azami/blob/98f5b9d3595d09d77410770a9ee5e25ea8261c48/.config/mise.toml#L21-L28).
  The measured cold/warm contrast is a cache-state comparison. It gives
  no estimate of the additional benefit of sccache. A paired benchmark
  is low effort. Changing defaults is medium effort.
- **Hold structural test optimizations.** Binding regeneration and the
  release tag guard are profiling candidates. The two tests run alongside
  other tests, so the sum of their observed times does not establish a
  whole-check saving. Preserve the checked-in binding equality and actual
  pre-push assertions in any follow-up. Profiling is low effort.
