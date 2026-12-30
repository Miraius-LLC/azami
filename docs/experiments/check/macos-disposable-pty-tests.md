+++
date = "2026-12-30"
topic = "check"
trial_kind = "wall"
title = "Run disposable PTY tests in the macOS workspace check"
status = "Declined"
reason = "One of 20 consecutive macOS runs failed when its PTY peer exited."
revisit_when = "Run the same ten-test workload and compare against zero failures in 20 runs and at most 15 seconds of added workspace test time."
+++

# Disposable PTY tests in the macOS workspace check

## Preregistration

Run the ten existing tests against disposable controlling terminals, with
the current timeouts and expectations. Use a warmed build and the ordinary
CI Nextest profile and parallelism. Run 20 consecutive invocations with
retries disabled. Adopt the macOS defaults only if all runs pass and the
added workspace test time stays within 15 seconds.

Compare the ordinary workspace Nextest phase before and after the change.
Also record the selected tests' spread and cumulative wall time. The workspace
phase has one sample per revision, so its difference includes unrelated
run-to-run variation.

## Conditions

- Baseline is `6179cc42b3c958254f07d82c207df48c2ba22509`. The candidate
  is the revision containing this record.
- Desktop macOS 27.3 host, Apple M1 Max with 10 CPU cores and 64 GiB RAM.
  Rust 1.101.0 and Nextest 0.9.154, using the workspace test build profile.
  Initial 1-, 5-, and 15-minute load averages were 10.44, 8.99, and 9.22.
  Build and test invocations used one shared heavy-check slot sequentially.
- Entry point is `xtask/src/main.rs:297`, `run_workspace_tests`. The phase
  runs `cargo nextest run --workspace --locked --profile ci`. For baseline
  sampling select the ten PTY cases by exact test name and use
  `--run-ignored only --retries 0 --no-fail-fast`. Fixtures are the three
  native seat acceptance tests, the live terminal identity test, and the
  six direct delivery tests requiring disposable controlling terminals.

## Results

| Sample | Result |
| --- | --- |
| Unchanged focused suite | 19 of 20 invocations passed. Test executions passed 199 of 200. |
| Cumulative time | 78.000 s invocation wall time, including the warm Cargo and Nextest invocation overhead. Nextest reported 49.315 s in total. The initial build is excluded. |
| Nextest duration per sample | 2.410 s median, 1.792–3.214 s range. |
| Failure | Sample 14, Nextest exit 100. `worker_delivers_pending_work_to_a_stored_claude_binding` failed at the fixture's PTY peer liveness check with `PTY peer exited`. The cause of the peer exit is unverified. |
| Baseline workspace test phase | 204.554 s, 2,174 passed, 231 skipped, exit 0. |
| Candidate workspace test phase | 206.488 s, 2,174 passed, 231 skipped. The observed difference is +1.934 s with the same test selection. |
| Candidate `mise run check` | Exit 0 in 415.99 s, including builds. The standalone round trip passed. PostgreSQL tests and Windows cross-target Clippy were skipped. |

Target files are `apps/azami/tests/shared_entry_compat/native_seat_acceptance.rs`,
`apps/worker/src/claude/terminal.rs`, and
`apps/worker/src/connection/direct.rs`. See the [sample CSV](macos-disposable-pty-tests.csv)
(SHA-256 `585de59bea59bf2c1b414983a6b0300e16e383a5ebae9e05979fc95ae7368db5`).
The 20 original command logs contain local fixture paths.
Contact the maintainers for the restricted originals using
the checksum manifest digest `d8c641521e84771d36f0fab25a74d5444aa2fa16b478fd4cbcb954cbe92054b7`.

## Isolated follow-up (2026-12-30)

`worker_delivers_pending_work_to_a_stored_claude_binding` then ran alone 100
times without retries. All 100 passed. Nextest durations were 1.487 s minimum,
1.916 s median, 2.712 s p95, and 2.942 s maximum. The original failure happened
with all ten tests selected together, so this run does not explain it. The
ten-test suite was not repeated. `1aadeb913` makes a later peer exit report its
status and output. A forced run without a controlling terminal exited 101 and
printed that diagnostic. Maintainers hold the 100 logs. The digest of their
SHA-256 manifest is
`7f1a09213e82123cedf43699f89ca07bf972588fef1001074db3ace6593bc862`.

## Decision

Decline the default macOS inclusion. The focused suite missed the zero-failure
criterion. Keep its existing ignore attributes and remove only the retired
names from the PostgreSQL selection exceptions. Timing depends on the host
and concurrent load. This trial does not establish how often the peer exits
on another host.

## Revisit conditions

Once the PTY peer exit is understood, run the same ten tests under the same
profile 20 times without retries. Require zero failures and no more than
15 seconds of added workspace test time before adopting them.
