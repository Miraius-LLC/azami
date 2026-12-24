+++
[[trials]]
date = "2026-12-24"
topic = "cli"
trial_kind = "latency"
title = "Recheck Task commands and window delivery latency"
status = "On hold"
reason = "All normal Task cohorts were below the 100 ms p95 investigation threshold during the quiet window."
revisit_when = "Repeat matched live reads, isolated writes, and delivery stages when a normal Task cohort returns to 100 ms p95."
anchor = "results"

[[trials]]
date = "2026-12-24"
topic = "cli"
trial_kind = "latency"
title = "Recheck prepared Task queries after the generic-plan switch"
status = "On hold"
reason = "Four Task queries switched on execution six in auto mode and stayed below 0.11 ms p95 of execution time."
revisit_when = "Repeat with the same statement and parameter shape when Task planning or execution takes a material part of invocation time."
anchor = "prepared-statements"

[[trials]]
date = "2026-12-24"
topic = "cli"
trial_kind = "latency"
title = "Qualify the close and cancel latency fixture"
status = "Stopped"
reason = "The first two reference pilots hit argument validation and delivery-admission guards before the normal completion path."
revisit_when = "Use supported flags and confirm the original delivery Receipt before timing normal Task completion."
anchor = "pilots-and-stopped-cases"
+++

# Task command and window delivery latency recheck

## Preregistration

Survey Task paths at `8c113febfe2abf9a5fa2c9a7b9ade424992444ea`. Flag a
median or p95 of at least 500 ms for correction and a p95 of at least 100 ms
for investigation. Measure at least 20 warm attempts per case. Report median,
nearest-rank p95, successful sample size, attempts and exit-code histogram.
Record idle timeout separately as expected behavior. Keep failed and stopped
cases visible. No product changes are under test.

Use the running release for owned Task reads and an isolated Server and Worker
on a restored PostgreSQL 19 copy for all benchmark writes and delivery.
Restore without owners or grants and run ANALYZE. Use synthetic Tasks and
reports with a fixture terminal and native endpoint. Measure native submission
as a stage and distinguish it from a real agent beginning to read. Use
monotonic CLI launch-to-exit timing, loopback RPC request-to-first-response
tracing on the copy, and repeated PostgreSQL executions on one connection.
Distinguish statement execution from client, transport and Server overhead.

Collect decision data only in the scheduled ten-minute quiet period, with a
host-wide timing lock and a shared heavy-check slot, for at most two minutes
each. Record load at lock admission. Treat earlier pilots as reference. The
known run-list query and Node Team directory are outside this survey.
Delivery preparation separation and the cancellation index are outside the
change recommendations.

### Cases and timing boundaries

- Read-only release invocations use the current seated context and the same owned
  Task. Use `task list --json`, `task list --all --json`,
  `task read TASK [--history] --json`, and explicit
  `task wait TASK --after=0 --timeout=2 --json` against an existing Result.
  Use `--version` as a process-launch control.
  For phase attribution, repeat those five reads with a matched release
  build plus timing spans. Collect only numeric timings. The local observation
  phase can overlap the preparation-local phase. The RPC phases include client
  and transport, Server processing, and database work. Trace the HTTP
  connector separately to time connection setup including TLS when selected.
- Reuse the isolated compatibility fixture in
  `apps/azami/tests/shared_entry_compat.rs:190`. Exercise explicit and inferred
  assignment, Command ID lookup, both Report kinds, short-reference close and
  cancel, the isolated comparison reads, explicit ready Progress and Result
  waits, an unscoped ready Result wait, and the deliberate idle timeout.
  The pending-Result case starts the writer after the first wait Execute RPC
  starts. The two CLI processes overlap only for that case. Report the writer
  exit to waiter exit interval separately.
- For delivery, start the timer when beginning the create command. Record when
  the isolated native queue receives the matching input, relative to both CLI
  launch and CLI exit. Have the fixture submit the exact captured prompt through
  the standard hook and wait for the corresponding committed turn-start Receipt.
  The fixture supplies the prompt-submit event immediately. The resulting
  Receipt interval measures the fixture and product path under that assumption.
