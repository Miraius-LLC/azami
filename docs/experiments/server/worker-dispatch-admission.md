+++
[[trials]]
date = "2026-12-29"
topic = "server"
trial_kind = "latency"
title = "Exclude legacy Task input notices from delivery sweeps"
status = "Adopted"
reason = "The high-load sweep went from 898 empty write transactions to zero and the narrow build had no requests above five seconds."
anchor = "natural-dispatch"

[[trials]]
date = "2026-12-29"
topic = "server"
trial_kind = "latency"
title = "Measure end-to-end Member Show deadlines during delivery"
status = "On hold"
reason = "The HTTP fixture completed Prepare and Execute in about 0.344 seconds or less and omitted local caller verification."
revisit_when = "Repeat the same workload through the CLI and a managed Worker, recording both local lookups, published observation continuity and each HTTP attempt against the ten-second invocation deadline."
anchor = "member-show"

[[trials]]
date = "2026-12-29"
topic = "server"
trial_kind = "latency"
title = "Start the legacy notice fixture"
status = "Unmeasurable"
reason = "Three setup attempts exited 101 before producing a complete comparable sample. The corrected attempts are recorded separately."
anchor = "setup-attempts"

[[trials]]
date = "2026-12-29"
topic = "server"
trial_kind = "io"
title = "Skip empty writes for deliveries whose recipient moved"
status = "Declined"
reason = "Fencing the sweep to the original conversation failed four delivery checks, including two that lost a notice. Both commits were reverted before release."
revisit_when = "Run all Storage and Server tests on both databases with the follow-up candidate, and require zero empty writes for the nine moved-recipient cases without losing a sender notice."
anchor = "moved-recipient-writes"
+++

# Worker dispatch and admission under legacy Task input notices

## Preregistration

The pre-run plan tested whether accumulated Task input expiry notices could
prolong a Node's dispatch and delay requests on other Nodes. The final plan
fixed the two notice counts, the three natural probe groups, the order of the
first three revisions, and the five- and ten-second request thresholds.
The decision criterion was that the narrow candidate remove empty writes
and leave no request above five seconds under the same workload.

The accepted comparison used the 300 microsecond relay setting. Six-second
injected gate holds were retained as an optional control and were not run
as part of this comparison. The extra candidate with the admission change
alone on top of the narrow build was conditional on a remaining five-second
wait. The condition did not occur.

## Conditions

- The sweep uses the direct-delivery code at
  `2a69f579c:apps/server/src/workers/direct_delivery.rs:1199` and the waiting
  selection and claim at
  `2a69f579c:packages/storage/src/ledger/messages/direct.rs:2698` and
  `2a69f579c:packages/storage/src/ledger/messages/direct.rs:1316`.
  The Receipt path starts at
  `2a69f579c:apps/server/src/workers.rs:2029`.
  Member Show uses `2a69f579c:apps/server/src/workers/formation_entry.rs:741`
  and `2a69f579c:apps/server/src/workers/formation_entry/read.rs:228`.
- Run order was `2a69f579c10719b6ab171dbd91291527d8d2aeea`,
  `4cde0b3f6cdd526e8b5decd8c05fec9f90ea81be`,
  `14e97ba1e9ec5375f46a26e9c3f31e88d4fb7cf9`,
  `e6013402c59cd669f01d6db4aec118197e040f7e`, and
  `dcca42fb7dde95f801f1225b4b7f2122810f0b5f`. The narrow build
  adds `b8faac5f7` and `e6aa2004d` to `e6013402c`.
  The test binaries logged their source revisions. Binary digests are unverified.
- The host was an Apple Silicon macOS 27.3 laptop with 10 logical CPUs and
  64 GiB of memory. The debug test process used Rust 1.101.0 and two Tokio
  runtime threads. Each group had a fresh disposable PostgreSQL 19.0
  database. The database VM resource limits, CPU ranges, host load, and
  operating-system cache state were not measured. The shared check slot excluded
  other scheduled heavy checks during a group.
- The real HTTP router served four enrolled Worker connections with observed
  window counts of 25, 19, 12, and 4. Nine Teams included one with 30,000
  Events. The high-load Node had 449 waiting rows across three seats
  (150, 150, 149). The low-load Node had 39 across four seats (10, 10, 10, 9).
  Each row was `non_delivery` with a null `offer_route` and referred to a
  `delivery_input_abandoned` version 2 event. The fixture generated these
  through Task registration, offer, attachment, admission, and expiry.
  Independent direct Messages supplied the start Receipts.
