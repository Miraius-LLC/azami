+++
[[trials]]
date = "Unknown"
topic = "check"
trial_kind = "wall"
title = "Initial Apple Silicon workspace check"
status = "Stopped"
reason = "Nextest stopped after two failures, leaving 252 tests unrun."
anchor = "results"
revisit_when = "Require both failed CLI tests to pass on macOS before collecting a complete workspace check. The subsequent comparison used the corrected revision."

[[trials]]
date = "Unknown"
topic = "check"
trial_kind = "wall"
title = "Cold and warm workspace checks across macOS and Linux"
status = "On hold"
reason = "The host, load and test selection differed, limiting the comparison to baseline observations."
anchor = "timing-results"
revisit_when = "Repeat matched revisions with the same cache and test selection and collect paired wall timings under controlled load."
+++

# Workspace check on Apple Silicon macOS

Can the workspace check run on a separate Apple Silicon macOS machine at
the same `develop` revision as the Linux development machine? This first
cross-machine check records compatibility and the elapsed time of one run.

## Procedure

Use a clean checkout of revision `6221b07` and the standard tools
described in the [development guide](../../development.md). Run one check
from the checkout root after other scheduled checks on the machine finish.
Record elapsed wall time, the exit status, and the first diagnostic from
each failing stage. Compare failures with Linux evidence at the same
revision when available.

```sh
mise run check
```

A passing result requires exit 0 from the check. Record skipped stages
separately. Docker is unavailable on the macOS machine, so tests that
require it are outside the scope of this run.

## Results

The macOS check ran once at `6221b076b5e3af495c2e259b616aec30ad93b95c`
on Apple Silicon (`arm64`, 18 logical CPUs) with macOS 27.2.1, Rust
1.100.1, and mise 2026.12.6. It used the standard local check and debug test
profile. Background load and build-cache state were not measured. The
checkout was clean before and after the run.

| Measurement | Result |
| --- | --- |
| Elapsed wall time | 36 seconds for one run, including tool and build stages |
| Exit status | 1, from the nextest stage |
| OpenSpec | 20 passed |
| Workspace tests | 94 passed, 2 failed, 5 skipped, and 252 left unrun when nextest stopped after failures |
| Docker and PostgreSQL | No Docker was available. Tests requiring Docker were outside scope. The default check also skipped the PostgreSQL integration suite, which requires the disposable CI service. |
| Documentation tests | Not reached |

## Failures

Both failures came from `azami::cli_smoke` after the compile and lint stage.

- `worker_connection::worker_enrollment_is_operator_only_single_use_and_survives_server_restart`
  expected stderr to contain `owner-only` at
  `apps/azami/tests/cli_smoke.rs:2363`. The preceding checks for exit 78
  and the `invalid_configuration` code passed. With the environment
  cleared, a read-only CLI probe selected Japanese from the OS preferences.
  Explicit English selected the English help. This points to an
  English-text assertion that depends on the OS display locale.
- `hook_receipt_sends_only_framed_metadata_to_the_local_worker` reached
  `Worker did not receive the hook submission: Elapsed(())` at
  `apps/azami/tests/cli_smoke.rs:2567`. The CLI had exited successfully
  without emitting output. The Worker checks Unix socket peer credentials
  before reading the report. On macOS, that lookup also requests
  `LOCAL_PEEREPID`. In an isolated socket probe, the lookup succeeded
  while the peer was alive and returned `ENOTCONN` after it exited.
  This is consistent with a race between the hook process exit and the
  Worker's credential check. The failing check did not capture the socket
  error directly.

## Linux comparison

On Linux, the same revision passed both failing test cases in one targeted
run of the `azami` `cli_smoke` binary with the nextest `ci` profile. The
comparison selected only these two test cases and exited 0. The initial macOS
workspace check stopped at the first failing stage. The 36-second
time to failure is excluded from the completed-run timing comparison.

## Follow-up at revision `0517dd3`

Both macOS fixes were present in the clean checkout of
`0517dd318edd4bfefd7bc16cecb158330f4d1a6e`. A separate preflight
`mise run check` took 33 seconds and exited 0. Nextest passed 358 tests
and skipped five. Both previously failing tests passed. This preflight
is separate from the timing samples.

### Timing procedure

