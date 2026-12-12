+++
date = "2026-12-12"
area = "Formation"
title = "Change the database or Delivery path for v0.0.2"
status = "Declined"
experiment = "Compare cross-machine Formation Delivery on PostgreSQL and SQLite using the same CLI workflow, pinned fixtures, same-database A/A baselines, and matched A/B pairs."
result = "Across 20 matched pairs per route, the PostgreSQL-minus-SQLite median for reservation to Receipt Event was −28 ms for Claude Code and +76 ms for Codex. Both magnitudes were within the observed A/A maximum pair differences on both backends."
reason = "The paired results do not establish a user-visible benefit from changing the database or Delivery path for v0.0.2."
details = "[Cross-machine Delivery measurements](../formation/cross-machine-delivery-latency.md#ledger-stage-breakdown)"
topic = "formation"
trial_kind = "latency"
anchor = "trial-record"
revisit_when = "Repeat the fixed Assignment, warm routes, CLI and Ledger boundaries, preserving one input and one Receipt. Require the paired gain to exceed same-backend A/A on both backends with the same outcome and clock bounds. Use matching database placement before attributing a gain to the database engine."
+++

## Trial record

This decision uses the [shared cross-machine trial record](../formation/cross-machine-delivery-latency.md#trial-records). It adds no samples. The source line numbers below refer to the measured revision.

| Method and decision | Target (file:line) | Baseline and candidate | Machine conditions | Results and comparison | Reason | Machine dependence | Original evidence (SHA-256) | Revisit conditions |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 12 Dec 2026 — Paired database and Delivery comparison — **Declined** | `apps/server/src/run_commands.rs:371`; `apps/server/src/workers.rs:761` and `apps/server/src/workers.rs:972`. | `6f3a6b49ba8d9b43fe8d27ab79057aaabe1c56d1` for both backends; the compared factor was backend deployment. No changed Delivery implementation was benchmarked. | One Linux amd64 VM with host-network TLS; warm Claude Code on Linux and Codex on arm64 macOS (18 logical CPUs, 64 GiB RAM). PostgreSQL 19 on a separate host, SQLite on local ext4. Per-block CPU assignment and load: No machine conditions recorded. | 20 same-backend A/A pairs per route/backend and 20 matched A/B pairs per route. Reservation-to-Receipt A/A maximum absolute delta (PostgreSQL/SQLite) was 103/98 ms for Claude Code and 6,247/7,579 ms for Codex. A/B median PostgreSQL minus SQLite was −28 ms and +76 ms, respectively. | The paired medians were within the observed A/A maxima on both backends. The database network hop limits attribution. | Yes for the observed wall time and route; the storage-only effect is not isolated. | Final PostgreSQL extract `88916a0ab8f636c6c8e9b685bd160f0e2e469a080c094ba84fcbf468c44e8b3a` and SQLite extract `d489f2c158b25cc89ef30b23ec53184c88e927d0a4dcbb485d90a7f8e8938132`; see [extract coverage](../formation/cross-machine-delivery-latency.md#preserved-ledger-extracts). Complete per-trial archive SHA-256: Not measured. | Repeat the fixed Assignment, warm routes, CLI and Ledger boundaries, preserving one input and one Receipt. Require the paired gain to exceed same-backend A/A on both backends with the same outcome and clock bounds. Use matching database placement before attributing a gain to the database engine. |
