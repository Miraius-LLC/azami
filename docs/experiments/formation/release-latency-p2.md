+++
[[trials]]
date = "2026-12-12"
topic = "formation"
trial_kind = "latency"
title = "CLI and lifecycle baseline"
status = "On hold"
reason = "Reference timings identify startup, snapshot and reconnect boundaries. The busy forwarded DB and the excluded seating failure limit attribution."
anchor = "trial-cli-lifecycle"
revisit_when = "Use the same CLI arguments and fixture under local SQLite and local PostgreSQL. For reconnect, member setup and startup, select the corresponding boundaries in Improvement candidates; preregister the minimum worthwhile latency gain before applying a change and require it to exceed A/A with equivalent outcomes."

[[trials]]
date = "2026-12-12"
topic = "formation"
trial_kind = "latency"
title = "Offer, spool ACK and Receipt recovery baseline"
status = "On hold"
reason = "The synthetic provider does not include native prompt handling. Recovery readback includes 25 ms polling and cannot establish online Receipt commit latency."
anchor = "trial-offer-and-recovery"
revisit_when = "Use the same offer/ACK/replay fixtures for comparisons. Measure native Delivery separately on the same fixed body and route, against matching p95 budgets. For recovery, preregister the gain threshold before testing; verify one input and one persisted Receipt."

[[trials]]
date = "2026-12-12"
topic = "formation"
trial_kind = "latency"
title = "SQLite survey warm-up with incomplete hook arguments"
status = "Stopped"
reason = "The installed hook argument assertion stopped the fixture before the sequence completed."
anchor = "cli-and-service-lifecycle"
revisit_when = "Use the complete installed hook arguments and require the expected result markers before timed sampling."

[[trials]]
date = "2026-12-12"
topic = "formation"
trial_kind = "latency"
title = "SQLite survey warm-up with mismatched status marker"
status = "Stopped"
reason = "The expected Member name was absent from the status representation, so the warm-up did not complete."
anchor = "cli-and-service-lifecycle"
revisit_when = "Use the documented status representation and verify the selected Member and Run markers before timed sampling."

[[trials]]
date = "2026-12-12"
topic = "formation"
trial_kind = "latency"
title = "PostgreSQL release survey seating trial without observations"
status = "Unmeasurable"
reason = "The Worker connection event arrived before the fixture could resolve the seating labels, so the full trial did not complete."
anchor = "trial-postgresql-seating"
revisit_when = "Repeat the same loopback fixture and distinguish the Worker connection event from the arrival of its initial observations. Require valid seating and the complete command sequence before computing paired results."
+++

# Release latency survey

## Trial records

Target line numbers refer to `6f3a6b49`. The A/A width is the largest absolute difference within consecutive A/B slots of the same build, calculated from the tracked CSV. A pair with a failed trial is excluded from this spread, while the linked results retain their original eligible sample counts and slot medians.

