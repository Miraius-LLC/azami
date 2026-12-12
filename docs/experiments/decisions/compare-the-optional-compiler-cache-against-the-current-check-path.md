+++
date = "2026-12-07"
area = "Build"
title = "Compare the optional compiler cache against the current check path"
status = "On hold"
experiment = "Baseline `98f5b9d`. Cold and warm targets on a loaded 32-CPU host. The optional entry is in `.config/mise.toml:21`."
result = "Measured cold-minus-warm active time: 165–174 s (Series A, n=2 pairs). Additional compiler cache saving: not measured."
reason = "Benchmark the optional cache at fixed cache state and passing test identities before changing the default."
details = "[Two independent series](../check/workspace-check-latency-v0-0-1.md)"
topic = "check"
trial_kind = "wall"
revisit_when = "Compare cold and warm workspace check pairs at fixed cache state and unchanged test identities."
+++
