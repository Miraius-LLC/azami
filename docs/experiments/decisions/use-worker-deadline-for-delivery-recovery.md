+++
date = "2026-12-12"
area = "Delivery"
title = "Use the connected Worker deadline for Delivery recovery"
status = "On hold"
experiment = "Evaluate how the Server can use a connected Worker's effective delivery.deadline_ms when calculating the recovery offer wait."
result = "Not measured. The Server uses the shared Worker default plus its input lease and settlement grace."
reason = "A Worker override can diverge from the recovery estimate. Define how to share the effective budget and bound the wait before changing behavior."
topic = "worker"
trial_kind = "diagnosis"
revisit_when = "Exercise a nondefault Worker deadline on both supported databases. Measure the wait before advancing past a stalled offer, including reconnects and input already in progress."
+++

Evaluate how a per-connection budget would interact with reconnects, older
Workers, and input already in progress. Exercise a nondefault deadline on
both supported databases and check that recovery can still advance past a
stalled offer.
