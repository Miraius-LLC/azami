+++
[[trials]]
date = "2026-12-21"
topic = "worker"
trial_kind = "memory"
anchor = "resident-worker-and-idle-runtime"
title = "Resident Worker and idle runtime"
status = "On hold"
reason = "The idle runtime knobs saved little resident memory. Removing the supervising process saved more in a different trial with different replacement behavior."
revisit_when = "Use the same release Worker and real delivery workload when measuring scheduling knobs or process boundaries."

[[trials]]
date = "2026-12-21"
topic = "worker"
trial_kind = "latency"
anchor = "same-pid-exec-replacement"
title = "Same-PID exec replacement"
status = "On hold"
reason = "Unix fault trials preserved synthetic Receipts, but at least one matched candidate arm exceeded the A/A pickup envelope for each Delivery kind. The current Worker uses the managed replacement path."
revisit_when = "Revisit only with matched native acceptance across platforms and no pickup regression."

[[trials]]
date = "2026-12-21"
topic = "worker"
trial_kind = "memory"
anchor = "single-process-startup-footprint"
title = "Single-process startup footprint"
status = "On hold"
reason = "The earlier candidate reduced startup RSS. The process layout decision has since been superseded by managed replacement for continuity."
revisit_when = "Measure a size reduction only against a layout with equivalent restart, delivery, and Receipt behavior."
+++

# Historical Worker memory and replacement trials

The entries preserve observations from earlier revisions. Dates and revisions
refer to the original trials. No measurements were repeated for this record.

## Resident Worker and idle runtime

The macOS managed pair in the `4ed5798d` runtime survey had 13.59 MiB host and
21.91 MiB child RSS at both ends of a 14-second sample. Physical footprints were
8.52 and 8.81 MiB. The isolated Linux TLS client consumed 3.75 MiB RSS. A
separate live series observed host 14.89–14.91, child 22.58–22.69, and Server
479.45–485.65 MiB. The Worker samples differed by up to 0.11 MiB. In the Linux
runtime probe, 35 default threads and 23.11 MiB RSS became 5 and 22.75 MiB with
two scheduler threads. The 512 KiB stack probe retained 23.11 MiB. Jemalloc
preload raised Worker RSS to 167.18 MiB; mimalloc added 23.44 MiB in its cohort.
These are fixture measurements, with no production default decision (`4cb288daf`,
`7b7e97a8c`, `121b92ac8`, `76f54b050`, `c8c1d3973`).

**Decision.** The idle runtime knobs saved little resident memory. Removing the
supervising process saved more in a different trial with different replacement
behavior.

**Revisit.** Use the same release Worker and real delivery workload when
measuring scheduling knobs or process boundaries.

## Same-PID exec replacement

The baseline was `21491762`. Linux used candidate `af169bb8` and macOS used
`28f1862c`. Each Unix platform performed 20 replacements and 40 fault cycles.
Cooperative replacement intake pauses were 7–12 ms on Linux and 57–150 ms on
macOS. Observation-ready medians were 88.53 and 313.97 ms. The first Linux
Task pickup p95 was 52.39, 55.97 and 69.52 ms across A1, A2 and B on a
growing Team history. The fresh-Ledger ABBA run used 20 samples per kind
per arm. Task pickup p95 was 60.76, 60.82, 54.42 and 54.47 ms. Its
history scan found each of the 60 measured inputs exactly once per arm.
The policy and original controls are at `7577c14eb`, `a317fd931`,
`2f80c93d8`. The current
[Stage 1 decision](single-worker-stage1.md) owns the active process layout.

**Decision.** Unix fault trials preserved synthetic Receipts, but at least one
matched candidate arm exceeded the A/A pickup envelope for each Delivery kind.
The current Worker uses the managed replacement path.

**Revisit.** Revisit only with matched native acceptance across platforms and no
pickup regression.

## Single-process startup footprint

The historical one-pane startup trial at `d93b459b` and `4ed837ef` changed median
summed Linux Worker RSS from 43.15 to 22.98 MiB. The A/A pair recorded 43.69 and
43.32 MiB, A/B 43.13 and 22.90 MiB, B/A 23.05 and 43.17 MiB. Each pair used one
startup sample per side. The first run stopped before sampling on cgroup
detection. Two completed candidate runs each preserved one synthetic spool entry
across a fixture restart. The
[per-process journal](stage-one-restoration-rss.jsonl) has SHA-256
`07fcea068926e991c308082dfc81cf12677a906defd4258fc46af8e499eb0e6b`. Sources
`9385b540b` and `849a527a7`. The old direction was reversed at `57301d8fb`.

**Decision.** The earlier candidate reduced startup RSS. The process layout
decision has since been superseded by managed replacement for continuity.

**Revisit.** Measure a size reduction only against a layout with equivalent
restart, delivery, and Receipt behavior.

## Original evidence

These are SHA-256 values of selected original files. The originals are
retained separately from this public record. For authorized access, contact
the maintainers with the record and digest.

| Original | SHA-256 |
| --- | --- |
| Runtime matrix Server arm | `b5c95ad73ac17455c60bfbdffbfc4c1c9a40f0d5c022b3f860b673f535cfa077` |
| Stage 2 cycles | `aead572b00d1ae04371879b483316dde7612ccc6e7a10fcb07981449d239b5dc` |
| Live RSS time series | `071d7d57bee0cb5e3dcfb44c69faba5e2de471238b71023b0ddb489bf1184019` |
| Worker RSS floor | `3f20ba613016004c13126fb5d5c309fb6115bbb0426fa40f657644bb29e0c6c5` |
