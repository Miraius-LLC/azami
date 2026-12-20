+++
[[trials]]
date = "2026-12-20"
topic = "worker"
trial_kind = "diagnosis"
title = "Attribute stock Codex first-delivery timeouts"
status = "On hold"
reason = "A Begin writer wait, reobservation, and App Server setup each reproduced confirmed non-submission. Operational attribution remains open."
anchor = "preregistration"
revisit_when = "Correlate the original Delivery with bounded stage diagnostics before changing the permit or route."
+++

# Stock Codex first-delivery timeout attribution

<a id="preregistration"></a>

## Preregistration

A coordination progress record timestamped 2026-12-20 07:23:56 UTC
reported that the stage plan had been registered before sampling. For
that record and the retained registration, contact the project
maintainers with the registration SHA-256
`95ba37076cb52841f3be701a7870bd031195fc6051f053a8aab213b088d80432`.

Use one isolated loopback Azami Server, a new SQLite Ledger, the production
Worker handoff, and a scripted Codex App Server per sample at `221ca43f`.
The script emits only stage labels and never runs a model. Add no changes to
the production implementation. The previous bind-to-Receipt trial could not
isolate the stages. This trial introduces bounded delays at known stages and
records the durable first-attempt proof, whether Bind and Begin committed, and
whether the scripted App Server saw the queue request. Do not wait for any
successor offer or assign production causes from matching codes alone.

Run serially in the shared Linux build queue. Take two no-delay A/A controls
at the default 30 s offer budget and 5 s input permit. Inject one delay at a
time into route selection, Bind and Begin writer access, Worker reobservation,
App Server startup or initialization, and the response to queue/add. Keep the
30 s offer budget and 5 s permit for the main native stages. Use an explicitly
shorter permit for isolated writer-lock cases if the SQLite busy timeout could
truncate a longer lock. Include a below-threshold and a cumulative-delay
control to separate the writer and adapter. Route selection cutoffs may use
an explicitly shorter offer budget while keeping the same Worker entry.
Samples characterize classification, not production tail latency. Stop after
the first offer in each sample. Record rejected or interrupted samples.

For the writer-lock samples, hold the actual disposable Ledger writer while
the existing loopback proxy forwards and observes the Bind or Begin RPC.
Compare a 1,800 ms hold at Bind and Begin using the same 1,500 ms lease,
and bracket Begin with a 400 ms hold. In a separate default-lease sample,
combine a 2,600 ms Begin writer hold and a 2,800 ms initialize delay. The
main post-admission reobservation, startup, initialize and queue-reply
samples delay 5,400 ms each under the default 5,000 ms lease. The two
pre-admission probes use an offer cutoff of 900 ms with an injected 1,150 ms
delay. Count an observed queue frame as input attempted; a missing response
alone does not prove rejection or consumption. Use elapsed monotonic time
from the original offer callback to return, and record the writer hold
separately. The negative controls must preserve the durable first-attempt
classification and input count. Report each incomplete test and rerun
independently after fixing a proven fixture error.

## Conditions

- Baseline `221ca43f458d4eb52283de58d754604515fae750`, with a temporary
  integration fixture appended to `apps/azami/tests/worker_receipts.rs`. No
  candidate implementation was tested.
- Linux x86-64 KVM, Ryzen 9 9955HX, logical CPUs 0–31, no affinity override.
  Linux 7.3.6-3, Rust 1.100.1, unoptimized with line-table debug information
  and incremental compilation disabled. The target was cold at entry. Load
  averages at build start were 12.89 / 17.49 / 18.47. The shared queue
  admitted other work in its second slot. Offer elapsed times describe
  these samples only.
- A new loopback Server and a SQLite fixture on tmpfs per sample. PostgreSQL,
  real Codex sessions, and WebSocket connection delays were unmeasured.
  The startup sample delayed the scripted stdio process before it read
  `initialize`. The initialization sample delayed after it read the request.
  Neither sample isolates the OS process spawn or the socket handshake.
- Command: `cargo test --locked -p azami --test worker_receipts first_delivery_trial::first_delivery_timeout_matrix -- --exact --nocapture`.
  Fixture SHA-256 `c4cc3832e5497655b1a358fa319dc3e128ea5905d79f9f62e00eba00489dd6d1`.
  Test binary SHA-256 `05c359c8cef2bc7e3c5dfb649baec167a89243ce9a04b1db8ae76155947d1e82`.
  Request the temporary integration source from the project maintainers
  using the fixture checksum above. In a disposable checkout of the
  baseline, verify that checksum, append the source to
  `apps/azami/tests/worker_receipts.rs`, and run the command above with
  `TMPDIR` on tmpfs. The parent test starts each case with a separate
  fixture directory, SQLite Ledger, and scripted provider executable.
  Extract the `sample` JSON lines in run order and compare the proof
  and frame count with the tracked original.

## Results

The first attempt stopped at the isolated checkout's tool trust check,
before compilation or sampling. The checked-in tool configuration was
reviewed and trusted for the isolated checkout. The rerun completed all
12 preregistered cases in 32.13 s and exited 0. Each noncontrol condition
was sampled once. The two A/A controls enqueued one frame each and had
a 5 ms elapsed spread. No model was started.

