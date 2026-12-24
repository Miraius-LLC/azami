+++
[[trials]]
date = "2026-12-16"
topic = "storage"
trial_kind = "latency"
title = "Use read snapshots for Team status, seat discovery and Message lookup"
status = "Adopted"
reason = "Team status 2 to 0, lookup 4 to 2 and send 5 to 4 locks. Mixed send and Progress waits cleared the variance gate."
anchor = "results"

[[trials]]
date = "2026-12-16"
topic = "storage"
trial_kind = "latency"
title = "Trace the first read snapshot candidate"
status = "Stopped"
reason = "The shared transaction lost a completion trace for the retained Progress preparation lock."
anchor = "discarded-trace-comparison"
revisit_when = "Use the read and write transaction wrappers to complete the shared placement check, then require both Progress lock samples in every measured run."
+++

# Read snapshots without the Ledger writer fence

> Historical fixture source at `0f062f052`: [`docs/experiments/storage/fixtures/ledger-lock-contention`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/storage/fixtures/ledger-lock-contention).

## Preregistration

Compare the pinned `f83582b4` product with the candidate using the
[10,000-Event, eight-seat PostgreSQL 19 fixture](ledger-lock-contention.md).
Use release-profile archives, the same synthetic input and lock probe,
fresh disposable databases, and matched loopback HTTP. Run in baseline,
candidate, candidate, baseline order. For each run retain eight serial
commands and eight eight-caller waves after warm-up. Compare only commands
with matching successful outcomes. Record all trials, binary hashes,
loads, raw outputs, and SHA-256. Record fixture setup failures separately.

Accept only if both candidate runs reduce acquisitions from 2 to 0
for Team status, 4 to 2 for Message Command ID lookup and 5 to 4 for
Message send. The Progress write must still take two. For both send and
Progress, the lower baseline median of aggregate mixed writer wait must
exceed the higher candidate median by more than the absolute difference
between the two baseline medians and between the two candidate medians.
For each serial command use the no-trace control and the difference
between the two baseline medians as the ordinary wall-time variation.
Compare the slower candidate median to the slower baseline median. An
increase larger than that boundary is a regression. The serial screen
is coarse because it samples two calls per operation per run.

Require the current revocation and seat-epoch checks, live observation
during reads, privacy of foreign Message outcomes and fenced writes to pass.
Do not adopt if any gate fails. The number of writer acquisitions is the
primary result. Shared-host latency values apply to the tested workload.

## Conditions

PostgreSQL 19.0 ran in disposable clusters with the release test and CLI
binaries on one shared macOS host. HTTP and PostgreSQL both used loopback.
All fixture panes belonged to one synthetic Worker. The test seeded the
same 10,000-Event history in each database. Native Delivery and Receipt
are outside this workload. File paths, hostnames and credentials are
excluded from the tracked evidence.

Use the baseline and candidate archives described in the
[fixture instructions](fixtures/ledger-lock-contention/README.md),
run the same script once per revision in each ABBA position, and pass
the four resulting directories to the
[comparison script](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/storage/fixtures/ledger-lock-contention/compare.ts).

### Discarded trace comparison

The initial candidate unwrapped the writer transaction before its
completion hook. PostgreSQL still took the preparation lock for
Progress, but the trace showed one acquisition instead of two. The
read and write paths now finish through the matching transaction wrapper.
The first comparison was excluded before evaluating the revised fixture,
and the raw traces and comparison are
[retained](fixtures/ledger-lock-contention/read-snapshot-evidence/discarded/).
Reproduction of that trace uses the same setup and a preparation path
without the writer wrapper's completion event.

Separate setup runs failed to build because Cargo reused generated
protocol artifacts from the older fixture, and because two internal
read helpers still took the writer-only argument. A dedicated target
directory and the corrected internal callers resolved those failures
before the timed comparison.

## Results

All four runs passed all 80 CLI commands with tracing and all 80 without
it. The one-minute host load ranged from 21.63 to 41.26 across the series.
The [measured originals and SHA-256](fixtures/ledger-lock-contention/read-snapshot-evidence/measured/)
record the fixture checks, per-command and per-RPC timings, binary hashes
and build conditions. The measured product overlay SHA-256 was
`6fa76482c22b27fdee4094f2121aae3c31dab5cf1db3d01b94c2f2d9f7eb2676`.

Wait and hold are sums per command. Each column shows the two run medians
for that revision. Mixed cohorts contain 16 calls of each operation in
each run. Serial controls contain two each. Units are milliseconds.

| Operation | Locks before → after | Mixed wait before | Mixed wait after | Mixed hold before | Mixed hold after | Serial CLI before | Serial CLI after |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Message send | 5 → 4 | 294.050 / 228.509 | 65.621 / 67.353 | 65.121 / 50.777 | 46.352 / 53.947 | 90.033 / 66.150 | 86.684 / 67.139 |
| Task Progress | 2 → 2 | 178.911 / 160.654 | 79.284 / 52.362 | 60.993 / 51.621 | 95.540 / 98.545 | 62.314 / 46.850 | 54.910 / 47.700 |
| Message lookup | 4 → 2 | 265.404 / 218.023 | 46.718 / 42.430 | 59.695 / 44.568 | 10.098 / 9.985 | 88.850 / 64.347 | 83.258 / 64.403 |
| Team status | 2 → 0 | 198.708 / 155.256 | 0 / 0 | 40.948 / 34.214 | 0 / 0 | 59.914 / 46.936 | 57.521 / 49.020 |

The conservative median wait gains were 161.156 ms for send and
81.370 ms for Progress, against the larger within-variant spread of
65.541 ms and 26.922 ms respectively. Progress held its existing locks
longer during the mixed workload, while queue wait fell. The trace
cannot attribute that hold increase to SQL, CPU contention, or replay.
The no-trace serial wall times stayed inside the registered bands.

Discovery and lookup complete with another transaction holding the
writer fence. The discovery contracts check that a committed Worker
revocation rejects a later snapshot, including when local observation
still appears current. The existing observation-change test rejects
generation, session and staleness changes. The Message contract also
rejects a late observation change before returning a pending outcome
and compares a foreign receipt lookup with an unknown Command ID.
The placement contract moves a seat away and back and verifies the
original placement cannot authorize a read. The existing prepared-write
test ensures revocation still waits for an admitted writer. The
PostgreSQL CLI budget tests the two fewer SQL statements for Team
status, preserving the three transaction boundaries.

Verification passed for the 131 storage and Server library tests, the
SQLite private-Message CLI fixture, and five dedicated PostgreSQL tests
covering discovery, Message storage, prepared write and revocation,
the shared-entry SQL budget, and private-Message CLI delivery. Clippy
for the three affected crates, formatting, documentation, OpenSpec
strict validation, manifests, and the generated index passed. The full
workspace check was outside this run.

## Decision

The measured candidate meets the count and latency gates. Its product
Rust changes are +101/-45 lines. The reads reuse the existing authorized
snapshot and the observation veto. Credential issuance and exchange and
all mutations retain their writer fence.

No new OpenSpec change is needed. CLI commands, authorization timing at
the read decision, errors, and result formats follow the existing
specification. The shared-entry design now documents the narrower
implementation boundary for Team status. Task append replay and periodic
Message sweep remain separate follow-ups.

## Revisit conditions

Repeat on the same fixture and compare changes to the registered lock and
latency gates. Keep admission and outcome privacy checks in the trial.
