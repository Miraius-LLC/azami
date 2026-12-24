+++
[[trials]]
date = "2026-12-21"
topic = "server"
trial_kind = "latency"
anchor = "eight-offer-burst"
title = "Eight-offer burst"
status = "Declined"
reason = "The historical proposal moved the shared boundary to the ninth eligible offer. That decision belongs to this trial. The pinned develop uses eight stream slots with later recovery work."

[[trials]]
date = "2026-12-21"
topic = "server"
trial_kind = "latency"
anchor = "message-notice-overlap"
title = "Message notice overlap"
status = "Declined"
reason = "Immediate notice wake did not qualify under busy-worker overlap in the historical fixture. The Ready wake trial has its own decision."

[[trials]]
date = "2026-12-21"
topic = "server"
trial_kind = "latency"
anchor = "heartbeat-window-rows"
title = "Heartbeat window rows"
status = "On hold"
reason = "The row prototype changed read work but failed the paired p95 and CPU criteria. The separately adopted omission of unchanged seat reads remains independent."
revisit_when = "Repeat with more occupied windows per Node or representative pool contention under the same thresholds."

[[trials]]
date = "2026-12-21"
topic = "server"
trial_kind = "diagnosis"
anchor = "shared-entry-parallel-failures"
title = "Shared-entry parallel failures"
status = "On hold"
reason = "The diagnostic runs passed without reproducing either symptom. The initiating I/O error and the missing acknowledgement stage remain undetermined."
revisit_when = "If either recurs, preserve Server stdout at shutdown and timestamps from Receipt arrival through durable acknowledgement."
+++

# Historical recovery and concurrency trials

The entries preserve observations from earlier revisions. Dates and revisions
refer to the original trials. No measurements were repeated for this record.

## Eight-offer burst

At the historical `56e92251` baseline with the unchanged Server portions of the
candidate, three matched eight-seat burst pairs finished in 14,071.71/27.26,
14,063.12/28.56 and 14,070.32/30.70 ms (one/eight slots). The single-slot control
reached each Task once but exited 101 on the final admission assertion, while the
eight-slot arm exited 0. The [existing burst record](eight-task-worker-burst.md)
covers the adopted implementation and subsequent overflow recovery. A
Worker-level slot provided backpressure to a slow subscription and released
before input acceptance. It did not protect order per window. The trial did not
measure memory at saturation. Review `7d4e72829` documented the ninth-offer
cliff, shared by Teams on the same Worker. It did not measure a ninth offer.

**Decision.** The historical proposal moved the shared boundary to the ninth
eligible offer. That decision belongs to this trial. The pinned develop uses
eight stream slots with later recovery work.

## Message notice overlap

The `a5d4428c` / `2f3d2355` macOS arm64 comparison used a real Server and Worker,
SQLite, and four Messages behind held Task input. Final A/A, A/B and B/A arms
delivered every body once to the expected thread with no agent Receipts. Baseline
(four runs) took p50 897.5 ms after Task release with two retries per run.
Immediate wake (two runs) took 1,878 ms with three retries per run. A/A varied by
992 ms from release. The first candidate had a Ready watch type mismatch; six
later runs stopped at lease expiry and six exited 101 because the fixture
expected a Ledger Receipt despite the fixture returning only provider acceptance.
The [stopped samples](message-notice-overlap/stopped-receipt-assumption.jsonl)
are separate from the [qualified samples](message-notice-overlap/results.jsonl) .
Shared provenance `7d24e9e10`, `80c6c6258`, `7d866234d`, `7216d66df`,
`6f3d58958`. Revisit with capacity and ordering covered and retain the original
timeout and status assertions.

**Decision.** Immediate notice wake did not qualify under busy-worker overlap in
the historical fixture. The Ready wake trial has its own decision.

## Heartbeat window rows

At `b6226c0d` the 36-seat trial used a 2 ms and 20% heartbeat p95 criterion and a
one-percentage-point CPU criterion. Candidate end-to-end p95 was 32.370 and
25.156 ms; four baseline arms ranged from 14.747 to 26.929 ms. One fixture
stopped before warm-up and another returned 503 after reader expiry. The
corrected real renewal loop let all six cohorts finish. Keep the stopped arms
separately (`2f9c756ce`). See also the
[observation-admission record](worker-observation-admission.md) .

**Decision.** The row prototype changed read work but failed the paired p95 and
CPU criteria. The separately adopted omission of unchanged seat reads remains
independent.

**Revisit.** Repeat with more occupied windows per Node or representative pool
contention under the same thresholds.

## Shared-entry parallel failures

On macOS at `40740930`, message lookup saw a shutdown exit 1 with server_failed
and discarded stdout. In the lost queue-response path, the hook returned 0 with a
local acknowledgement timeout, without evidence of save. At unchanged default
parallelism the diagnostic runs had 71 passes and 21 skips at binary scope, and
1,528 passes and 123 skips in each workspace run. Four successful hook reports
took 0.606–1.362 ms after frame read to validate and 8.589–15.137 ms to save and
acknowledge. The receipt budget starts earlier. A four-thread pass did not
identify either cause. Source `8f94bcd3f`.

**Decision.** The diagnostic runs passed without reproducing either symptom. The
initiating I/O error and the missing acknowledgement stage remain undetermined.

**Revisit.** If either recurs, preserve Server stdout at shutdown and timestamps
from Receipt arrival through durable acknowledgement.

## Original evidence

These are SHA-256 values of selected original files. The originals are
retained separately from this public record. For authorized access, contact
the maintainers with the record and digest.

| Original | SHA-256 |
| --- | --- |
| Qualified notice overlap | `529187763033cc9334fae0e1caadfa25363d1d9b4c182e11a961b862e2e2bac1` |
| Stopped notice overlap | `ae18cb790201df02985b0234874b0fdd50e53c0eaf2cc3aab42a96f4f6200839` |
| Heartbeat runs | `b2a1b263dbf347173209f2177148d69758192ea5fb993d09a5c552d4d6ecbdd7` |
| Heartbeat fixture stop | `01b6d084d8c9fecf32e07577de9561538471ffb675c518b9693bda92e644c894` |
| Heartbeat reader expiry | `8cffc73a44161341b6882e3310a7b25ebb2240965d7e5e159ff00701d7110a94` |
