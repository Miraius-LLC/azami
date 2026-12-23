+++
date = "2026-12-21"
topic = "formation"
trial_kind = "diagnosis"
title = "Count cancellation notice assembly during Task history reads"
status = "Adopted"
reason = "Both full-history reads built one summary list instead of three, with the same fixture assertions."
+++

# Count cancellation notice assembly during Task history reads

## Preregistration

- **Question.** Does a Delivery ID lookup avoid rebuilding cancellation
  summaries while selecting historical Task inbox rows? Count calls that build
  the complete summary list and the actual number of summaries assembled.
  Adopt if both reads build exactly one list after the change, the total
  number of summaries falls below the repeated baseline, and the same
  assertions pass for visibility, notice kind, reason and continuation.
  Stop on output differences, inconsistent A/A counts, or missing markers.
- **Target.** The Task history projection
  ([run_reads.rs:555](../../../packages/application/src/run_reads.rs#L555))
  classifies each Event in
  [run_reads.rs:1190](../../../packages/application/src/run_reads.rs#L1190).
  The actual summary assembly is in
  [cancellation.rs:27](../../../domain/formation/src/run/cancellation.rs#L27).
- **Revisions and conditions.** A is `9acad85dbe4ede209522f48d2e860e2284b47477`.
  B is the source change that adds the Delivery ID lookup. Record the
  source changes and executable SHA-256 when both are built. Build both with
  the locked Rust test profile on the same shared arm64 macOS machine and
  run locally with one test thread, one process at a time. Use the same
  compiler, instrumentation and integration test. This comparison counts
  deterministic operations and makes no machine latency or CPU claim.
- **Fixture and command.** Run
  `cargo test --locked -p azami-application --test run_commands cancellation_reads_respect_assignment_ownership_and_inbox_cursors -- --exact --nocapture --test-threads=1`.
  The existing fixture creates a fresh in-memory SQLite Ledger with two
  canceled Tasks and two seats. Select the final full-history read for the
  ordinary Member and then the coordinator's full-history read. Wrap those
  reads in labeled start/end markers and print the count of cancellation
  summaries at each complete summary assembly. Keep the instrumented
  executables in scratch and run them with the same arguments.
- **Sampling.** One A/A pair and two A/B pairs in the order A/B, B/A.
  No warm-up is needed because every sample starts a new SQLite Ledger.
  Retain the order, test exit, and assembly counts between the markers.
  Ignore timing and unrelated harness lines. This sample size is intended
  to establish deterministic operation counts for this fixture. Limit the
  trial to 10 minutes after both executables are built and retain any
  failed or stopped sample.

The [cancellation notice index trial](../storage/cancellation-notice-index.md)
counts database rows during discovery. This trial counts in-memory work
after the authorized history has already been fetched.

## Conditions

Ran on a shared physical arm64 workstation with macOS 27.3, 18 logical
CPUs, and Rust 1.100.1. The shared runner admitted one trial job, which
ran samples serially with one test thread. Other jobs shared the machine.
Host load at the beginning and end was 29.99 / 34.16 / 28.42 (1, 5 and
15 minutes). Both executables used the same locked test profile and
disposable in-memory SQLite fixture. No Server or agent was started.
The counter is independent of machine speed for this workload.

B is the Delivery ID lookup at source tree
`55301b85c7cfc1603b99b0addda089dbc3fd3b68` before the record was added. The final implementation only reflows the
lookup signature to match rustfmt.
The fixture source SHA-256 before instrumentation was
`d6e5a406f6273c7a61cc33c965537a6dc9d7d68c3ba6991adc893bf8da8d2680`.

| Instrumented executable | SHA-256 |
| --- | --- |
| A | `25369b18fa24217d19102f3b9034d3c039311e8dbfcc75a265d5e83c85ac452b` |
| B | `20c9fbd1fc8cc177c0349000e0cedd2e81073f1fecaaa29a0fdf10e81135db0a` |

The temporary instrumentation printed `trial-assembled N` with
`result.len()` after the summary list was collected and before sorting.
The test printed `trial-begin member` and `trial-end member` immediately
around the final ordinary Member `read_inbox` call. It used matching
`coordinator` markers around the immediately following coordinator read.
The saved outputs include the surrounding invocations so the sample boundary
can be checked independently. The instrumentation patch SHA-256 was
`5512428ba8cccc6542a5f1e79c6b9e7ebc8ccfb5b76714d94f25792d7f5c24f4`.

## Results

All six attempts completed and passed with exit 0. The A/A pair had zero
spread for both counters on both reads. The two A/B pairs agreed, including
when B ran first. Entries below are full-list builds / individual summaries
assembled within one marked read.

| Pair | Order | A Member | B Member | A coordinator | B coordinator |
| --- | --- | ---: | ---: | ---: | ---: |
| A/A | A1, A2 | 3 / 6 | 3 / 6 (A2) | 3 / 6 | 3 / 6 (A2) |
| A/B | A3, B1 | 3 / 6 | 1 / 2 | 3 / 6 | 1 / 2 |
| A/B | B2, A4 | 3 / 6 | 1 / 2 | 3 / 6 | 1 / 2 |

Originals are the [six test outputs](task-list-cancellation-notice-lookups-samples.txt)
in execution order. SHA-256 of the combined file is
`7fe6101c30d9c62dd7419d517d0a4600811aac22ad61f767932e1e25fbded0f3`.
Wall-clock improvement, retired instructions, and a live deployment
were not measured.

## Decision

Adopted. Each full-history read assembled one list and two summaries,
down from three lists and six summaries. The lookup returns the existing
Task and recipient by Delivery ID, so it needs no additional index.
Assertions for cancellation visibility, reasons and history continuation
passed on both revisions. The final source removes the measurement markers.

The six test processes exited and their in-memory Ledgers closed. The
publishable samples are retained with the record. The instrumented
binaries and build metadata are disposable scratch artifacts.

## Revisit conditions

Use the same integration test and counters if a change introduces repeated
summary assembly. The expected count is one full-list build per Task inbox
page. A latency claim needs a separately preregistered, representative history.
