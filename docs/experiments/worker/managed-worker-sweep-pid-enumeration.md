+++
date = "2026-12-28"
topic = "worker"
trial_kind = "cpu"
title = "Share a fresh PID enumeration within each Worker observation sweep"
status = "Adopted"
reason = "In the 13-pane fixture, the candidate cut full PID enumerations from 13 to 1 per complete sweep in each Worker process and showed no slower pane appearance or removal."
revisit_when = "Repeat the 13-pane count and lifecycle controls if foreground qualification or the quiet refresh changes."
+++

# PID enumeration within a Worker observation sweep

## Protocol

Use the frozen candidate base and its test-only timing overlay. Run the
managed Worker parent and child in disposable profiles with a local TLS
Server, SQLite and Herdr 0.9.5. Use 13 published substitute Claude panes
for the steady-state comparison. Run each version for 45 seconds without
issuing commands or changing windows in the measured interval. Keep the
physical host's ambient load. Read the thread CPU clock inside the full
PID enumeration and the process CPU counter at the sample boundaries.

First require one full PID enumeration per completed 13-pane sweep in
each process and capture the unfixed result. The candidate may reuse
only a list whose collection began inside that sweep. The standalone
foreground verification must still obtain its own fresh list. Keep
lifecycle fencing and per-process generation and stopped-job checks.
Compare window appearance and closure outside the idle interval using
the same fixture API and compare descriptive timing between versions.
Keep setup failures and partial samples in the private originals.

## Sweep-local ownership

A multi-pane background refresh creates one cache, initially empty.
The first foreground proof that reaches the stopped-job check reads the
PID list. Other proofs can reuse that list in the same sweep. Each proof
still reads current terminal and stop state, and still rechecks terminal
and generation at completion. A foreground PID absent from the list
causes a fresh enumeration. If an earlier blocking proof is still
running after a timeout, the later proof can read directly without
waiting for the cache. Selections and single-window proofs retain their
own full reads. Later sweeps start with an empty cache, including after a continuity
gap. The list remains within its Worker process.

Only membership in the PID list is shared. A PID that starts later in
the sweep may be absent from that set until the next read. The foreground
PID membership guard and each live per-PID check still apply. Lifecycle
events, refresh cadence, and deadlines use their existing paths.

## Conditions

The preregistered baseline was
`f6f1de1532e8894fd9aee0540f0746a35e4726c2`; the product candidate was
`172b0c20dd8dafffdadefa09337e95e21d4ac65a`. Both used Rust 1.101.0
debug builds, the same diagnostic entry point, Herdr 0.9.5, 13 published
substitute windows, and isolated TLS/SQLite on an Apple Silicon macOS
27.3 client. No CPU load was injected. The one-minute host load changed
from 8.33 to 10.70 before and 29.81 to 21.58 after. The load difference
and limited repeats limit latency and whole-process CPU comparisons.
Both runs used fixed binary copies, retained separately in the archive.

## Results

Both fixtures exited 0. The steady windows were 45.126 seconds before
and 45.195 seconds after. Count only scans fully contained in each
window in the totals. Count fully contained 13-pane sweeps separately,
since an incomplete sweep can contribute scans to the window total.

| Version | Worker process | Complete sweeps | Scans per complete sweep | Total scans | Enumeration CPU (s) | Process CPU (s) |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Before | Parent | 10 | 13 | 130 | 0.841 | 1.43 |
| Before | Child | 11 | 13 | 153 | 0.961 | 1.58 |
| After | Parent | 9 | 1 | 9 | 0.065 | 0.71 |
| After | Child | 10 | 1 | 10 | 0.073 | 0.76 |

The one-enumeration assertion failed for all 21 complete baseline
sweeps and passed for all 19 candidate sweeps. For a complete refresh
in each process, the work fell from 26 scans to 2, a 92.3% reduction.
Across the full windows, it fell from 283 to 19 scans. CPU spent inside
enumeration fell from 1.803 to 0.138 seconds. This comparison includes
natural host load and different positions of the refresh timer at the
capture boundaries.

The lifecycle probe opened and closed five additional windows after
each idle window. Appearance was measured from workspace creation
through substitute startup to the first successful public listing
with the window label. Closure started before the corresponding close
command and ended at the first successful listing without the label.
P95 is the maximum at five samples. All five appearances and all
five closures completed in each version.

| Public notice | N per version | Before p50 / p95 (ms) | After p50 / p95 (ms) |
| --- | ---: | ---: | ---: |
| Window appears | 5 | 263.712 / 315.521 | 229.101 / 235.669 |
| Window closes | 5 | 340.023 / 370.271 | 209.429 / 300.586 |

Both observed latency quantiles fell. These samples show no
appearance or closure regression in the fixture. The five-second
fallback and lifecycle-event deadlines were unchanged. This trial did
not measure production tails or the timing of a silent metadata-only
change.

The focused macOS Worker and Herdr library suites passed 388 tests
with nine ignored and zero failures. Two initial compilation attempts
caught an instrumentation-independent variable shadow and stale test
probe signatures during implementation. The final run includes the
corrections; the earlier logs are retained. Production code changed
by +44/−12 lines, or +32 net. Test adaptations add +24/−7 lines.

## Decision

Adopt the sweep-local list. It removes 12 of 13 enumerations in each
process's completed sweep without modifying the managed link or adding
a timer. The single-window path and fallback retain a fresh local
enumeration. Repeat both the count and lifecycle control if future
changes modify the foreground proof or quiet refresh.

The private archive retains the two trace journals, role and CPU
snapshots, lifecycle times, assertion exits, and diagnostic patches.
Baseline trace SHA-256
`2a7eb8397eff09a3665ed5682a42cbe2f9382784d25674923fd2696e83033ca6`.
Candidate trace SHA-256
`1613c923098532c1170c7a48c71b87bda33001eff0fe17adb30290d30fe0769b`.