| Delay and stage | Offer elapsed (ms) | Durable outcome | Queue frames |
| --- | ---: | --- | ---: |
| A/A control, first | 21 | Admitted | 1 |
| A/A control, second | 16 | Admitted | 1 |
| First session observation, 1,150 ms with a 900 ms offer budget | 909 | `observation_unavailable`, `before_admission` | 0 |
| `queue --help`, 1,150 ms with a 900 ms offer budget | 907 | `session_queue/deadline_expired`, `before_admission` | 0 |
| Bind writer hold, 1,801 ms with a 1,500 ms permit | 1,848 | Admitted | 1 |
| Begin writer hold, 400 ms with a 1,500 ms permit | 443 | Admitted | 1 |
| Begin writer hold, 1,801 ms with a 1,500 ms permit | 1,847 | `session_queue/deadline_expired`, `confirmed_non_submission` | 0 |
| Post-Begin session reobservation, 5,400 ms | 5,018 | `session_queue/deadline_expired`, `confirmed_non_submission` | 0 |
| App Server delayed before reading `initialize`, 5,400 ms | 5,019 | `session_queue/deadline_expired`, `confirmed_non_submission` | 0 |
| App Server delayed before replying to `initialize`, 5,400 ms | 5,013 | `session_queue/deadline_expired`, `confirmed_non_submission` | 0 |
| App Server delayed before replying to `thread/queue/add`, 5,400 ms | 5,009 | Admitted, handoff uncertain | 1 |
| Begin writer hold, 2,600 ms, plus 2,800 ms for `initialize` reply | 5,014 | `session_queue/deadline_expired`, `confirmed_non_submission` | 0 |

An admitted row by itself confirms permission to start input. The fixture
counted the queue request frame separately and did not simulate a Receipt
or model consumption. The two shorter offer-budget cases were eligibility
controls. In the last row neither delay alone fills the default 5 s permit.
Once combined, they exhausted it before any queue frame was sent.
The no-input proof is a trustworthy stage boundary. The elapsed values
remain specific to the fixture and machine.

[Normalized originals](stock-codex-first-delivery-timeout-samples.jsonl)
SHA-256 `de41e3e5defb0b0bafb3c80f26c6660cf6d2a4c12083889320f0e8e9219a247b`.

## Decision

**On hold.** Keep the deadline behavior pending attribution of an
operational failure. The isolated Ledger wait, reobservation, and App Server
setup can all give the same classification. The tested queue reply delay
produced uncertainty after the mock received the frame.

## Code analysis

The Worker starts the offer budget, 30 s by default, before it first resolves
the live session. Route selection, the Codex executable check, Bind, and Begin
all use that budget. The client starts the input-permit clock immediately
before sending Begin and applies the validity in the response, 5 s by default.
The time spent waiting for the Server to serialize, persist, and acknowledge
Begin is therefore part of the permit budget. Bind precedes that clock.

After Begin, the Worker uses the earlier of the two deadlines for reobservation
and the native submission. An expired permit on arrival, a reobservation that
runs out of time, or an App Server connection or initialization that runs out of
time before the write can all report confirmed non-submission. A missing Begin
response leaves admission unconfirmed. Once the Worker enters the queue
send-and-reply operation, a missing response leaves the handoff uncertain.
The Server's additional admission grace applies to abandonment, without
extending the Worker's input deadline.

References at the baseline:

- Worker default and start: `packages/config/src/resolve.rs:30–33` and
  `apps/worker/src/delivery.rs:1108–1125`.
- Begin and permit construction: `packages/client/src/lib.rs:1274–1332`,
  `apps/server/src/workers.rs:1359–1451`, and
  `packages/storage/src/ledger.rs:1874–1961`.
- Expiration and refusal reporting: `apps/worker/src/delivery.rs:287–311`
  and `apps/worker/src/delivery.rs:1387–1474`.
- Post-admission reobservation and submission:
  `apps/worker/src/delivery.rs:1963–2019` and
  `apps/worker/src/delivery.rs:2195–2255`.
- Meaning of confirmed non-submission:
  `domain/formation/src/run/recovery.rs:60–72`.

The available Worker diagnostic groups several failures under `before_input`
and does not carry a Delivery identifier. Operational reports of the same
route, reason, and proof establish the class of failure. Timing for a specific
Delivery remains unverified. Previous Ledger writer waits were documented
[separately](../storage/ledger-writer-holders.md#follow-up-production-incident-windows).

First capture failure-only stage timings keyed by Delivery, including Bind
and Begin elapsed time, time left when the permit arrives, and whether
reobservation, App Server connection or initialization, or queue I/O
exhausted the budget. Keep input text and credentials out of these events.
If matching writer evidence attributes the wait to Begin, shorten the
identified writer hold. If App Server setup accounts for the delay, consider
moving read-only setup before Begin while retaining final live session
verification, the verified endpoint, and the existing send deadline.

## Revisit conditions

Use the same stock Codex first-Delivery entry and compare a delayed
and an ordinary first attempt with the same stage labels. Reopen a fix
when the failed attempt identifies the last pre-input stage and any
writer wait for that same Delivery, and the control shows which time is
normally available. Preserve the existing proof and one-use input
behavior in any follow-up comparison.
