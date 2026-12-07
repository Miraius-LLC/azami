+++
date = "2026-12-07"
area = "CI"
title = "CI-wide RUSTFLAGS=-Dwarnings"
status = "Declined"
experiment = "Approach considered: add `RUSTFLAGS=-Dwarnings` to CI. The Clippy invocation in `xtask/src/main.rs` already denies warnings."
result = "Runtime impact: not measured."
reason = "The workspace Clippy check already denies warnings. Revisit if the workspace check stops enforcing this policy."
+++