- For a case, take three warm-up rounds and 22 serial attempts. The diagnostic
  and release cohorts are repeat observations of the same read workload.
  Preserve the first and second half medians as a drift check. For isolated
  RPC spans, measure from request recognition in a loopback relay to first
  Server response bytes. Include PostgreSQL statement totals by isolated block
  as supporting evidence and distinguish them from single-invocation SQL
  time. Use one PostgreSQL connection for prepared-statement samples in
  `auto`, forced custom, and forced generic modes. Retain both plan counters
  on each execution to locate the switch without inferring it from timing.

## Conditions

- Baseline and candidate product revision `8c113febfe2abf9a5fa2c9a7b9ade424992444ea`.
  The release CLI SHA-256 is
  `2cbc17c0bbe9eaf16971215d2724b7ce76424a459f153663e85ac1c31ea2429d`.
  The instrumented CLI is
  `8b1a6894cb4bc46f16b3fbc40f6579aceb23e9bc3883fe497ffabea923bdc306`.
  The isolated CLI and Worker execute the unchanged release binary. The
  Server runs the matching optimized Rust 1.100.1 compatibility fixture.
- A shared Darwin 27.3.0 arm64 host has 18 logical CPUs with six performance
  and twelve efficiency CPUs. Its isolated PostgreSQL 19.0 service runs
  in a two-vCPU VM with about 2.83 GiB of memory. A single recurring
  harness owns its isolated Server, Worker, terminal, and DB.
- The restored dump had 3,753 Events, 723 report bodies, and one Team before
  inserting synthetic data. The restore passed with ownership and grants
  skipped and was followed by ANALYZE. The source dump stays private.
  Original dump SHA-256
  `5c92d72147e3647c4c61128cacf41e415b8787f2c92a32461d6f974a0a51ec7a`.
  No report content, Team identifiers, or machine names are included here.
- The live read probe delivered one latest Report and six history rows for
  the selected Task. The live Task lists showed one open entry and 23
  entries with all statuses during setup.
- The nine timing groups started between 17:21:10 and 17:23:19 JST in
  the scheduled 17:20–17:30 window on December 24. One-minute load at
  admission ranged from 0.99 to 2.12. Each group held the shared admission
  slot and exclusive timing lock. No compiler process was observed at
  admission. The longest measured group held the lock about 25 seconds.
  The admission sample can include other windows waiting for the same
  lock. The raw record is [timing-group load](task-latency-recheck-load.tsv).

## Results

No regular success cohort met the 100 ms p95 investigation threshold.
The largest p95 was 67.94 ms for create through a simulated turn-start
Receipt. The largest normal CLI p95 was 66.96 ms for a live wait with an
existing Result. The deliberate one-second deadline exited 7 in every
attempt and is kept apart from successful waits. All normal cases and
diagnostic reads completed 22 of 22 with exit 0.

