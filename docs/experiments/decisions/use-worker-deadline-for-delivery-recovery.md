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
anchor = "trial-record"
+++

Evaluate how a per-connection budget would interact with reconnects, older
Workers, and input already in progress. Exercise a nondefault deadline on
both supported databases and check that recovery can still advance past a
stalled offer.

## Trial record

| Method and outcome | Target | Baseline and candidate | Machine conditions | Result and sampling | Reason | Machine dependence | Original evidence (SHA-256) | Revisit conditions |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Static budget diagnosis and proposed per-connection deadline; **On hold**. | Historical `apps/server/src/workers.rs:622–629` at `5b1e5050`; current source at `a678227c`: `apps/server/src/workers.rs:624–632`, `apps/server/src/workers/registry.rs:840–864`, `apps/azami/src/main.rs:717,729`. | Historical baseline `5b1e5050`; `55d8501e` shares the default but does not implement the per-connection proposal. No proposal candidate was built. | No machine conditions recorded for a timing run. | The default is 30000 ms plus the admission lease and settlement grace. These are configured values. Override effect, A/A spread and A/B wait: Not measured. | The Worker can use a nondefault deadline while the Server estimates when to advance from the shared default. Timing alone cannot justify relaxing the input fence. | Undetermined for measured latency. Configuration supplies the current wait expression. | The linked repository source preserves the diagnosis. No timing original was produced. | Use the SQLite and PostgreSQL Server subscription recovery tests in `apps/server/src/workers/tests.rs:1747,1753`, extending the fixture with a stalled first offer and queued second offer. Exercise shorter and longer Worker overrides, reconnect, and an active lease. Measure first offer to next offer in ms. Before a comparison, set a finite cap for the effective budget plus lease and grace, require a gain above the paired A/A spread and no advancement past active input, and verify the legacy default when the Worker sends no override. |
