# Cross-machine Formation delivery latency

Preregistration, 2026-12-12. The fixture manifest and analysis rules
were recorded before the first warm-up. Use
the [experiment protocol](../README.md) and
[single-host timing procedure](single-host-acceptance-timings.md) for
recording commands, outcomes, and evidence.

## Question and conditions

Measure how much of the time from a coordinator's Assignment command to
a Member's persisted `turn_started` Receipt is spent in the server,
network, Worker observation, and native agent handoff. Measure Report
and close command latency separately. Compare PostgreSQL 19 with
SQLite on the same VM. The hypothesis is that the native handoff and
agent turn account for more of the user-visible delay than storage.

Run the CLI from the Linux coordinator's seated Member context. Deliver
through the test VM to Codex on a macOS Worker or Claude Code on a Linux
Worker. Treat the two routes as separate series. Use already initialized,
idle agent sessions for the main series. Treat cold starts as a separate
series if they can be observed under matching conditions. An initialized
agent's input-to-hook interval measures the start of a turn, rather than
process startup. Keep one Delivery in flight across all trials.

Use one isolated server configuration on the VM with a disposable
Ledger for each backend. Hold server build, listener, TLS verification,
worker binary revisions, credentials policy, and resource limits fixed.
Start each timed pair at matched Ledger age and comparable event counts.
Record connection state and warm up after any deliberate server restart.
The initial collection window was 06:00–07:00 JST on December 12,
2026. It ended before provider login was complete, and no samples were
collected. The replacement collection window is 12:00–13:00 JST on
December 12, 2026, with a hard stop at 13:00. Note competing load at the
start and end of each block. The
isolated TLS listener uses port 8443; the existing service remains live.
Both conditions use Azami revision
`6f3a6b49ba8d9b43fe8d27ab79057aaabe1c56d1`. PostgreSQL uses a
disposable database on the database host with verified TLS and SCRAM.
SQLite uses a disposable file on the VM's local disk. This comparison
includes PostgreSQL's separate database network hop and describes these
deployments; report a storage-only estimate only when direct measurement
supports that separation. If the server moves to a different host,
report the configuration as a separate deployment observation.

## Fixture and entry points

Use the [acceptance fixture](single-host-acceptance.md) with disposable
Run IDs, separate Worker sockets and terminal sessions, and the existing
agent routes. The fixed Assignment asks the Member to return
`LATENCY-FIXTURE-ONE`. Use a fresh command ID for each operation; the
fixture command wrapper sets the seated pane context on its own host.

```sh
fixture_member "$coordinator_pane" --json assign --run "$run_id" \
  --as-member "$coordinator_member" --member "$assignee_member" \
  --summary 'Reply with the fixture result LATENCY-FIXTURE-ONE.' \
  --acceptance 'The assignee reports LATENCY-FIXTURE-ONE.' \
  --command-id "$assign_command_id"
printf '%s\n' 'LATENCY-FIXTURE-ONE' |
  fixture_member "$assignee_pane" --json report --run "$run_id" \
    --as-member "$assignee_member" --assignment "$assignment_id" \
    --kind result --command-id "$report_command_id"
fixture_member "$coordinator_pane" --json assign reports "$assignment_id" \
  --run "$run_id" --as-member "$coordinator_member"
fixture_member "$coordinator_pane" --json assign close "$assignment_id" \
  --run "$run_id" --as-member "$coordinator_member" \
  --command-id "$close_command_id"
```

Submit the Report after the expected agent response and matching Receipt
are observed. Read the saved Report before close. The measured Report
and close times start at invocation, excluding fixture orchestration
waits. Keep the agent response time separate from the transport intervals.

Fill in before measuring:

| Condition | Required record |
| --- | --- |
| Versions | Shared source revision, measurement patch or tracing plan, binary SHA-256 per platform, toolchain, build profile, and versions of Herdr, agents, PostgreSQL and SQLite |
| Environment | CPU and OS for each host, VM and DB limits, journaling and durability settings, route and TLS settings, session state, current load, and background workload |
| Inputs | Fixture and harness digests, exact installed entry point and arguments, response check, and any fixture details that affect delivery |
| Evidence | Correlation alias scheme, clock bound if using cross-host time, and durable store for raw samples and failure records |

## Preflight, 2026-12-12

The macOS rehearsal host reported arm64, 18 logical CPUs, 64 GiB RAM,
Herdr 0.9.5, and Codex CLI 0.177.1. The prior isolated fixture has a
debug build from `9233f6dc`. Revalidate the agents and use the binaries
pinned in the final manifest for the measured series.