| Entry point | Cohort | p50 ms | p95 ms | Samples / attempts | Exits |
| --- | --- | ---: | ---: | ---: | --- |
| `startup-version` | live | 5.34 | 5.56 | 22 / 22 | 0=22 |
| `list-open` | live | 22.29 | 23.70 | 22 / 22 | 0=22 |
| `list-all` | live | 23.92 | 25.84 | 22 / 22 | 0=22 |
| `read-latest-full` | live | 23.09 | 52.00 | 22 / 22 | 0=22 |
| `read-history-full` | live | 23.32 | 25.95 | 22 / 22 | 0=22 |
| `wait-existing-live` | live | 31.06 | 66.96 | 22 / 22 | 0=22 |
| `create-explicit` | write | 14.04 | 16.15 | 22 / 22 | 0=22 |
| `create-inferred` | cancel | 20.17 | 22.14 | 22 / 22 | 0=22 |
| `create-lookup` | write | 17.87 | 19.58 | 22 / 22 | 0=22 |
| `write-progress` | write | 11.72 | 13.40 | 22 / 22 | 0=22 |
| `write-result` | write | 11.96 | 13.33 | 22 / 22 | 0=22 |
| `close-short` | write | 13.74 | 16.10 | 22 / 22 | 0=22 |
| `cancel-short` | cancel | 13.90 | 17.14 | 22 / 22 | 0=22 |
| `fixture-list-open` | read | 9.71 | 10.74 | 22 / 22 | 0=22 |
| `fixture-list-all` | read | 10.26 | 12.16 | 22 / 22 | 0=22 |
| `fixture-read-latest` | read | 11.98 | 13.29 | 22 / 22 | 0=22 |
| `fixture-read-history` | read | 11.94 | 13.18 | 22 / 22 | 0=22 |
| `read-short` | wait | 13.64 | 15.37 | 22 / 22 | 0=22 |
| `wait-progress-ready` | wait | 19.81 | 25.48 | 22 / 22 | 0=22 |
| `wait-result-ready` | wait | 17.16 | 19.50 | 22 / 22 | 0=22 |
| `wait-open-ready` | wait | 13.30 | 16.72 | 22 / 22 | 0=22 |
| `wait-while-pending` | wake | 25.05 | 29.19 | 22 / 22 | 0=22 |
| `write-into-held-wait` | wake | 11.74 | 13.08 | 22 / 22 | 0=22 |
| `result-exit-to-wait-exit` | wake | 4.21 | 7.39 | 22 / 22 | 0=22 |
| `idle-wait` (intentional deadline) | wait | 1007.14 | 1009.00 | 22 / 22 | 7=22 |
| `create-for-delivery` | delivery | 14.86 | 16.67 | 22 / 22 | 0=22 |
| `create-to-native` | delivery | 34.01 | 39.77 | 22 / 22 | 0=22 |
| `create-exit-to-native` | delivery | 18.68 | 20.62 | 22 / 22 | 0=22 |
| `create-to-simulated-start-receipt` | delivery | 58.25 | 67.94 | 22 / 22 | 0=22 |

### Startup, local observation, and RPCs

| Live diagnostic case | Local seat check p50 / p95 ms | TCP and TLS connect p50 / p95 ms | RPCs after removing connect p50 / p95 ms |
| --- | ---: | ---: | ---: |
| `list-open` | 5.62 / 6.11 | 6.06 / 8.31 | 5.10 / 7.56 |
| `list-all` | 5.60 / 6.24 | 5.85 / 6.43 | 5.87 / 7.16 |
| `read-latest-full` | 5.65 / 6.16 | 5.88 / 6.58 | 5.55 / 6.10 |
| `read-history-full` | 5.60 / 6.35 | 5.91 / 34.66 | 5.61 / 8.86 |
| `wait-existing-live` | 10.69 / 12.17 | 5.87 / 6.49 | 6.56 / 9.94 |

Startup through the installed binary was 5.34 / 5.56 ms p50/p95.
The existing-Result wait diagnostic made one Prepare and two subsequent
read cycles per invocation. In the slowest instrumented history sample,
39.29 ms of 90.53 ms elapsed was in connection setup. The two spans after
removing connection setup took 37.50 ms. The corresponding seat checks
took 7.06 ms. The slowest instrumented existing-Result wait spent 40.74
ms in Prepare including 5.66 ms of connection setup, and 11.04 ms in
local observation. These samples point to individual communication and
RPC outliers. The RPC remainder includes egress, Server handling and SQL,
so it cannot locate the remainder inside the live Server.

In the isolated write cohort, explicit creation used two RPCs with
7.11 / 8.79 ms total observed RPC time. Inferred creation used four
RPCs with 12.91 / 14.28 ms total. The latter p95 of 22.14 ms includes
the additional recipient lookup. The fixture records first response
bytes at the relay and combines its loopback transport with Server time.
Across the isolated CLI timing groups, the highest PostgreSQL statement
execution maximum was 8.54 ms. Those statistics include the fixture
verifications and background Worker calls. They quantify statement
execution separately and cannot attribute a particular live RPC to SQL.

### Prepared statements

