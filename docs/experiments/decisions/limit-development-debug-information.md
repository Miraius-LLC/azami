+++
date = "2026-12-07"
area = "Build"
title = "Limit development debug information"
status = "Adopted"
experiment = "Set debug = 1 in Cargo.toml:56. Baseline 3523ff8. Cold nextest workspace runs on Linux, Rust 1.100.1, pinned to eight CPUs."
result = "Instructions fell 9.50% in both A/B pairs. Active wall changed by -15.63% and +2.74%; both runs preserved all 60 passing test identities."
reason = "Both instruction reductions exceed the 0.1% A/A bound and wall remains within the 17.13% A/A bound. Revisit if limited debug information impedes common debugging tasks."
details = "[Local nextest comparison](../check/limited-development-debug-info.md)"
topic = "check"
trial_kind = "instructions"
+++