Run three cold/warm pairs on each operating system at that same revision.
Use a new, empty Cargo target directory inside the dedicated worktree for
each cold sample. Run the warm sample immediately afterward with the same
target directory and unchanged inputs. Retain dependency downloads and OS
caches. Use the standard debug build, the same check entry point, and
serial trials. Record the elapsed wall time for `mise run check`, its exit
status, and the nextest summary. Exclude time waiting for the shared queue.

For the macOS series, reserve a period without competing builds or tests
and record load and concurrent activity. Treat samples from a shared
Linux host as reference values and record the same observations. Record the three samples, their median and range, and
the ratio of the Linux median to the macOS median for each cache
condition. Record any differences in test selection.

### Timing results

All six macOS timing samples exited 0. Each passed 358 nextest tests
and skipped five. OpenSpec passed 20 items per run.

| Operating system | Cargo target state | Samples (seconds) | Median (seconds) | Range (seconds) |
| --- | --- | --- | --- | --- |
| Apple Silicon macOS | Empty | 31.20, 31.97, 32.55 | 31.97 | 31.20–32.55 |
| Apple Silicon macOS | Warm | 4.24, 4.27, 4.26 | 4.26 | 4.24–4.27 |
| Shared Linux | Empty | 237.65, 167.41, 241.46 | 237.65 | 167.41–241.46 |
| Shared Linux | Warm | 15.46, 12.24, 11.78 | 12.24 | 11.78–15.46 |

All six Linux timing samples exited 0, with 363 nextest tests passed and
five skipped in each. Each pair held one slot in the shared check queue.
Other work continued on the machine, including Rust and C compilation,
Git operations, and processes from other projects. Load averages measured
immediately before each sample were:

| Pair | Before cold (1, 5, 15 minutes) | Before warm (1, 5, 15 minutes) |
| --- | --- | --- |
| 1 | 49.19, 56.88, 55.60 | 52.96, 53.88, 54.45 |
| 2 | 71.90, 56.37, 54.12 | 51.15, 54.19, 53.74 |
| 3 | 50.50, 53.67, 53.61 | 48.81, 55.67, 54.73 |

The shared Linux median was 7.43 times the quiet macOS median with an
empty target directory and 2.87 times with a warm target directory.
These are observed elapsed-time ratios for the same revision and
command under the recorded conditions. Host load, hardware, and test
selection differed, so the ratios cannot isolate the effect of the
operating system.

## Trial records

- **Stopped — initial workspace check.** Target: `.config/mise.toml:18` (workspace check task at both revisions). Baseline: `6221b076b5e3af495c2e259b616aec30ad93b95c`; candidate: `0517dd318edd4bfefd7bc16cecb158330f4d1a6e` for the separate follow-up. Conditions: Apple silicon, macOS 27.2.1, 18 logical CPUs, local debug profile; VM, CPU affinity, concurrent work, cache state, and load were not recorded. Result: 36 s to exit 1 (one run, zero pairs); A/A and A/B: Not measured. Reason: nextest stopped after two failures; 252 tests were left unrun. Machine dependence: compatibility differed across the observed environments, and timing dependence was not isolated. Original log SHA-256: not recorded. Resume when the two failed CLI tests pass on macOS at a fixed revision; require exit 0 from `mise run check` before including timing samples. The follow-up cleared this condition.
- **On hold — cross-host workspace-check baseline.** Target: `.config/mise.toml:18` at `0517dd318edd4bfefd7bc16cecb158330f4d1a6e`, used on both hosts; no separate code candidate. Conditions: Apple silicon macOS with competing checks paused and shared x86-64 Linux with the load and concurrent work listed above; macOS load, VM and CPU affinity are absent from the retained measurement record. Result: three cold/warm pairs per host, median wall time 31.97/4.26 s on macOS and 237.65/12.24 s on Linux; same-condition A/A and code A/B: Not measured. The macOS preflight at the same commit took 33 s and exited 0 (one separate run). Reason: baseline observation; host and test selection differed. Machine dependence: yes, for these elapsed times. Original timing log SHA-256: not recorded. Resume a controlled comparison using the same checkout, matched test selection and cache state, `mise run check` wall time, and exit 0 for every sample. A timing adoption threshold was not recorded.
