+++
date = "2026-12-24"
topic = "cli"
trial_kind = "latency"
title = "Seated reads through the managed Worker"
status = "Declined"
reason = "Writing the first request immediately after connecting brought live p95 below 100 ms with the existing checks. An earlier tool shell could still supply a previous conversation ID after clear."
revisit_when = "Reopen when serial Herdr requests are again a material component of measured live command latency."
+++

# Managed Worker caller verification latency

## Preregistration

Compare process-launch-to-result latency for `task wait --team TEAM` with a
recorded Result and `message read --team TEAM` with an existing inbox item.
Keep the same binary, Worker, Server, Team, inputs and launch environment.
Vary only whether the test service manager supplies its Worker process.
Compare the existing CLI-side host check with the managed Worker relay.

Run one warm-up pair, eight A/A pairs, then 20 A/B pairs per command.
Alternate order and use fresh checkpoint locations. Keep failed samples
separate. Count connections, Server RPCs and targeted pane requests. Check
that both sides return the same content. Compare nearest-rank p95 against
100 ms. Check that the one-minute load is below 5 before starting on the
macOS test machine. Use a synthetic Herdr socket and the SQLite fixture for
the first pass. A PostgreSQL 19 comparison is required for deployment claims.

Run the `shared_entry_compat::managed_caller_read_comparison` integration
test with `AZAMI_TEST_MANAGED_CALLER_MEASURE=1` and its output preserved.
Its process-scoped service-manager fixture
excludes the cost of discovery through launchd, systemd, or Task Scheduler.
It uses the real local Worker stream and isolated Ledger.

Separately, compare the read-only Herdr RPC portion against a running Herdr
session and the invoking pane. The whole-session route subscribes and reads
the snapshot. The targeted route reads the pane and its foreground processes
in parallel. Compare only the host portion and require the same pane and
session. Run one warm-up pair, eight A/A pairs and 20 A/B pairs. Record time,
request count and response bytes. This trial excludes Worker and Server
processing and does not replace the end-to-end test.

The follow-up runs the same command fixture with ordinary replies and with a
107 ms delay before every response to `events.subscribe`, `session.snapshot`,
`pane.get`, and `pane.process_info`. Count the CLI and Worker requests at the
fixture socket, and show the Worker's subscription and snapshot counts
separately to expose background activity. Use the same warm-up, A/A and A/B
counts. This deliberately delays every matching RPC. It tests serial waiting
and parallelism, and does not estimate the observed frequency of the slow
Herdr state. Enable the delayed cohort with
`AZAMI_TEST_MANAGED_CALLER_HERDR_DELAY=1`.

The live socket harness is in experiment revision `591de18b2` at
`docs/experiments/cli/startup/managed-caller-herdr-trial.ts`. It accepts
the Herdr socket path and the invoking pane ID.

To distinguish the initial socket read polling interval from app work, the
harness uses `--connect-phase` in place of the pane ID. It sends read-only
`ping` on a new connection immediately, 5 ms after connect, and 30 ms after
connect. Alternate order over ten triplets. If initial polling is the source,
the delayed sends should have a roughly unchanged total time and a
correspondingly smaller wait measured from the actual write.

## Conditions

Baseline source is the CLI-side check at `07dd0b082`. The comparison uses
the candidate from `f2ff2c54c` to exercise both paths against a common fixture.
The PostgreSQL 19.0 run used a disposable loopback container. The macOS arm64
test machine reported one-minute load 3.76 at slot entry and 3.88 on the first
check after sampling. The SQLite run started at 4.85 and the first check after
sampling read 5.16. The SQLite binary still included fixture-only branch
diagnostics. No real provider or model was started.

## Results

The table uses milliseconds from CLI process launch to exit. Each A/B side
had 20 successful samples returning the same synthetic content. Each A/A
side had eight samples. Ranges cover the two A/A side medians.

| Ledger | Command | A/A p50 range | CLI p50 / p95 | Worker p50 / p95 | CLI / Worker range |
| --- | --- | ---: | ---: | ---: | ---: |
| PostgreSQL 19 | Task wait, existing Result | 21.50–21.71 | 20.99 / 21.75 | 21.39 / 22.28 | 19.94–21.98 / 20.72–22.93 |
| PostgreSQL 19 | Message read, inbox | 17.47–17.67 | 17.21 / 18.07 | 18.09 / 18.83 | 16.56–18.11 / 17.09–18.96 |
| SQLite | Task wait, existing Result | 15.63–15.66 | 17.03 / 20.52 | 18.03 / 22.72 | 15.74–20.90 / 16.33–24.32 |
| SQLite | Message read, inbox | 14.23–14.36 | 15.69 / 19.58 | 15.97 / 19.98 | 14.41–38.16 / 14.55–20.06 |

