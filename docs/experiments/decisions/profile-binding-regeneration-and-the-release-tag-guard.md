+++
date = "2026-12-07"
area = "Tests"
title = "Profile binding regeneration and the release tag guard"
status = "On hold"
experiment = "Baseline `98f5b9d`. Review `packages/protocol/tests/generated.rs:16` and `xtask/tests/release_version_guard.rs:87` on the shared 32-CPU machine."
result = "The two cases ranked highest in both series (four and three nextest samples). Critical-path saving: not measured."
reason = "Profile first and preserve byte equality and pre-push assertions."
details = "[Two independent series](../check/workspace-check-latency-v0-0-1.md)"
+++
