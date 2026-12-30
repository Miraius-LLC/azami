+++
date = "2026-12-28"
topic = "check"
trial_kind = "wall"
title = "Compare full checks on two Apple Silicon hosts"
status = "On hold"
reason = "The full check took 267 seconds on the 18-core host and 499 seconds on the 10-core host. Parallelism and Windows target coverage differed, so the gap has no single cause."
revisit_when = "Run the same revision on both hosts with equal Cargo and Nextest parallelism, the same targets installed, and three samples per host."
+++

# Full checks on two Apple Silicon hosts

## Preregistration

Record a baseline for the standard macOS check and one substitute-agent
end-to-end sweep on a 10-core host, and compare it with the existing 18-core
record. Run each stage once from an empty build target without retries. Set no
adoption threshold.

## Conditions

Both hosts checked `e6013402c59cd669f01d6db4aec118197e040f7e` through
`xtask/src/main.rs`. The 10-core host used one check slot, four Cargo jobs,
and four Nextest threads. Its one-minute load ranged from 5.33 to 13.60 during
the check. The 18-core run's effective parallelism is unverified. The 10-core
host lacked the Rust target for the optional Windows Clippy check.

## Results

| Stage | 18-core host (s) | 10-core host (s) |
| --- | ---: | ---: |
| Full macOS check | 267 | 499.13 |
| Compile, type check, and Clippy | 146.30 | 253.90 |
| Test execution | 87.611 | 190.106 |
| End-to-end release build | 96 | 200.44 |
| End-to-end sweep, 58 scenes | 410 | 498 |

The 18-core compile time includes 25.26 seconds of Windows Clippy. All 2,064
workspace tests and the standalone round trip passed on both hosts. The
18-core sweep passed 56 scenes with two unexecuted. The 10-core sweep passed 55
with two unexecuted and one failure, described in the
[Herdr restart record](../herdr/restart-window-listing-delay.md). Ten planned
repeats of a Member move were stopped before they began and are unmeasured.
There was one sample per host and no A/A run.

The stage table has SHA-256
`18813bee42a31cfc8250eb304670a6263e4758ad85cac54594ebcc7ec49e9928`.
Its logs contain local paths. Contact the maintainers with that checksum.

## Decision

Keep these times as a planning baseline. The result depends on the machine and
does not support a change to parallelism.

## Revisit conditions

Match parallelism, targets, and starting cache state before comparing hosts.