All matched operations used one Server connection and two RPCs. The Worker
issued three `pane.get` requests for the existing Report and two for the
inbox read. The CLI-side route issued zero `pane.get` requests. It subscribed
and read the full snapshot for each check instead. The timed test counts
targeted reads and Server RPCs. It does not count all background host traffic
or SQL exchanges.

Qualification initially stopped because macOS could no longer retrieve peer
credentials after the Worker closed its reply stream. The comparison then
stopped at a targeted-RPC assertion: the qualified adapter still called
`TerminalHost::pane_at`, which read the whole snapshot. The accepted attempts
pin peer credentials before sending and use the targeted read on the actual
qualified adapter path. A diagnostic run started above the requested load
limit and is excluded.

Originals contain only timings and counts.

| Raw sample file | SHA-256 |
| --- | --- |
| [PostgreSQL 19](managed-caller-read-postgres.tsv) | `36128dc00cd628d0a6f09d26bf980a43db9b31d3a20beb125baf8ce7252e074f` |
| [SQLite](managed-caller-read-sqlite.tsv) | `3a4b9cf610f0d93b1d2afea48eb35a76c636d730d9c425d1d5104d62e1e2b9bb` |

### Live Herdr request slice

Read-only requests against Herdr 0.9.5 in the invoking pane. There were 20 A/B
pairs with matching pane and conversation in each run. Each path sent two
requests. The two runs started at one-minute load 4.45 and 2.90 and ended at
4.00 and 2.83. These timings measure only the Herdr RPCs, excluding startup of
the CLI process, qualification, service-manager inspection and Ledger work.

| Run | A/A p50 range (ms) | Whole session p50 / p95 (ms) | Targeted p50 / p95 (ms) | Whole / targeted bytes |
| --- | ---: | ---: | ---: | ---: |
| Initial | 212.10–212.24 | 211.64 / 220.66 | 110.11 / 110.87 | 20,203 / 1,708 |
| With per-request timing | 105.12–213.66 | 0.59 / 108.36 | 0.18 / 110.22 | 20,203 / 1,708 |

In the second run, targeted `pane.get` was 0.12 / 109.15 ms and
`pane.process_info` was 0.16 / 110.18 ms. On the whole-session side,
`events.subscribe` was 0.10 / 106.99 ms and `session.snapshot` was
0.47 / 101.99 ms. Both paths had sub-millisecond and roughly
100 ms request times. The narrower response reliably reduced bytes.
The time improvement did not repeat, and the timing does not identify
which Herdr activity delayed requests.

| Raw sample file | SHA-256 |
| --- | --- |
| [Initial request slice](managed-caller-herdr.tsv) | `e614f2ec6326c5fbbd9b7ad8e39dbd58152f12800bb99705f64df882d61b1cdb` |
| [Per-request timings](managed-caller-herdr-rpc.tsv) | `9442c9d87e24fba020edc1590bd3abe613c3c28928ece0c4165e0a3417688473` |

### Initial socket read in Herdr 0.9.5