- The three groups per revision were Receipt first with observations,
  heartbeats and Member Show, Receipt first with two competing handshakes,
  and start Receipts from both sampled Nodes. All used the same natural
  high-load sweep without holding the dispatch gate in the fixture. A
  completed candidate query signalled the probes while dispatch continued.
  The first group also measured the low-load sweep in isolation. The
  primary fixture omitted periodic report and expiry sweeps. The HTTP
  client read the full response and allowed 35 seconds. Request threshold
  counts do not count actual Worker disconnects.
- The Rust fixture was added to each detached checkout's Server test module.
  The execution entry point was
  `cargo test --locked -p azami-server --lib postgres_disconnect_trial -- --ignored --nocapture --test-threads=1`,
  with the group selector, disposable database and relay set by the harness.
  The relay applied its delay to client-to-database TCP reads. For each group
  the median added round trip was 0.494–0.716 ms across the 15 calibrations.
  Each calibration used 32 direct and 32 relayed `SELECT 1` queries.
- There were three completed high-load sweep samples and one isolated
  low-load sweep sample per revision. Each HTTP operation and Node in the
  table has one sample per revision. The groups match by probe. A separate
  A/A baseline, alternate-order pairs, and percentile estimates were not run.

## Results

<a id="natural-dispatch"></a>

### Natural dispatch

| Revision | High-load sweep (s, range of 3) | Empty writes per sweep | Writer acquisitions | SQL statements | Low-load sweep (s) | Low-load empty writes | Over 5 s | Over 10 s |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `2a69f579c` | 7.668–8.058 | 898 | 903 | 4,105 | 0.663 | 78 | 10/12 | 2/12 |
| `4cde0b3f6` | 0.152–0.161 | 0 | 5 | 64 | 0.070 | 0 | 0/12 | 0/12 |
| `14e97ba1e` | 0.154–0.160 | 0 | 5 | 64 | 0.074 | 0 | 0/12 | 0/12 |
| `e6013402c` | 6.859–7.451 | 898 | 903 | 4,105 | 0.623 | 78 | 10/12 | 2/12 |
| `dcca42fb7` | 0.156–0.183 | 0 | 5 | 64–65 | 0.073 | 0 | 0/12 | 0/12 |

An empty write here is a transaction whose claim or unavailable update
affected zero rows. PostgreSQL writer lock acquisitions count transaction
entries. The baseline spent 5.24–5.46 seconds in 4,105 SQL statements per
sweep. The longest single statement was about 21 ms. A start Receipt on a
third Node waited on dispatch while holding admission. The low-load Node's
heartbeat spent 7.92 seconds before its first SQL statement, and its
handshake spent 7.55 seconds before its first. The Receipt spent under
13 ms in SQL. At the lock sample, admission was held and the observation
and sampled authorization locks were available.

Each HTTP cell gives high-load / low-load Node wall times in seconds. The
threshold columns above also include two Receipts from a third Node. The
Member Show pair uses the combined Prepare and Execute time once per Node.

| Revision | Observation | Heartbeat | Handshake | Start Receipt | Member Show HTTP |
| --- | ---: | ---: | ---: | ---: | ---: |
| `2a69f579c` | 16.135 / 8.788 | 15.686 / 8.645 | 7.545 / 7.547 | 7.754 / 7.734 | 0.328 / 0.095 |
| `4cde0b3f6` | 0.639 / 0.398 | 0.228 / 0.209 | 0.043 / 0.046 | 0.062 / 0.079 | 0.335 / 0.086 |
| `14e97ba1e` | 0.417 / 0.203 | 0.058 / 0.057 | 0.044 / 0.047 | 0.062 / 0.078 | 0.336 / 0.081 |
| `e6013402c` | 15.023 / 8.149 | 14.623 / 8.027 | 7.261 / 7.263 | 6.747 / 6.764 | 0.331 / 0.107 |
| `dcca42fb7` | 0.518 / 0.390 | 0.203 / 0.206 | 0.003 / 0.005 | 0.086 / 0.086 | 0.344 / 0.229 |

<a id="member-show"></a>

### Member Show

Every Member Show HTTP pair completed in about 0.344 seconds or less. The harness
supplied a confirmed local identity and explicit Team, with a stable
observation for the caller. It sent each RPC once. It bypassed the CLI,
managed Worker parent and child, local Herdr lookups, and client retries.

<a id="setup-attempts"></a>

### Setup attempts

Three starts exited 101. The fixture initially lacked the SQL seat-window
projection, then sent a duplicate Content-Type on subscription, then
supplied a Member Show seat incompatible with caller binding. These setup
attempts were excluded from the latency samples. After fixture corrections
all 15 natural groups exited 0, with the same product sources per revision.
A redundant replay queued after its sample completed was withdrawn at the
outer runner (exit 143). Its completed sample is counted once.

<a id="moved-recipient-writes"></a>

### Deliveries whose recipient moved

