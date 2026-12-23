+++
date = "2026-12-16"
topic = "cli"
trial_kind = "diagnosis"
title = "Count the Formation entry calls for a coordinator announcement"
status = "Adopted"
reason = "Both authorities used one connection and two shared-entry RPCs on SQLite and PostgreSQL."
revisit_when = "Run the same traced sends for both authorities on isolated ledgers and check for one connection and two RPCs per send."
+++

## Preregistration

The primary measure is connections and application RPCs for the actual
`azami message write --all` invocation. The base `6e8eb417` has no
announcement destination. There is no comparable baseline send. This is
a request-count qualification and makes no timing claim.

Use the traced loopback CLI fixture in
`apps/azami/tests/shared_entry_compat.rs`. Start one Server and one
synthetic Worker, seat the source coordinator and a second Team's
coordinator, and use the same fixed text for both sends. Run the
coordinator first, then the Operator. Reset the trace after setup and
before each command. Count only the send before inspecting recipients.
Require the ordered Prepare and Execute RPCs on one connection for both
authorities, with the complete authorized recipient list recorded.

Use the candidate debug test binary on disposable SQLite and PostgreSQL
ledgers and record the two samples per backend. Use the shared queue.
Stop a backend's qualification if a command, result, or trace assertion
fails and retain its output. SQL statements, writer hold time and wire
bytes are separate design targets. No samples for those metrics are
preregistered by this request-count trial.

## Conditions

The candidate was `5362e29f` with a clean source checkout. The same debug
CLI binary served all three roles. Its SHA-256 was
`2f0091bf3e78e444df5098cf0728d6e2ecf69c22e75ece78a200723e8beea0d0`.
The host ran macOS 27.3 on arm64 with 18 logical CPUs and Rust 1.100.1.
The PostgreSQL fixture was a disposable PostgreSQL 19.0 database, and
both ledgers and the synthetic pane fixture used loopback. The shared
queue admitted the check. The approximate one-minute load when samples
were collected was 23. There was concurrent workspace activity.

## Results

| Ledger | Authority | Samples | Connections | RPCs |
| --- | --- | ---: | ---: | ---: |
| SQLite | Coordinator | 1 | 1 | 2 |
| SQLite | Operator | 1 | 1 | 2 |
| PostgreSQL | Coordinator | 1 | 1 | 2 |
| PostgreSQL | Operator | 1 | 1 | 2 |

All four samples passed and recorded the expected audience. The trace
contained Prepare followed by Execute, with zero per-recipient RPCs.
There was no A/A or A/B comparison for this new destination. Time,
SQL statements, writer hold, and response bytes were not measured.
The request count is independent of this host for these traced cases
under the observed connection conditions.

The clean-check run containing the four samples stopped later in the
PostgreSQL authentication diagnostic test because its disposable
cluster initially used trust authentication. The four announcement
samples completed before the stop. A rerun with password authentication
passed all workspace checks and reproduced all four counts. The rerun
executable SHA-256 was
`187d21291221ee8b659ed2e36f8065592c67e4aa026ac587978b4aacbf0f4c2e`.

[Raw count records](../fixtures/coordinator-announcement-entry/counts.csv) ·
[SHA-256](../fixtures/coordinator-announcement-entry/SHA256SUMS)

## Decision

Use the same shared entry for both authorities. The four samples meet
the preregistered request-count criterion at
`apps/azami/tests/shared_entry_compat.rs:1650`.

## Revisit conditions

Repeat the same traced sends if a new Message entry or authentication path
changes the transport.
