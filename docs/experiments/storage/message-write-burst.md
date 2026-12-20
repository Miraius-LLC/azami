+++
[[trials]]
date = "2026-12-20"
topic = "storage"
trial_kind = "diagnosis"
title = "Attribute concurrent Message write deadlines"
status = "On hold"
reason = "The quiet baseline completed 81 sends and isolated writer queue growth. The proposed reduction in Prepare work is untested."
revisit_when = "Repeat the seated PostgreSQL burst with a larger Team history and require paired reductions in writer hold and 14-send p95 beyond A/A spread, with equivalent authorization and durable outcomes."
anchor = "concurrent-message-write-deadlines"

[[trials]]
date = "2026-12-20"
topic = "storage"
trial_kind = "diagnosis"
title = "Compare four seated sends to one or four peer Teams"
status = "Stopped"
reason = "The second FIFO slot did not open within 600 seconds of the first acquisition. Both tickets were released before any workload ran."
revisit_when = "Acquire both FIFO slots within the registered limit and compare 12 four-send waves per route distribution on PostgreSQL 19, matching CLI outcomes and writer wait to durable Message Events."
anchor = "follow-up-on-four-team-sends"

[[trials]]
date = "2026-12-20"
topic = "storage"
trial_kind = "diagnosis"
title = "Resume the four-peer Message comparison"
status = "On hold"
reason = "The resumed comparison recorded all 96 Messages. A heavier tail appeared across four peer Teams, but the fixture did not reproduce the reported unknown outcome."
revisit_when = "Use retained live Server and PostgreSQL timing to identify the incident phase, or repeat the paired four-send fixture with a documented production-like Team history and the same durable-outcome checks."
anchor = "resumed-four-team-measurement"
+++

# Concurrent Message write deadlines

## Preregistration

Use the unchanged CLI, Worker and Server at `7969851f`. Run the existing
shared-entry two-seat fixture with a disposable loopback PostgreSQL 19
cluster and a synthetic, constant Message. Compare waves of 1, 4, 8 and
14 CLI processes from the same sender to the same recipient. The entry
point is `azami --lang en --json message write member --member reviewer
--team run:entry-compat` with `Synthetic Message for the reader` on stdin,
without a final newline (SHA-256
`1c18bada83f246904ee78bb5d64695afecbf8a4313605f21a437ac9606c94031`).
Correlate each send with the Command ID that Prepare allocates. Use fresh Team and
database state per wave to avoid quotas and order-dependent history
growth. Keep the 10-second non-replayable unary deadline and PostgreSQL
durability settings.

Discard one labeled single-send warm-up and take three waves per width,
rotating the order across rounds. Repeat the exact baseline fixture to
show its spread. Record every exit and compare it with committed Message
Events. Preserve both output streams before inspecting or retrying any
failure. Report end-to-end p50, p95, p99 and range, and treat tails as
descriptive. Separate pre-RPC startup and local seat observation, Prepare,
Execute and any automatic lookup. Use PostgreSQL statement and lock logs
for advisory lock wait, time spent inside the transaction, and COMMIT.
Keep unresolved timing or correlation explicit. Stop rather than use a
shared production Ledger or claim a quiet result from a busy host.
The baseline covers three waves per width, for 3, 12, 24 and 42 CLI
invocations respectively. Retain all attempted waves and their exit
statuses. Count an invocation as one sample and keep the members of each
wave together when describing variation. No candidate or adoption
threshold is registered for this diagnosis.

After the baseline, start two separate lock controls with a fixture-owned
transaction already holding the PostgreSQL writer lock. Hold it for
4.5 seconds before a single send and 10.75 seconds before a 14-send wave.
These controls test the effect of a known wait and cannot attribute the
reported production delay. Capture terminal diagnostics independently by
delaying Execute and Prepare in the fixture proxy under a 750 ms client
deadline. Label the controls and diagnostics separately. Propose a change
only for a stage supported by the observed path and timing. There is no
candidate behavior change or A/B timing claim in this record.

The CLI deadline spans local binding, Prepare, proof recheck and Execute
(`apps/azami/src/formation_entry.rs:166`). In storage, measure Prepare
(`packages/storage/src/ledger/messages.rs:665`) and the body write
(`packages/storage/src/ledger/messages.rs:806`) against the transaction
writer lock (`packages/storage/src/postgres.rs:494`). For terminal
diagnostics inspect `apps/cli/src/failure.rs:2113` and the Message lookup
entry in `apps/azami/src/team_messages.rs:33`.

## Conditions

