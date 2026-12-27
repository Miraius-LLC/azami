+++
date = "2026-12-28"
topic = "cli"
trial_kind = "latency"
title = "Screen everyday CLI latency with a PostgreSQL Server on another host"
status = "Adopted"
reason = "All 35 command forms passed the warm latency gate, including Node status and ten forms checked across hosts with PostgreSQL 19."
revisit_when = "Repeat the affected forms if the local verification path, transport, or Ledger query changes."
+++

# Screen everyday CLI latency with a PostgreSQL Server on another host

## Preregistration

Retest the same clean release CLI from the [SQLite screen](everyday-release-latency.md),
commit `61fe01a237c790c14a9938121acbb2b7bb3750b3`. Use a distinct client
and Server host, a fresh PostgreSQL 19 database, and a locally simulated
window on the client host. Keep both listeners on loopback and forward the
API over SSH between hosts. The tunnel adds an encrypted network hop and
keeps the test API off the network interfaces. It does not model the
deployed HTTPS handshake. Use the same 11,800-event history scale as the
SQLite screen, with synthetic events and Workers.

Run one first observation and 20 warm observations per form, in serial
rounds. Time process launch through process exit. Retain refusals and
timeouts separately. Any warm p50 or p95 at or above 500 ms blocks the
gate. At p95 of 100 ms or above, record the phase that contributes time
and the disposition before closing the item. A single host pair tests
representativeness and does not establish an exact deployment latency or
attribute a difference to the database or network in isolation.

The ten forms are Team list and show, Member list and show, pane list,
large-history Task list, Task read, Message read and write, and Task create.
For local Node status, use the ordinary Node on the client host with
writes to its service state and launch-agent description denied throughout
the read-only run. Its successful sample belongs to the local service
cohort. A sandbox refusal is not a successful status result.


## Results

The PostgreSQL 19.0 fixture used the Server code from the fixed revision,
with a synthetic terminal peer, a separate SCRAM-authenticated database,
and 11,800 seeded Ledger events. The Server fixture used release
dependencies and an unoptimized test harness. The measured CLI was the
clean optimized release binary from the SQLite run. The Server and CLI
ran on separate Macs. The CLI host was an Apple M1 Max with 10 logical
CPUs, load average 5.72 at the start and 5.63 at the end, and no active
build at the start. Output was formatted and written to a null sink.
The 210 invocations spent 9.891 seconds in the timer.

| Form | First (ms) | Warm n | p50 (ms) | p95 (ms) | Max (ms) |
| --- | ---: | ---: | ---: | ---: | ---: |
| `team-list` | 65.111 | 20 | 36.404 | 60.023 | 61.575 |
| `team-show` | 36.068 | 20 | 57.187 | 79.903 | 91.800 |
| `member-list` | 30.322 | 20 | 38.790 | 55.637 | 59.182 |
| `member-show` | 37.496 | 20 | 61.955 | 89.752 | 102.188 |
| `pane-list` | 28.228 | 20 | 31.781 | 53.964 | 54.434 |
| `task-list-history` | 39.967 | 20 | 30.090 | 62.061 | 62.142 |
| `task-read` | 36.651 | 20 | 42.926 | 59.887 | 81.633 |
| `message-read` | 46.215 | 20 | 29.970 | 49.702 | 52.252 |
| `message-write` | 57.885 | 20 | 61.908 | 87.688 | 93.187 |
| `task-create` | 64.484 | 20 | 41.268 | 65.020 | 71.162 |

All 200 warm calls and ten first calls exited successfully. A single warm
Member show call reached 102.188 ms. Its p95 was 89.752 ms, the highest in
this cohort. The 100 ms attribution threshold applies to p95.

The regular local `node show` succeeded in the first call and in all 20
warm calls. First 39.357 ms, warm p50 37.821 ms, p95 46.873 ms, and maximum
60.683 ms. The successful cohort denied writes to the existing service
state and launch-agent files. An initial attempt with a broader sandbox
returned an error (exit 5) on all 21 calls. The initial remote attempt
also failed before a valid comparison because its terminal fixture lacked
the local receipt endpoint and Task create inherited Message input.
Both attempts are retained separately from the successful samples.

## Decision

The isolated benchmark passed its latency thresholds. The [63-leaf baseline mapping](../fixtures/everyday-release/evidence/baseline-map.tsv)
ties the historical command inventory to the 35 measured forms and explains
the exclusions. The 34 earlier successful SQLite forms, the local Node
status cohort, and the ten remote PostgreSQL forms all had warm medians and
p95 below 500 ms and p95 below 100 ms. The remote cohort covers representative
Team, Member, pane, Task, and Message paths, including Task and Message
writes and a Task list with seeded history. The everyday-command TODO
remains open pending verification over normal deployed HTTPS. The
December 28 deployed run was excluded from the decision because the
host was under heavy load. Live delivery acknowledgement is a separate
measurement.

## Evidence

| File | SHA-256 |
| --- | --- |
| [remote-samples.tsv](../fixtures/everyday-release/evidence/remote-samples.tsv) | `f6ae278abc5561714e7d8c85cc0cadaffb51b3a1a95902b52858ab32641a580f` |
| [remote-summary.tsv](../fixtures/everyday-release/evidence/remote-summary.tsv) | `ae3784b20894f1aeea4c8c70ba760ee1ef13195a393be63738412a1b280eebaa` |
| [node-show-samples.tsv](../fixtures/everyday-release/evidence/node-show-samples.tsv) | `4c746ccbcc6ae1422f9dd3f2abbd360fa86781a808e2d28430c3f526e988c6b4` |
| [node-show-summary.tsv](../fixtures/everyday-release/evidence/node-show-summary.tsv) | `1af90753feccf4cc1167f32a676f210f0b7b3ca87fafdf0b67fc42b234a93acf` |
| [baseline-map.tsv](../fixtures/everyday-release/evidence/baseline-map.tsv) | `a6f222ec73b226ca9b02bd61f303a1e903c4116fe7e7583b36db7ad7eac9b8ff` |
| [remote-incomplete-fixture-samples.tsv](../fixtures/everyday-release/evidence/remote-incomplete-fixture-samples.tsv) | `9f351f7a12cf77b0e8cbd5c45586762d808d9279d3cc8a88d68e43bce10e35cd` |
| [node-show-denied-samples.tsv](../fixtures/everyday-release/evidence/node-show-denied-samples.tsv) | `d6175dc419978fd330dd1ce81ea6fdb123fb7f1587deeea1736a55ed41648503` |