| Prepared query, auto | Execution p50 / p95 ms | Attempts | First generic | First 5 p50 ms | Later p50 ms |
| --- | ---: | ---: | ---: | ---: | ---: |
| `seat-directory` | 0.01 / 0.02 | 22 | 6 | 0.01 | 0.01 |
| `history-suffix` | 0.09 / 0.10 | 22 | 6 | 0.09 | 0.09 |
| `short-task` | 0.01 / 0.01 | 22 | 6 | 0.01 | 0.01 |
| `report-bodies` | 0.02 / 0.02 | 22 | 6 | 0.01 | 0.02 |

The prepared cases are the seated directory, cached Team history suffix,
short Task selector and report-body lookup
(`packages/storage/src/ledger/member_entry.rs:553`,
`packages/storage/src/ledger.rs:5924`,
`packages/storage/src/ledger/member_entry.rs:1289`,
`packages/storage/src/ledger/report_content.rs:256`). For each query,
22 executions per mode on the same connection retained the plan counters
and the planning and execution times. PG19 chose a generic plan on
execution six in all four auto cohorts. The greatest execution p95 across
the 12 query-and-mode cohorts was 0.103 ms. The two forced modes produced
p95 execution times under 0.10 ms for each query. The warm history suffix
returned 17 rows and the report body query returned 16. These bounds
describe the measured parameters and cached plans.

### Evidence

The numeric originals and their SHA-256 digests are below. Stage p95s are
calculated from the per-sample rows before rounding. Half-series medians
are available from the sample indices. The fixture Team accumulated
synthetic history across rounds.

| Raw data | SHA-256 |
| --- | --- |
| [cli](task-latency-recheck-cli.tsv) | `1d9a9f6cc0f672c06169d18d0f8a5a12537a4e39aaeed98ad8827c522395a8a6` |
| [live-phases](task-latency-recheck-live-phases.tsv) | `be3b2c9b7e9502d9d19758ce0927d6791e18619f05f83fbe8d91248c2b0a2f4e` |
| [prepared-sql](task-latency-recheck-prepared-sql.tsv) | `7415f68f5cc4fe238c5e0df286cac416f65d150b12fd37e4345858ac7825dbf2` |
| [sql-stats](task-latency-recheck-sql-stats.tsv) | `7b9329966e5826f395b9762199efb8198733e86780ab79878507882af9d28fc1` |
| [load](task-latency-recheck-load.tsv) | `eec9b467b45044dd6fbb52c6ce10d8221ab9e8500c676a544a72bc26e987563c` |
| [pilots](task-latency-recheck-pilots.tsv) | `0a9c94c371dc82bb86c4c2568a0fb0f473ee47b569af6685ca8b164eec670a09` |

### Pilots and stopped cases

The first isolated pilot stopped the close, cancel and inferred-create cases
with exit 2. The close and cancel sample had used an unsupported short
command-ID option. The inferred-create pilot supplied a command ID while
omitting the recipient. Leaving the command ID unset selected inferred
creation. The second pilot corrected the arguments and
successfully created Tasks, then hit exit 5 on close and cancel before the
Codex input had a confirmed turn-start Receipt. The qualified pilot submitted
the matching synthetic prompt through the native hook and confirmed that
Receipt before timing either completion command. There was no retry of the
failed writes in the same sample.

Both unqualified fixture pilots and the quiet-window preflight ran outside
the scheduled timing window. The [pilot samples](task-latency-recheck-pilots.tsv)
retain those exits and timings as reference. The idle-wait exit 7 is the
requested one-second deadline. A logged-in agent taking input from its real
queue, starting a turn, and attending to the Task were outside the fixture.

## Decision

Carry the current Task implementation forward. The preregistered thresholds
yield no red or yellow cases for these cohorts. Keep the ready-wait and
simulated read-start Receipt measurements as baselines for comparable
quiet-host and loopback PG19 trials. Use actual provider events to measure
real agent queue wait and turn start when those stages need qualification.

## Revisit conditions

If a regular Task cohort again reaches 100 ms p95, repeat the same
invocation with the release and phase probe. For a repeated connection
tail, isolate connection establishment on the same path before changing
any policy. If the RPC remainder grows, correlate individual Server
handlers with PostgreSQL wait and execution time before changing a
query. A recurrence isolated to real queue wait calls for a measured
provider dequeue or prompt-submit boundary under a representative workload.
