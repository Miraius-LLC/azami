+++
date = "2026-12-21"
topic = "cli"
trial_kind = "memory"
title = "Measure CLI processes started from agent windows"
status = "On hold"
reason = "Thirty concurrent Task waits used 118.1–118.3 MiB proportional resident memory. The historical survey did not test a product change."
revisit_when = "Compare the same number of coordinator windows with and without routine held waits. Keep explicit read and recovery available and verify delivery of every Report."
+++

# Memory of CLI processes started from agent windows

The survey at `c769feed4` measured the release build of `4ed5798d`
from a synthetic seat on a disposable HTTP Server, SQLite Ledger and
Worker. The Linux x86-64 KVM guest exposed 32 logical CPUs on an AMD
Ryzen 9 9955HX host, with Rust 1.100.1, Herdr 0.9.5 and observed load
3.7–9.4. Affinity and co-resident load were uncontrolled.

The Task wait arms ran one or thirty invocations of
`azami --lang en task wait --team fixture-team --timeout 11 --json`
against one open Task and no Report. Both snapshots had to find the
waiters alive, and all had to end with `task_wait_timeout`.
Thirty waiters held 118.1–118.3 MiB PSS, including 102.6–102.7 MiB
anonymous PSS. Summed RSS was 579.5–582.5 MiB and counted shared pages
repeatedly. An isolated `member show` proxy had 19.3 MiB median peak
RSS. The Picker and managed Claude results used synthetic PTYs, with
the latter launching a stub rather than a model. Extrapolations for
thirty managed launchers or Pickers were estimates.

**Decision.** Keep this as a baseline for the cost of routine held
waits. No implementation was compared. The result describes the
measured Linux process layout and fixture.

**Revisit.** Compare the same number of coordinator windows with and
without routine held waits. Keep explicit read and recovery available
and verify delivery of every Report.

The original numeric samples in `c769feed4` have SHA-256
`c8824804fca2d53167923a847c0f603e2e484173e4a00cf04ef763d2adacadad`.
The timing and waiter journal has SHA-256
`ac34ab689a1c9899b24e66a2c9343f1f0debb8d60c7139eb9612270232d3a703`.
The maintainers can locate the original journals by these digests.