Baseline revision `7969851f60de3303ba724e5c89dbdb04a3132e6f`. The
working tree had a test-only fixture patch. Server, Worker and CLI
behavior came from that baseline. The Linux x86-64 KVM development VM
exposed 32 logical CPUs on an AMD Ryzen 9 9955HX host model and used ext4
storage. Rust and Cargo were 1.100.1. The binaries used the unoptimized
test profile with debuginfo and incremental compilation disabled.
PostgreSQL 19.0 ran on loopback in a fresh, fixture-owned cluster.

On 2026-12-20 the quiet cohort used the shared FIFO across setup,
one excluded warm-up, 12 baseline waves, two lock controls and the
diagnostics. The FIFO showed only the measurement wrapper at cohort
entry and at all 32 per-wave checks. Baseline one-minute load was
13.94–14.37, following prior activity on the VM. There was no other
heavy FIFO job during the cohort. The fixture did not pin its processes and
other guest or hypervisor activity was not independently isolated.
Each wave started a fresh Server, Worker and database before launching
the measured CLI processes, so the samples include fresh CLI processes
and a warmed Server and Worker. PostgreSQL logged statement durations
with parameter logging disabled. The fixture proxy timed HTTP response
headers. The local Herdr endpoint used fixture snapshots.

Baseline CLI SHA-256
`26a21541e4e96c7774ad665515c13c67c2158f5a44c87cfd4c384e0fda0673b8`.
Fixture SHA-256
`59ef772318cf36c8355ba33f5a4f53c24109577629b201a5646a6936d2a6e827`.

The separate terminal diagnostic smoke ran with another heavy queue job
active and one-minute load from 17.87 at setup to 18.12 at the specimen
start. It used deliberate proxy delays and collected exit status and
stderr only for analysis. It contributes no latency samples.
The initial fixture build failed because it used a helper from an
undeclared dependency. The fixture switched to the existing Tokio
dependency and rebuilt before any samples ran.

## Results

### Quiet baseline

All 81 sampled sends exited 0. The fixture found one matching durable
Message Event for every Command ID, with no duplicates or extra Message
Events. Each width had three waves. Values below are milliseconds,
rounded to one decimal. Percentiles use the nearest rank and describe
these samples. The warm-up completed in 122.4 ms and is excluded.

| Simultaneous sends | Success | Total min–max | Total p50 | Total p95 | Total p99 | Per-wave p50 range |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 3/3 | 98.5–120.9 | 100.6 | 120.9 | 120.9 | 98.5–120.9 |
| 4 | 12/12 | 138.7–217.8 | 174.4 | 217.8 | 217.8 | 155.1–181.2 |
| 8 | 24/24 | 184.6–451.6 | 304.6 | 430.2 | 451.6 | 237.5–357.5 |
| 14 | 42/42 | 224.9–732.5 | 419.4 | 699.6 | 732.5 | 358.1–590.7 |

| Simultaneous sends | Before Prepare p50 | Prepare p50 | Execute p50 | PostgreSQL advisory acquisition p50 / p95 / p99 | Hold through COMMIT p50 | COMMIT statement p50 |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 20.6 | 13.1 | 20.6 | 0.015 / 0.026 / 0.026 | 11 | 1.75 |
| 4 | 25.9 | 33.9 | 67.0 | 29.5 / 54.4 / 55.1 | 16 | 2.09 |
| 8 | 25.8 | 73.5 | 152.3 | 100.2 / 186.2 / 191.1 | 19 | 2.44 |
| 14 | 31.9 | 99.4 | 242.7 | 113.8 / 307.5 / 341.3 | 16 | 2.21 |

The SQL columns have 6, 24, 48 and 84 samples respectively, two writer
transactions per recorded Message. Advisory acquisition includes the
database statement overhead. Hold times use PostgreSQL log timestamps
from lock acquisition to completed COMMIT and include COMMIT time.
Prepare and Execute are RPC intervals through the proxy's first response
header. These columns overlap the SQL intervals, and the quantiles are
calculated independently. SQL statement durations are grouped by wave
and backend transaction. Individual SQL transactions are not joined to
CLI Command IDs.

For one send, the p50 from launch to the first Herdr snapshot request
was 18.5 ms and the p50 from there to Prepare was 2.1 ms. A further
local observation and request setup between Prepare and Execute took
2.7 ms p50. The CLI read the saved Worker credential and contacted the
Server directly. The resident Worker did not relay the Message RPCs.
Process launch, config parsing and the credential read were not
timed separately. The first Execute response header to process exit
took 44.4 ms p50, including the proxy's response forwarding, CLI output
and shutdown. No automatic lookup ran in the successful baseline.
At 14 sends the matching median after Execute was 44.7 ms. This fixture
cannot identify the corresponding live Herdr or network timings.

