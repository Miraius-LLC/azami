+++
date = "2026-12-12"
area = "Formation"
title = "Defer Codex Delivery stage measurement to v0.0.3"
status = "On hold"
experiment = "Compare the Ledger interval from session bind to Receipt Event and inspect the fixed revision's Codex queue and Receipt paths."
result = "The Codex comparison medians were 1,984 ms on PostgreSQL and 2,184 ms on SQLite. The successful Azami path has no fixed two-second wait. The measured interval does not establish which stage accounts for the delay."
reason = "Measure session observation, queueing, and Receipt handling separately in the v0.0.3 follow-up before choosing an optimization."
details = "[Release decision inputs](../formation/cross-machine-delivery-latency.md#release-decision-inputs) · [v0.0.3 measurement plan](../../roadmap/v0-0-3.md#measurements)"
topic = "formation"
trial_kind = "diagnosis"
revisit_when = "Use the fixed Codex Assignment and live route. Instrument session observation, admission, queue, turn start, hook and durable Receipt on matching monotonic boundaries. Run marker-on versus marker-off controls and record A/A; preserve one submission and one Receipt. Apply the native p95 budgets to the offer-to-adapter and dispatch-to-evidenced-turn-start boundaries only."
anchor = "trial-record"
+++

## Trial record

This decision uses the [shared cross-machine trial record](../formation/cross-machine-delivery-latency.md#trial-records). It adds no samples. The source line numbers below refer to the measured revision.

| Method and decision | Target (file:line) | Baseline and candidate | Machine conditions | Results and comparison | Reason | Machine dependence | Original evidence (SHA-256) | Revisit conditions |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 12 Dec 2026 — Codex bind-to-Receipt timing and source diagnosis — **On hold** | `apps/worker/src/delivery.rs:1092` (native submission); `apps/cli/src/hook_settings.rs:199`; `apps/worker/src/connection.rs:745` (forwarding). | `6f3a6b49ba8d9b43fe8d27ab79057aaabe1c56d1` for both backends; diagnosis at that source revision. Candidate probe or optimization: Not measured. | One Linux amd64 VM with host-network TLS; warm Claude Code on Linux and Codex on arm64 macOS (18 logical CPUs, 64 GiB RAM). PostgreSQL 19 on a separate host, SQLite on local ext4. Per-block CPU assignment and load: No machine conditions recorded. | Same 20 A/A pairs per backend and 20 A/B pairs for Codex. Bind-to-Receipt A/A maximum absolute deltas: 6,247 ms PostgreSQL and 7,588 ms SQLite. A/B cohort medians: 1,984/2,184 ms. Per-stage A/A and instrumentation A/B: Not measured. | The successful path has no fixed two-second wait. The Ledger span does not isolate session observation, queue or agent time, hook execution, forwarding, or commit. | Yes for the observed live route; individual stage and machine effects are undetermined. | Final PostgreSQL extract `88916a0ab8f636c6c8e9b685bd160f0e2e469a080c094ba84fcbf468c44e8b3a` and SQLite extract `d489f2c158b25cc89ef30b23ec53184c88e927d0a4dcbb485d90a7f8e8938132`; see [extract coverage](../formation/cross-machine-delivery-latency.md#preserved-ledger-extracts). Complete per-trial archive SHA-256: Not measured. | Use the fixed Codex Assignment and live route. Instrument session observation, admission, queue, turn start, hook and durable Receipt on matching monotonic boundaries. Run marker-on versus marker-off controls and record A/A; preserve one submission and one Receipt. Apply the [native p95 budgets](../../../openspec/changes/measure-formation-workflow/tasks.md#2-measure-native-delivery) to the offer-to-adapter and dispatch-to-evidenced-turn-start boundaries only. |
