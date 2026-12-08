+++
date = "2026-12-08"
area = "Distribution"
title = "Store dist configuration in Cargo metadata"
status = "Adopted"
experiment = "At fe150d2, compare the standalone dist configuration with Cargo metadata using dist 0.33.0. Compare sorted JSON from dist plan --no-local-paths --output-format=json and run dist generate --mode ci --check on each checkout."
result = "The sorted plans matched. Only azami ships, with SHA-256 checksums for x86_64 Linux and Arm64 macOS. The macOS runner stays macos-15. Both CI checks passed against the same workflow and action commit pins. Latency was not measured."
reason = "The Cargo workspace can store distribution settings alongside the package that opts into distribution."
+++

The workspace defaults to `dist = false`. The `azami` package explicitly
sets `dist = true` and keeps its Cargo publication disabled. The trial
that moved the standalone package list directly into Cargo metadata
found no distributable binaries with dist 0.33.0.