### Writer lock controls

The first two control attempts produced CLI observations but failed the
fixture assertion before verifying durable state. The fixture had closed
the holder's stdout after reading the readiness marker. Both attempts
are retained and excluded from the control table. A fixture-only rebuild
kept the pipe open and drained it through holder exit. The repeat used
the same product revision, with one wave per setting. One-minute load
at the two starts was 9.19 and 8.93, and every queue check showed only
the measurement wrapper.

| Existing hold | CLI results | Total elapsed | RPCs observed | Durable Messages |
| ---: | --- | --- | --- | ---: |
| 4.5 s | 1 success | 4.774 s | 1 Prepare, 1 Execute | 1 |
| 10.75 s | 14 `client_deadline_exceeded` | 10.029–10.073 s, p50 10.034 s, p95/p99 10.073 s | 14 Prepare, 0 Execute | 0 |

The single send spent 4.680 s in Prepare, including 4.483 s acquiring
the writer lock. The long control exhausted the 10-second CLI budget
before any Prepare response. The PostgreSQL log shows outstanding
acquisitions completing after the holder released the lock, after the
CLI processes had exited. The artificial hold establishes that one
writer can produce 4–5 seconds for a single send and a burst of
deadlines. The unforced baseline did not reproduce either incident
symptom. The production hold duration, holder and location of individual
production failures remain unverified. No production workload was run.

### Terminal diagnostics

Each row is a real seated CLI invocation. Line numbers refer to stderr.
The proxy delayed one RPC by 900 ms and the CLI budget was 750 ms.

| Paused RPC | Stderr line 1 and exit | Line 2 | Line 3 | Command ID |
| --- | --- | --- | --- | --- |
| Execute before a reply | `client_outcome_unknown`, 9 | `retry_safe: false` | `next: azami message write --team='run:entry-compat' -c 'message-write-<64 hex digits>' </dev/null` | Only on line 3, in the lookup command |
| Prepare before a reply | `client_deadline_exceeded`, 7 | `retry_safe: false` | `next: azami message write --help` | No Command ID in stderr |

The first invocation received a Command ID from Prepare and then entered
Execute. The second exhausted its deadline before receiving the Prepare
response, so the CLI could not name the Command ID and did not send the
body in Execute. The recovery command from the first invocation uses the
existing lookup-only mode. Supplying that ID to lookup does not resubmit
the body.

The restricted stderr original is `diagnostics.log`, SHA-256
`73f6df8d272350f252c707a3023b0f24456d5ff5c0c21b0c2822a1af98bcc17f`.
The quiet cohort emitted the same two diagnostic shapes, SHA-256
`cc75c4eebce08da4ada9ee1ae3d62d3dc537b05c25a870632a25792e4c851cad`.

### Originals and cleanup

Originals include the wave stdout and stderr, PostgreSQL statement and
lock logs, queue observations, fixture patch and rerun patch, and the
failed and successful build logs. The restricted `evidence.sha256`
manifest SHA-256 is
`92718cf270c24d55926701d14cfa0c127401314eff3de3a3f6b26eefdb3e53c8`.
The quiet baseline `summary.json` SHA-256 is
`f41afeb2f9a96779c77bb23deb7495c5263007d189db07076af31119e8778572`.
The repeat control `summary.json` SHA-256 is
`0066ffce47baaea446fd1175d6f65e0b6e0c8a2405b538c820b6430f6a0c77a6`.
Authorized readers can ask the project maintainers for the original
artifacts by record link and manifest checksum. Reusing the measurement
proxy, lock holder and summarizer requires those restricted artifacts.

The fixture closed its Server and Worker processes. The runner verified
PostgreSQL had stopped, copied and hashed the raw PostgreSQL log, removed
each disposable cluster and confirmed its absence. The FIFO slots were
released. The fixture source, binaries and raw logs were retained.

## Decision

**On hold.** Prioritize writer queue time for the burst. At 14 concurrent
sends the advisory acquisition p95 was 307.5 ms, compared with 0.026 ms
for a single send, while the per-transaction hold p50 moved from 11 ms
to 16 ms. A candidate is to reuse the selected Team's already replayed
projection and source history from placement discovery for a direct
Message reservation inside the same Prepare transaction. Discovery
already reads and replays that history
(`packages/storage/src/ledger/member_entry.rs:263`), then Prepare calls
`load_team` again (`packages/storage/src/ledger/messages.rs:726`).
Reuse would remove one history read and replay every time a direct
Message enters the writer queue. Keep the credential and seat checks,
the reservation and the recipient checks under their existing writer
fences. There is no measured speedup or candidate commit.