After the narrow build, the sweep still selected direct deliveries whose
recipient had moved to another Node, window, or conversation. In an isolated
test of `55c1f5e49`, each of nine such cases made one empty claim and one empty
fallback write per sweep, for 18 writes in total. Two sweeps were observed on
SQLite and on PostgreSQL 19. The number of such rows in ordinary use is
unmeasured, and no timing or A/A comparison was made.

`c99b076b6` and `81e08efab` removed those rows from the waiting selection at
`packages/storage/src/ledger/messages/direct.rs`. A selected four-test check
passed 4 of 4 on `55c1f5e49` and 0 of 4 on each candidate. Two failures were
product regressions. A sender's notice after an observed move was never
created, and a new coordinator did not receive an earlier Task notice. The
other two tests used the waiting list as evidence of unresolved work.
`68b252f8d` and `a0f750e5d` reverted both commits.

`706a12bd9` is a later candidate that records the sender's notice with the
seat change. Its full tests were canceled before they started, and its write
count is unmeasured. The analysis has SHA-256
`5a44c31c7a5765ef4573a41304511db43590f0165edf051c7225dde38efe4ef6`
and is available from the maintainers. The counts follow from the selection
rule and do not depend on the machine.

## Decision

Adopt the narrow candidate for the observed dispatch load. The version 2
Task input expiry notices no longer enter the sweep, and the tested
cross-Node delays fell below the five-second criterion. The narrow build
still holds admission while the tested Receipt waits for dispatch. The
combined build releases admission before that wait, and admission was free
during the lock sample while its handshakes completed in 3–5 ms.
The transaction counts describe the fixed workload. Wall times depend on
machine and database conditions.

Keep the empty writes for moved recipients in this release. They add database
work without losing or repeating a Message.

Keep the end-to-end Member Show latency question open. The test establishes
a Server HTTP baseline with a present caller projection.

The public samples retain all measured rows and omit local log paths.
See [dispatch cycles](worker-dispatch-admission-cycles.tsv),
[HTTP requests](worker-dispatch-admission-requests.tsv), and
[relay calibrations](worker-dispatch-admission-calibration.tsv).

Public sample SHA-256 values follow.

- worker-dispatch-admission-calibration.tsv: `d6812599c324eb8bad1c2f6677629d93447042792a3b2ed2d508997163508a27`
- worker-dispatch-admission-cycles.tsv: `894c729350c703d2dc53487eb6f7975d2f9569b37c3a45cfc00e7f69252edb3b`
- worker-dispatch-admission-requests.tsv: `bec2efab96e3686434959a78e50b23574fd0cf09f68e2feea8635328d5b1e294`

The original journals and fixture sources are retained separately.
Authorized readers can request them with this record and the original
sample checksum. There is no public archive URL.

| Original | SHA-256 |
| --- | --- |
| Dispatch cycle sample journal | `6992e8c2f4fb09b668f34ee99a7742973c005007b6b222b0c97023e564b36577` |
| HTTP request sample journal | `3fb30ec7460303ff19c0c84d6e0cb1718da6d7f8bfa2d72666c68f120066b7fa` |
| Relay calibration sample journal | `8810f247d792e5c38d4d3ee3fb783ae59f0f9dcb278b3814e65fbbba23b7f9d9` |
| Rust HTTP fixture | `98d20143ace0c756eeebf91077630fe6d42547bfa9a87088cdf2066451a7fc31` |
| Rust Ledger seed | `d09b57a99a7cd819f9de9ff005b34e2177c87cf546fa56d4038996c47af0d1f8` |
| Setup attempts, in order | `fdf14f8033b4081091e5d55b512435f113b8ce4c9f3f4b192c7080d928bc0f84`, `e2f7477adb37b691b8c5812659767d9ccfb009dc90d4ba6e2bf3ed4424768a12`, `6b3f672db91fc54efafa57063b0a2a900a2d0dff62bb02c7beac47e0c2427332` |

The test runner and disposable PostgreSQL profile were stopped and the
shared check slot was released after measurement. Logs, fixtures, and build
outputs remain in the isolated checkout.

## Revisit conditions

Repeat using the same Ledger workload when a request exceeds five seconds
on the narrow build or a waiting row repeatedly produces an empty claim
and unavailable update. Capture the statement counts and the pre-query
delay of a concurrent start Receipt and handshake.

For Member Show, run the actual CLI with a managed Worker and a controlled
Herdr fixture on a connected Worker generation. Measure from command
invocation to exit, local lookup and recheck per attempt, and server
projection revision and outcome per Prepare. Reopen the diagnosis when a
ten-second invocation can be tied to a local lookup, repeated Prepare
refusals, or elapsed Server work.