A scratch CLI timer executed substitute commands on macOS. It passed
standard input through, kept stdout and stderr separately, preserved an
exit 5, reported the timer's timeout separately as exit 124, and rejected
an existing output directory. It stores monotonic timestamps and UTC
brackets for each command in a private sample directory. Its digest is
`1a0077e75230aa9a40c90be1c6a85a5230690a8a8aa8591c3ac7d13774ac895e`.
The rehearsal did not contact the VM or record a Delivery sample.

The replacement fixture uses identical Git tree
`4f76101ae4f411cb62136ba8cce228b51046139d` on both agent hosts.
The Formation file with the coordinator and two Members has SHA-256
`0e1fc3f74d6a7fb49f708532560110e03f89ba6be45`. The macOS arm64
release-profile CLI and Worker candidate has SHA-256
`c3f8489b2c9f4f3923f012d05ecf44fb487a3e201ac21c9ba943691bd6454244`.
The Linux x86-64 release-profile CLI and Worker candidate has SHA-256
`34cbb1e0669a782f506d265c5e10766541c26296081ae46f3a96edfddedf5e4a`.
Both CLI binaries passed a local version check. All three fixture
agents reached interactive readiness before the rescheduled window.

The trial runner measures the standard CLI commands on the host where
each is invoked. It captures the output and exit status independently of
its orchestration. It checks for the target Receipt using the
coordinator's CLI at one-second intervals between completed observations
and records the monotonic request starts and completions. Transcript
cursors restrict input and response checks to records added after each
trial starts. A local rehearsal verified transcript parsing with
substitute input and confirmed the runner refuses to start outside
the approved window. The operator reported successful readiness on PostgreSQL at
11:39:47.882 JST, SQLite at 11:39:50.185, and PostgreSQL again at
11:39:52.149. The two reported switch durations were 2.15 s and 1.87 s.
After the restart, a disposable Operator credential authenticated on
the isolated PostgreSQL listener, and the macOS client again verified
TLS 1.3. The isolated provider sessions were ready before collection.
Cross-host clock calibration remains unmeasured, so the primary
cross-host interval will remain unavailable unless calibration is
completed; local CLI intervals and observations will be retained.

The VM fixture uses the same image for the two database conditions. The
image digest starts with `sha256:d67f30e8`; the source archive SHA-256
starts with `0ba854ac`. Capture the complete digests before collection.
The process uses host networking and an independent loopback health
listener. Both backends use the same resource policy and isolated TLS
listener. The existing service uses published ports on a container
bridge, so times from this fixture describe the host-network deployment.
SQLite uses the VM's local ext4 disk. The host connecting to PostgreSQL
still incurs the separate database network hop. The server operator
reported PostgreSQL readiness at 05:14:23 JST and TCP connections from
both agent hosts shortly afterward. A separate preflight on each host
verified the certificate hostname and chain and negotiated TLS 1.3 on
the isolated port. These checks were outside the timed series.
Use one disposable Operator token for the two isolated backends.
Enroll each Worker separately in each Ledger, with separate protected
credential directories. Use only one Worker per host at a time so the
same isolated Herdr and Receipt sockets serve both conditions. During
preflight, a substitute executable verified that the command wrapper
rejects origins outside HTTPS port 8443. The Operator token enters the
wrapper through stdin and is kept out of files and command arguments.
Pairing and revocation read the stream directly. For Run commands, the
wrapper supplies the token only to the CLI child process. Trial archives
exclude credential material.

The trial agents start with fixture-local `HOME` and XDG directories.
Set `DISABLE_AUTOUPDATER=1` in the Claude Code process environment and
`check_for_update_on_startup = false` in the isolated Codex config.
Resolve the normal Claude Code executable before starting the fixture,
confirm the link still resolves to the normal installation after launch,
and repeat the check before fixture teardown. Stop cleanup and preserve
the fixture if the normal installation resolves into a fixture directory.

## Measurement boundaries

Correlate each operation by Run, Assignment, Delivery, and command ID.
Use monotonic time for intervals within one process. For intervals between
processes on the same host, verify that the capture uses a common
monotonic clock. For a cross-host edge, publish only a bounded interval
when a measured clock offset bracket can support it. Include probe
round-trip time and drift in the bound. If the bound exceeds the observed
gap, report the edge as unresolved. Keep TLS round-trip probes separate
from per-Delivery timing.