For the terminal diagnostic, surface the known Command ID immediately
after the failure code on the first stderr line for an unknown fresh
Message outcome. Keep the existing lookup command as the next action
and preserve the JSON contract. Use the Command ID already returned by
Prepare. This preserves a lookup key for logs that retain the first
line and enough characters for the ID. A dropped Prepare reply has no
client-known lookup key, so it still receives the current deadline and
help guidance.

The timing is machine- and fixture-dependent. The shared PostgreSQL
writer and the single CLI deadline follow the code path on other
machines using this version. The analogue to the incident is a
mechanism confirmed by the controls, with production attribution
pending.

## Revisit conditions

Repeat the same seated CLI entry point and widths with a documented
larger Team history on disposable PostgreSQL 19 to amplify the proposed
replay reduction. Measure matched A/A and then paired A/B in alternating
order. Compare writer hold and acquisition p95 and end-to-end p95 for
14 concurrent sends, and include the single send as a control. Reopen
if the reduction in writer hold and burst latency exceeds the paired
A/A spread while successful Command IDs still correspond one-to-one
with durable Events and the proof, recipient and failure contracts
remain equivalent. Use existing time-correlated production Server and
PostgreSQL logs to identify the historical blocker if they become
available.

## Follow-up on four-team sends

### Preregistration

A user reported that four simultaneous seated sends on 2026-12-20 at
about 13:28 JST went to four different Teams with bodies of approximately
1.2 KB and returned two successes and two unknown outcomes. At least
one recipient received
a Message whose sender saw an unknown outcome. Sequential sends roughly
10 seconds later succeeded. The retained first line contained the
unknown-outcome code and the instruction to look up the result. The
Command ID was missing from that line, so the sender could not perform
the lookup. This incident report is separate from the fixture results.

Use the same baseline product revision, disposable PostgreSQL 19,
default deadline and fresh database per wave. Acquire both shared FIFO
slots, start only when both are held, and release both on every exit.
Use a fixture-owned loopback cluster inside a private Linux network
namespace, independent of the shared database lease broker. Record
host load at start and finish because off-queue work can still run.
Launch four real CLI processes from the same
coordinator seat. All test Teams have the same Operator. Each fresh
database includes four destination Teams, each with its own coordinator
Member. The recipient seats intentionally share the fixture's reviewer
pane. The CLI entry is
`azami --lang en --json message write run:burst-peer-N --team run:entry-compat`.
Each invocation writes 1,200 ASCII `x` bytes with no newline (SHA-256
`802df553d545f05a32ffd87575566a89f9c2b2071478d86e71af2e52ac476dbb`).

Run one warm-up wave for each route distribution, then 12 paired
rounds in alternating order. Each pair compares four messages to the
same peer Team with four messages to four different peer Teams. Both
arms use the same cross-Team addressing path. There are 48 measured
invocations per arm, grouped in 12 waves each. Preserve failures and
verify successful receipt destinations and each known Command ID
against durable Message Events. Compare exit codes, matched durable
results and CLI and PostgreSQL wait percentiles. Treat the 12 waves
per arm as the repeat count. An absence of timeouts in this fixture
does not rule out the reported outcome under the production workload.

### Conditions and admission preflight

A lightweight interruption check acquired two consecutive tickets
outside the container. The payload ran only after both slots were
active. Sending SIGTERM to the supervisor stopped the payload and
reaped both wrappers. The first measurement setup then failed before
PostgreSQL initialization because the queue status command rejected
the user namespace's root ownership mapping. Both wrappers released
their slots. For the retry the host supervisor records queue status
and the container verifies both slot keeper processes. The setup
failure contributes no product outcomes or timing samples.

### Results

The retry acquired the first FIFO slot after 117 seconds. The second
ticket remained at the head of the queue while another project used
the other slot. At 600 seconds after the first acquisition, the
supervisor released the first slot and canceled the waiting ticket.
The coordinator exited 75 and reaped both wrappers. Zero warm-ups and
zero measured waves ran. No measurement start or end load, CLI latency,
writer wait, durable outcomes, or machine dependence was measured.