| Method and decision | Target (file:line) | Baseline and candidate | Machine conditions | Results and comparison | Reason | Machine dependence | Original evidence (SHA-256) | Revisit conditions |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| <a id="trial-cli-lifecycle"></a> 12 Dec 2026 — CLI and lifecycle baseline — **On hold** | `apps/azami/tests/cli_smoke.rs:2473`; `apps/server/src/lib.rs:325`; `apps/worker/src/connection.rs:148`. | `6f3a6b49ba8d9b43fe8d27ab79057aaabe1c56d1` for both slots; no candidate benchmarked. | Apple M5 Pro, arm64 macOS 27.2.1, 18 logical CPUs, Rust 1.100.1; client one-minute load 1.6–2.8. SQLite local; PostgreSQL 19.0 via SSH to a shared 32-logical-CPU Linux host (load above 100 near the end). | Five complete SQLite pairs and four complete PostgreSQL pairs (one failed trial; nine eligible PostgreSQL samples). Maximum absolute paired A/A differences for SQLite/PostgreSQL: assign 1.568/184.779 ms, Report 5.490/198.645 ms, startup 8.472/702.998 ms, stop-to-connected 46.583/196.770 ms. Candidate A/B: Not measured. | Reference timings identify startup, snapshot and reconnect boundaries. The busy forwarded DB and the excluded seating failure limit attribution. | Yes; the DB route, host load, and reconnect jitter are included. | [Tracked sample CSV](release-latency-p2-samples.csv) `475c99dfb34740e50790c2616911d3bcdfa1fc03752dc4af858d1cfb4f968386`; main runner `2ee4d18fe5bcb428fa6e6685635c4069a19dd120c29b7177f8622ad5d9d60443`; raw log `fd2c703140c498ed5ab5bf40c32ce701c6dfd30816cc3de6a74955007e573999`. | Use the same CLI arguments and fixture under local SQLite and local PostgreSQL. For reconnect, member setup and startup, select the corresponding boundaries in [Improvement candidates](#improvement-candidates); preregister the minimum worthwhile latency gain before applying a change and require it to exceed A/A with equivalent outcomes. |
| <a id="trial-offer-and-recovery"></a> 12 Dec 2026 — Offer, spool ACK and Receipt recovery baseline — **On hold** | `apps/azami/tests/worker_receipts.rs:75` (spool/replay) and `apps/azami/tests/worker_receipts.rs:326` (offer fixture); `apps/azami/src/main.rs:54`. | `6f3a6b49` release code for both slots; instrumented fixture identified by source digest. No candidate benchmarked. | Apple M5 Pro, arm64 macOS 27.2.1, 18 logical CPUs, Rust 1.100.1; offer and Receipt client load: No machine conditions recorded. SQLite local; PostgreSQL 19.0 via SSH to a shared 32-logical-CPU Linux host (load above 100 near the end of collection). | Five measured pairs per fixture and backend after warm-up. Maximum absolute paired A/A differences (SQLite/PostgreSQL): offer 0.655/111.930 ms, offline ACK 1.345/2.210 ms, readiness-to-Receipt observation 0.261/265.605 ms. Candidate A/B and online native Receipt commit: Not measured. | The synthetic provider does not include native prompt handling. Recovery readback includes 25 ms polling and cannot establish online Receipt commit latency. | Yes for observed wall time; runtime and DB path are part of the measurement. | [Tracked sample CSV](release-latency-p2-samples.csv) `475c99dfb34740e50790c2616911d3bcdfa1fc03752dc4af858d1cfb4f968386`; instrumented fixture `84afd7ce50c73e0f5615d0e727ff78a55d656744cd4ea47728026819651d8add`; raw log `8c87b6b7f01190c21989c85672fe6687b9610607968c11030f2bf8a0b3a7c676`. | Use the same offer/ACK/replay fixtures for comparisons. Measure native Delivery separately on the same fixed body and route, against matching [p95 budgets](../../../openspec/changes/archive/2026-12-28-measure-formation-workflow/tasks.md#2-measure-native-delivery). For recovery, preregister the gain threshold before testing; verify one input and one persisted Receipt. |

## Preregistration (2026-12-12)

Baseline: `6f3a6b49ba8d9b43fe8d27ab79057aaabe1c56d1`, the locked release
build, on an 18-logical-core arm64 macOS host. Verify the binary digest
before sampling and log ordinary host load. The host remains shared.
Use a local SQLite ledger and a disposable PostgreSQL 19 ledger. If the
PostgreSQL socket must be forwarded from Linux, record that transport
and the remote load and evaluate variation within each backend.

Hypothesis: member context setup and the server round trips dominate
short CLI commands. Offer, Worker submission, and Receipt persistence
may have different latency drivers. Retain the command results, durable
Receipt semantics, and the Worker connection and delivery fences when
evaluating improvements. This is a baseline survey. Only advance a
candidate if a plausible user-facing gain exceeds the measured A/A
variation at the same boundary. There is no product change in this run.

Use independent scratch configurations and equivalent two-member Runs with
short fixed summaries, acceptance criteria, and report bodies. Run
`azami --json assign`, `report`, `inbox`, `status`, `assign reports`,
`assign close`, and `azami --help` as separate processes with captured
output. Check exit status and semantic result before aggregating. Time
fresh Server process to successful `/readyz`, `azami worker join` with
pairing prepared, and Server ready to reconnected Worker after replacement.
Use the fixture provider protocol from the CLI smoke test and log the
input submission boundary where observable. Measure the installed hook
launcher with a fixture-owned agent payload and verify local intake and
the ledger Receipt separately. A fixture provider has no native TUI
processing time. Report any native boundary that could not be observed.

Use monotonic process and fixture clocks. Run one warm-up and ten measured
serial trials per backend, labelled A/B/A/B through five pairs. Provision
fresh ledgers for cold starts where practical and use unique command IDs
for writes. Summarize each cohort independently with median and
min–max, including count, failed attempts, and instrumentation resolution.
Inspect the paired median difference against the baseline spread. This
count supports descriptive ranges, not tail claims. No live Workers,
agent trust settings, or global hook settings participate.

## Results (2026-12-12)

The locked release build used Rust 1.100.1 on Apple M5 Pro, macOS 27.2.1.
The binary SHA-256 was
`998cf02559e55728c5cf8431a49f377a19eb909b3e3543558e17eaac7f9793e7`.
The one-minute load sampled during the CLI series was about 1.6–2.8 on
the 18-core client host. The 32-logical-CPU Linux DB host remained shared
and had a one-minute load above 100 near the end of collection.
PostgreSQL 19.0 lived on that host and the App Server reached its private
Unix socket through SSH forwarding. The PostgreSQL columns include that
route and load. Use them to compare stages within the fixture and to size
the uncertainty. A local DB deployment was only measured for SQLite.

The [release latency sample data](release-latency-p2-samples.csv) covers
the CLI commands, the offer series, and the Receipt series. Timings are milliseconds.
Values in brackets are observed minima and maxima. A/B are the medians
of the two **identical** cohorts and bound normal variation in this run.
No candidate was benchmarked.

### CLI and service lifecycle

| Stage | SQLite median [min, max] | A/B | PostgreSQL over SSH median [min, max] | A/B |
| --- | ---: | ---: | ---: | ---: |
| Root `--help` | 19.8 [7.1, 21.7] | 19.5/20.1 | 19.9 [17.9, 22.4] | 20.2/19.7 |
| `assign` | 11.0 [9.4, 12.6] | 10.9/11.0 | 248.0 [63.2, 483.3] | 267.4/245.1 |
| `report --kind result` | 8.3 [8.1, 13.9] | 8.4/8.3 | 232.6 [53.0, 312.6] | 242.0/232.6 |
| `inbox` | 9.4 [8.2, 12.4] | 9.4/9.3 | 171.5 [48.0, 412.4] | 222.4/156.9 |
| Member `status` | 8.3 [7.7, 12.6] | 8.3/8.3 | 165.8 [42.6, 198.5] | 146.5/165.8 |
| `assign reports` | 7.8 [7.7, 13.3] | 7.8/7.9 | 163.3 [135.7, 360.9] | 176.7/157.9 |
| `assign close` | 8.2 [8.0, 14.0] | 8.3/8.1 | 166.6 [107.2, 293.9] | 159.6/198.1 |
| Server spawn to fresh Ledger ready | 18.4 [10.4, 18.9] | 17.5/18.6 | 639.2 [131.8, 883.5] | 699.9/639.2 |
| Replacement spawn to existing Ledger ready | 9.5 [8.8, 11.0] | 9.5/9.5 | 329.9 [169.5, 413.8] | 334.6/267.0 |
| Worker `join` with pairing prepared | 18.5 [16.9, 19.2] | 18.5/18.3 | 93.1 [38.1, 238.8] | 73.6/101.8 |
| Worker spawn to Server connection event | 17.3 [16.6, 24.9] | 17.3/17.3 | 45.6 [36.0, 110.3] | 43.9/62.7 |
| Replacement ready to Worker connection event | 144.0 [105.7, 193.9] | 151.6/136.4 | 70.5 [36.6, 291.9] | 105.9/60.0 |
| Stop requested to Worker connection event | 155.0 [116.6, 204.9] | 162.6/146.7 | 455.4 [368.9, 584.2] | 464.5/444.4 |
| Installed hook via shell, ordinary prompt | 17.2 [8.5, 18.2] | 17.7/17.0 | 17.2 [10.8, 18.3] | 17.0/17.4 |
| Same hook on fixture frame, socket echoing ACK | 12.3 [7.0, 12.9] | 12.4/12.1 | 12.6 [9.0, 12.9] | 12.8/12.4 |

Each trial sampled the same loopback CLI, Server, and Worker binaries.
The Herdr fixture served `events.subscribe` and `session.snapshot` for
the same two panes used in the CLI smoke test. CLI samples use
`--json`, explicit `--as-member` and `--run`, one result report on
stdin, and a one-item report page. Captured output matched the expected
assignment, report, or Run markers and the equivalent byte lengths,
apart from a one-byte difference in report records containing timestamps.
For serving readiness and log visibility, polling used a minimum
5 ms interval. A connection event precedes completion of initial
observation.

<a id="trial-postgresql-seating"></a>

One of the ten measured PostgreSQL trials reached the
connection event but its immediate `run start` could not resolve the
seating labels (`invalid_arguments`, exit 2). This is consistent with
observations having yet to reach the Server. It was kept in the raw data
and excluded from all medians so that the rows describe the same complete
trial population, n=10 and n=9. The failed attempt has no complete timing
row for the planned comparison. The failed sample is in the tracked CSV. A trial may spend some reconnect backoff
while the replacement is still starting, so ready-to-connected is not
an end-to-end comparison of recovery across databases.

Two initial SQLite warm-up attempts stopped on fixture assertions
before completing the sequence. The first used an incomplete installed
hook argument list. The second required a member name that the status
representation did not contain. The final warm-up passed for both DBs.
The two stopped warm-ups used the SQLite fixture and the release build
identified above. Per-attempt machine conditions were not recorded.
Complete timings, A/A and A/B were Not measured for these attempts.
Machine dependence is undetermined. Separate warm-up log digests were
not recorded. The successful warm-up revealed a benign socket close during fixture
shutdown; the final runner tolerates writes to a closed fixture peer.
The main runner SHA-256 was
`2ee4d18fe5bcb428fa6e6685635c4069a19dd120c29b7177f8622ad5d9d60443`.
The raw main runner log SHA-256 was
`fd2c703140c498ed5ab5bf40c32ce701c6dfd30816cc3de6a74955007e573999`.

First provider snapshot receipt separates local startup and setup from
remaining observations, credentials, RPC, and result output. Median
time before/after it for `assign` was 7.4/3.6 ms on SQLite and
18.6/230.8 ms over the PostgreSQL route. For `report` it was 5.7/2.7 ms
and 18.4/212.7 ms. Across the other member commands the remaining stage
was 2.2–2.6 ms on SQLite and 145–153 ms over that route. The snapshot
boundary does not isolate individual RPCs.

### Delivery and Receipt

| Stage | SQLite median [min, max] | A/B | PostgreSQL over SSH median [min, max] | A/B |
| --- | ---: | ---: | ---: | ---: |
| Ledger assignment issue to fenced reservation | 0 [0, 0] | 0/0 | 0 [0, 0] | 0/0 |
| Ledger assignment issue to route deferral | 1 [1, 2] | 1/2 | 116 [20, 197] | 104.5/116 |
| Assignment RPC start to Worker offer observed | 2.17 [1.70, 2.46] | 2.04/2.36 | 113.13 [67.11, 192.33] | 119.46/101.69 |
| First hook shell invocation to durable local spool ACK during outage | 21.97 [21.38, 23.28] | 21.79/22.15 | 30.50 [28.64, 31.58] | 30.36/30.65 |
| Replacement Server ready to both stored Receipts observed | 29.57 [28.73, 29.79] | 29.56/29.57 | 415.71 [320.46, 643.47] | 379.57/438.37 |

Issue and reservation share a timestamp in the same commit. A zero
does not measure dispatch. The route deferral fixture exercised the
decision before input. The separate offer fixture sampled the existing
Worker callback after awaiting the assignment reply, so that number
includes the wait for the reply and can overstate the offer arrival time.

For offer and spool timing, use the release build and the existing
[`worker_receipts` integration fixtures](../../../apps/azami/tests/worker_receipts.rs),
with monotonic probes around the assignment call, the awaited offer, the
installed hook exit, and replacement readiness and the successful
Ledger read. The spool fixture makes the hook wait for a real local
durable ACK and then verifies exactly one replayed Receipt per Delivery.
The Ledger read uses the fixture's 25 ms poll interval and opens a new
reader. These are recovery observations. They include reading and
polling costs and do not give an online Receipt commit time. Both
fixtures passed 44 of 44 invocations, including four warm-ups. The
instrumented fixture source SHA-256 was
`84afd7ce50c73e0f5615d0e727ff78a55d656744cd4ea47728026819651d8add`,
and its raw log SHA-256 was
`8c87b6b7f01190c21989c85672fe6687b9610607968c11030f2bf8a0b3a7c676`.

The reported 1.1–2.7 s real Formation delivery latency is context from
the assignment. Native input, agent prompt processing, and online
Receipt persistence in a real Formation were unobserved in this survey.
The synthetic stages cannot be added into a measured end-to-end value,
or subtracted from the 1.1–2.7 s interval to attribute its remainder.

### Improvement candidates

| Priority and boundary | User impact and estimated scope | Candidate and verification |
| --- | --- | --- |
| First: native delivery | The reported real end-to-end wait is the largest user-visible interval. The local hook process and spool ACK took roughly 12–31 ms in the fixtures. The native interval still needs attribution. | Correlate assignment command, offer, native submit begin/end, hook entry, local ACK, and committed Receipt by Delivery ID without logging prompt or credentials. Use the real Formation entry point, and keep the observation and admission fences. Choose an optimization after the native stages are measured. |
| Second: reconnect after a short planned outage | SQLite took about 155 ms from stop to connected, with one observed first backoff of 107–195 ms. PostgreSQL through the forwarded socket took about 455 ms, with two attempts. The first wait offers a theoretical saving of tens of milliseconds if the replacement is already ready. | Compare the existing first retry to a shorter jitter window for planned replacement, or a readiness-triggered retry. Keep exponential backoff on subsequent failures and check aggregate retry load, resubscription, and duplicate input. [Worker reconnect loop](../../../apps/worker/src/connection.rs#L360), [default timing](../../../packages/config/src/worker_deployment.rs#L29). |
| Third: member credential and read/write phases | SQLite member commands completed in a median of 8–11 ms. The forwarded DB path spent 145–231 ms after its first snapshot, with large A/A spread. Saving one exchange could matter on a higher-latency path. | In a same-host PostgreSQL run, split local observation, handshake, preparation, exchange, and final command. Consolidate a read or transport step only if repeatable. Preserve the fresh observation after preparation, binding checks, and report retry identity. [Member connection](../../../apps/azami/src/main.rs#L464), [prepare and revalidate](../../../apps/worker/src/member_credentials.rs#L40). |
| Startup and join | SQLite startup and join were near 18 ms. Forwarded PostgreSQL fresh startup was about 639 ms and warmed replacement 330 ms, but attribution to the DB engine would require a local fixture. | Split connection pool initialization, migrations, reader registration, and readiness on a local PostgreSQL server. Keep readiness false until the Ledger can serve. [Startup migration](../../../apps/server/src/lib.rs#L373). |
| Help and hook startup | Per invocation, the measured help and ordinary hook were around 17–20 ms. The ordinary hook starts on each submitted prompt, but the two hook variants ran at different points in each trial and their timings cannot estimate a persistence delta. | Leave these below the native delivery and recovery work. Consider a paired same-path hook startup comparison if its invocation frequency makes the measured cost material. [Early hook entry point](../../../apps/azami/src/main.rs#L30). |

No product file was modified. The sample CSV removes scratch host paths
and retains successful and failed samples from the measured cohorts.
The fixture processes exited after each run. Scratch logs and Ledgers were
retained as evidence, and the PostgreSQL test service and forwarding
connection were stopped.