Herdr reads the first request line in nonblocking mode. If bytes have not
arrived on the first read, it sleeps for the 100 ms connection polling
interval before retrying. That wait runs before Herdr parses the method.
It can affect both whole-session and targeted requests on new sockets.
[Herdr 0.9.5 source](https://github.com/herdrdev/herdr/blob/v0.9.5/src/api/server.rs#L738-L781)

The subscription also has a polling interval. Even prompt delivery of
lifecycle notices would not establish current identity for changes that do
not produce a notice. The separate
[pane identity trial](../../herdr/pane-creation-notice-gap.md#results)
observed that gap. A zero-Herdr path needs existing OS foreground and native
live conversation evidence, or a provider signal that changes the binding
when the conversation changes.

### Fixed 107 ms response delay

The same candidate ran on macOS arm64 using PostgreSQL 19.0 in a disposable
loopback container and SQLite in an isolated fixture. One-minute load at the
start of each cohort was 4.14 (PostgreSQL control), 4.15 (PostgreSQL fixed),
2.70 (SQLite control), and 3.60 (SQLite fixed). Each A/B side attempted 20
processes. A/A ran eight pairs per cohort. Times are in milliseconds, with
nearest-rank p95 calculated over successful processes.

| Ledger | Delay per RPC | Command | A/A p50 range | CLI p50 / p95 | Worker p50 / p95 | CLI / Worker refusals |
| --- | ---: | --- | ---: | ---: | ---: | ---: |
| PostgreSQL 19 | 0 ms | Task wait | 31.36–33.08 | 30.34 / 36.95 | 32.33 / 47.71 | 0 / 0 |
| PostgreSQL 19 | 0 ms | Message read | 25.27–26.31 | 25.71 / 30.11 | 26.21 / 39.14 | 0 / 0 |
| PostgreSQL 19 | 107 ms | Task wait | 691.92–710.16 | 696.26 / 711.67 | 375.88 / 383.93 | 0 / 0 |
| PostgreSQL 19 | 107 ms | Message read | 481.31–489.22 | 468.44 / 492.77 | 259.01 / 274.96 | 0 / 1 |
| SQLite | 0 ms | Task wait | 13.68–13.78 | 13.52 / 14.31 | 14.02 / 15.74 | 0 / 0 |
| SQLite | 0 ms | Message read | 12.30–12.43 | 12.21 / 13.53 | 12.73 / 14.40 | 0 / 0 |
| SQLite | 107 ms | Task wait | 696.01–700.18 | 699.47 / 704.65 | 374.98 / 829.31 | 0 / 0 |
| SQLite | 107 ms | Message read | 476.46–477.70 | 477.31 / 482.25 | 259.41 / 263.54 | 0 / 1 |

Task wait with an existing Result checks before and after Prepare and
before releasing the Result. Message read checks before Prepare and
before releasing the inbox. At each check, the CLI path issues
`events.subscribe` followed by `session.snapshot`. The Worker path
issues `pane.get` and `pane.process_info` in parallel. This changes
the serial depths from 6 to 3 and from 4 to 2.
The usual path retains one Server connection and two RPCs. Two fixed-delay
SQLite Task wait samples issued three Server RPCs and five pairs of pane
reads before returning the Result at 829.31 and 836.77 ms. Both fixed-delay
Message read refusals returned exit 8 with empty stdout and a retry-safe
error. The PostgreSQL refusal preceded the first Server RPC. The SQLite
refusal followed one Server RPC. Each timed invocation ran once.

Early cohorts stopped at fixture assertions that treated extra background
foreground reads and a successful production re-preparation as harness
errors. The recorded cohorts count that traffic and retain re-preparation.
The fixed delay models a slow response on every request.

| Raw sample file | SHA-256 |
| --- | --- |
| [PostgreSQL 19](managed-caller-delay-postgres.tsv) | `5147ea943aecee5099192cf297575189b14e754049eb0d9d6991511c85820bbe` |
| [SQLite](managed-caller-delay-sqlite.tsv) | `3b26bf358c5d3e2df343a6c4abbc863bf5ba37be42ec780d554457764c29e07d` |

### Live first-read check

Ten triplets against Herdr 0.9.5 read-only `ping` used a new connection
for each request. Times are in milliseconds.

| Send delay | Connect to reply p50 / p95 | Write to reply p50 / p95 |
| ---: | ---: | ---: |
| 0 ms | 107.43 / 110.49 | 106.78 / 110.12 |
| 5 ms | 107.47 / 110.47 | 100.96 / 103.88 |
| 30 ms | 105.64 / 110.47 | 73.61 / 79.13 |

Connect-to-reply stayed near the 100 ms interval. The wait after the write
decreased as the write moved later, supporting first-read polling as the
source of the sampled slow responses.

[Raw ping samples](managed-caller-herdr-initial-read.tsv) SHA-256
`aa39a00f3158f6308ceee7c8022d569e35fed8141838dbd6af4859e3de4e8b71`.

## Decision

Declined on 2026-12-24. Keep the existing caller checks. The Herdr client
change in `631c14bbe` sends the first request immediately after connecting.
The project lead compared the prior and candidate builds against live Herdr
0.9.5, alternating 60 samples per build per command. The five commands
were Member show, Task list, Task read, Message list, and Pane list.
Per-command p95 ranged from 129–243 ms before the change and 18–40 ms
after it. Across the five commands, samples at or above 100 ms fell
from 107/300 to 0/300. The change preserved the checks themselves.
Those figures are from the lead's separate live comparison. The
PostgreSQL 19 control above measures the two other command forms:
unchanged Task wait at 30.34/36.95 ms and Message read at 25.71/30.11 ms
(p50/p95) when Herdr replies without an injected delay.

The environment-ID option is also declined. In a disposable Codex 0.180.0
TUI, a fresh tool shell after `/clear` reported the new thread B.
A tool shell started on A remained alive and subsequently launched a child
that still inherited A. This establishes that the variable can identify
a previous conversation after a live switch. Authorization of that child
was outside the probe. [Provider identity trial](../../../research/codex-managed-exit-clear.md#tool-shells-spanning-a-conversation-change)

## Revisit conditions

Reopen if matched live runs show serial Herdr requests again account for a
material share of command latency. Start with the read-only commands above,
measure per-request and end-to-end time, and use the 100 ms p95 line to
identify cases worth pursuing.