The restricted `four-peer-stopped.sha256` manifest SHA-256 is
`046741cfa542352a44789ceffaf71e9cfaa48ad2a2bf00e95ae07fe7d877b6db`.
It covers the setup attempt, the interruption check and the FIFO
timeout evidence. The original restricted files are available by
record link and manifest checksum from the project maintainers.

### Decision and revisit conditions

**Stopped.** The agreed admission limit ended the attempt before
sampling. Reopen with both FIFO slots available within the 600-second
limit. Keep the same baseline build, 1,200-byte body, verified sender
and paired 12-wave schedule. Compare the frequency of unknown and
deadline outcomes, including known IDs matched to durable history,
and compare CLI and writer wait percentiles between the two arms.
The reported first-line truncation still directly supports placing
the known Command ID on the first stderr line.

## Resumed four-team measurement

### Conditions

The coordinator cleared the database broker hold on 2026-12-20. The
retry reused the preregistered fixture-owned PostgreSQL 19.0 instance
design inside its own Linux network namespace on the same KVM development
VM. It acquired the first FIFO slot after 381 seconds and the second
53 seconds later. The host queue showed both slots held by the trial
before the workload started. The two wrappers exited 0, and the runner
verified that the disposable cluster stopped and was removed. No other
FIFO workload ran during the trial. The VM was still available to
off-queue work.

The 1-, 5- and 15-minute host load averages were 22.32, 24.88 and 21.59
at runner start (14:49:27 JST), and 18.24, 23.53 and 21.26 at measurement
end (14:50:02 JST). One-minute load at the start of the measured waves
ranged from 17.83 to 21.58. The CLI, Server and Worker retained baseline
revision `7969851f`. The CLI digest matches the baseline above. The
follow-up fixture SHA-256 is
`00d68c2bb7cf642bd326630a476a342314b77bee2b4b1f360507e54befe4c803`.
The four destination Teams had distinct coordinator Member IDs and
shared a single synthetic recipient pane. Neither production history
nor separate recipient hosts were represented.

### Results

Both warm-up waves succeeded and are excluded. All 24 measured waves
completed. Each of the 96 CLI receipts identified the intended Team
and matched one durable Message Event. There were no duplicate IDs,
extra Message Events, deadline failures, or unknown outcomes.

| Four simultaneous sends | Success | CLI min–max | CLI p50 / p95 / p99 | Advisory acquisition p50 / p95 / p99 |
| --- | ---: | ---: | ---: | ---: |
| One peer Team, 12 waves | 48/48 | 110.2–364.4 ms | 233.1 / 342.8 / 364.4 ms | 36.1 / 102.1 / 126.0 ms |
| Four peer Teams, 12 waves | 48/48 | 150.9–572.4 ms | 266.8 / 522.5 / 572.4 ms | 46.2 / 169.8 / 337.1 ms |

The advisory times cover 96 writer transactions per arm. Percentiles
are descriptive and use nearest rank. Per-wave CLI medians ranged from
166.0 to 309.7 ms in the one-peer arm and from 195.5 to 498.2 ms in the
four-peer arm. Eight of 12 pairs had a higher median with four peers.
The paired difference (four peers minus one) had a median of +35.0 ms
and a range of −59.9 to +279.6 ms. The four-peer arm included a 290.8 ms
COMMIT in round 9. These data do not establish that spreading the
destinations caused the tail or identify the cause of the COMMIT delay.
No baseline-versus-patch comparison ran.

The restricted `four-peer-resumed.sha256` manifest SHA-256 is
`506c7fd021fdb90086f7f9de78853e7269cc458386f052d662feee8b5e160269`.
It covers the queue records, CLI outputs, raw PostgreSQL log and
measurement scripts. The `summary.json` SHA-256 is
`03349b7bdd8fca6ed15ac68c3f852a6cf24c83a564270d66727d27878ffa03a1`.
Authorized readers can request the originals from the project
maintainers by record link and manifest checksum.

### Decision and revisit conditions

**On hold.** The four-peer route completed at this sample size and
fixture load. The reported unknown outcome remains unreproduced.
Timing and the observed tail depend on the measured environment.
The user's first-line-only incident supports the existing proposal
to place a known Command ID immediately after the first-line error
code. There is no measured effect or adoption decision for a product
change. Reopen with timestamped live Server and PostgreSQL evidence,
or repeat the 12 paired four-send waves on disposable PostgreSQL 19
with a documented production-like Team history. Match every CLI
outcome to the durable ledger where its ID is available and compare
the Prepare, Execute and writer wait tails against ordinary pair
variation.
