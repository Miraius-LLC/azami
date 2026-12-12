+++
date = "2026-12-07"
area = "CI"
title = "Share the Rust cache across CI jobs"
status = "Declined"
experiment = "Compare the existing Rust cache at .github/workflows/ci.yml:40 with a stable shared key and restricted saves. Baseline 3523ff8, ubuntu26 image 20261129.15.1, two CPUs."
result = "Warm A/A bound: 15 s across three pairs. Shared-arm job wall was 25 s slower and then unchanged across two warm A/B pairs with equivalent tests."
reason = "Neither pair cleared the decision threshold. Revisit if default-branch and pull-request restore data show a material gap in cache hits."
details = "[Hosted Rust cache comparison](../check/shared-rust-cache-policy.md)"
topic = "check"
trial_kind = "ci-time"
revisit_when = "Revisit if default-branch and pull-request restore data show a material gap in cache hits."
+++
