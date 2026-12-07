+++
date = "2026-12-07"
area = "CI"
title = "Nightly Rust checks and advisory scan"
status = "Adopted"
experiment = "Approach: schedule the nightly run in `.github/workflows/ci.yml:7` and run `cargo deny check advisories` only on the scheduled event at `.github/workflows/ci.yml:91`."
result = "Runtime and cost: not measured."
reason = "Check dependency advisories without adding the scan to PR runs. Revisit if scheduling or advisory coverage requirements change."
+++
