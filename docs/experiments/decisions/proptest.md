+++
date = "2026-12-07"
area = "Testing"
title = "proptest"
status = "Adopted"
experiment = "Snapshot `1e302cb`. Use the development dependency in `domain/formation/Cargo.toml:16` to exercise replay in `domain/formation/tests/run_lifecycle.rs:95`."
result = "The test is configured for 32 cases and replays each history 3 times. Reported duration: 47 ms. Timing baseline, machine, aggregation, and raw output: unverified."
reason = "Check that replay rebuilds the same state. Revisit if the property becomes redundant or exceeds the test budget."
+++