| Segment | Evidence and interpretation |
| --- | --- |
| Coordinator invokes assign through CLI exit | External monotonic timer around the normal command. Includes client startup, TLS and RPC, server work, and response handling. |
| Assign, Report and close RPCs | Server handler entry, persistence start, transaction commit return, and response completion on one server clock. Record each bound independently. |
| Committed Assignment through Worker offer | Server post-commit, dispatch, and Worker offer decode. Keep reservation, stream dispatch, and arrival separate. |
| Offer through native input | Worker-side observation span(s), including Herdr snapshot calls and retry waits, input-admission RPC, and native adapter call and return. Do not count an adapter enqueue or write as proof that the agent read the input. |
| Native input through hook and stored Receipt | Verify one matching agent transcript input. Correlate hook observation, Worker Receipt forwarding, server receipt handling, and durable commit. Keep the `received` and `turn_started` stages separate when both exist. |
| Agent becomes ready | If sampled separately, use the process launch and ready boundaries on the agent host. Do not attribute the main warm series to startup. |

Existing Ledger rows can correlate the reservation, input admission, and
Receipt. Their `occurred_at` fields are Event timestamps, so they cannot
stand in for dispatch, arrival, or commit return. The pinned image has no
per-operation commit-return timestamps. For this collection, the first
successful command response or a read that first confirms the persisted
row is an upper bound on persistence, with the command and observation
path included. Run reads used for confirmation outside the measured
command interval and record their cadence where applicable. Keep the
Ledger's millisecond Event timestamps and the container log's
RFC3339Nano timestamps as separate sources. The log format's precision
does not resolve host clock offsets. Record unavailable internal
boundaries as unmeasured. A follow-up instrumented build would require
its own overhead comparison and cohort.

### Ledger export for fixed-build runs

After a sampling block, export only that block's disposable Run using a
read-only transaction. Bind `RUN_ID` as a query parameter using the
backend's client. Use the same columns and sequence order on both
backends:

```sql
SELECT sequence, event_id, assignment_id, command_id, causation_id,
       event_type, schema_version, occurred_at, source_at
FROM azami_ledger_events
WHERE run_id = :RUN_ID
ORDER BY sequence;
```

Export the Delivery ID, stage, and source from receipt records
separately. For `delivery_receipt_recorded`, those are the JSON fields
under the key of the same name in the `transition` column. Extract only
those three fields and the event ID. Do not collect payloads, report
bodies, or hook evidence containing session details. Join by opaque
aliases before publication. Keep sequence order and preserve all retry
and deferral events. If only Ledger and CLI times are available, report
reservation to Receipt handling on the server clock and CLI durations
separately. Record commit-return timing as unmeasured.

## Sampling and interpretation

1. Run two warm-ups per backend and route, outside measured cohorts.
2. Collect 20 same-backend A/A pairs per route and backend. Keep both
   samples in each pair under the same fixture conditions. Record the
   maximum absolute paired difference and the observed range.
3. For each route, collect 20 PostgreSQL/SQLite pairs after A/A. Use
   four paired blocks with five samples per route per backend in each
   block. Alternate PostgreSQL-first and SQLite-first blocks. Match each
   pair by route and position inside the block. Run one sample at a time.
   Record the realized order and keep readiness and warm-up probes after
   a server switch outside the timed cohorts.
4. Stop after 60 minutes of collection, loss of isolation, route change,
   or an unexplained output difference. Retain attempted and eligible
   counts, durations, and reasons for excluded outcomes. If matching
   warm conditions or adequate A/A coverage cannot be reached, retain
   the completed cohort and mark the comparison inconclusive.

The primary measure is assign invocation to durable `turn_started`
Receipt when the cross-host bound supports it. Use server RPC entry to
Receipt commit as the server-clock corroboration. Tabulate stage ranges,
p50, and p95 with at least 20 eligible samples per condition. Use
nearest-rank percentiles and leave p99 unmeasured. Treat these tail
estimates as descriptive.

Check matching CLI results and exit codes, one admitted and observed
input, one `turn_started` Receipt, one stored Report, and one successful
close. Normalize generated IDs and timestamps while preserving their
relationships and event order. Keep deferrals, timeouts, retries,
unconfirmed commands, and missing timestamps visible in the results.
Compare the paired difference to A/A variation and clock uncertainty
before attributing it to a backend or recommending a release change.
Report expected user-visible improvement separately from a reduction in
a stage that overlaps other work. Use the native delivery budgets in the
[measurement tasks](../../../openspec/changes/measure-formation-workflow/tasks.md#2-measure-native-delivery)
only for the matching boundaries.

## Exclusion log

A neighboring project pushed its deployment branch from 11:33:08 to
11:33:17 JST on December 12, 2026. Its hosted deployment workflow ran
from 11:33:25 to 11:38:37 and completed successfully. Its post-deployment
smoke checks ran from 11:39:17 to 11:39:38. All three intervals ended
before the 12:00–13:00 collection window. The project scheduled no
checks on the shared Linux host during that window. This deployment
therefore does not exclude any trial in the collection window.

## Results

Pending fixture confirmation and live collection.
