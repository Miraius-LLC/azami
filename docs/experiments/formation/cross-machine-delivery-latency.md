+++
[[trials]]
date = "2026-12-12"
topic = "formation"
trial_kind = "latency"
title = "Timer and backend readiness preflight"
status = "On hold"
reason = "The timer and listener were usable for the measurement; these switch observations cannot establish a latency improvement."
anchor = "trial-timer-readiness"
revisit_when = "For a switch-latency decision, preregister a readiness budget, use the same VM/listener and disposable Ledgers, and compare repeated stop-to-readiness samples against same-backend A/A while verifying Worker reconnect and saved outcomes."

[[trials]]
date = "2026-12-12"
topic = "formation"
trial_kind = "latency"
title = "Codex PostgreSQL warm-up with default Worker credentials"
status = "Stopped"
reason = "The warm-up used the default Worker credential directory and failed authentication before samples entered the timed cohort."
anchor = "trial-codex-authentication-warm-up"
revisit_when = "Use the pinned CLI wrapper and the paired Worker credential directory. Verify authentication and the Delivery fixture before the timed run."

[[trials]]
date = "2026-12-12"
topic = "formation"
trial_kind = "latency"
title = "Codex PostgreSQL warm-up with an unexpected Report"
status = "Stopped"
reason = "The agent attempted its own Report after the hook Receipt. The trial timed out before the expected reply."
anchor = "trial-codex-report-warm-up"
revisit_when = "Reuse the fixed Assignment body and route. Have the agent reply in chat and leave Report submission to the harness. Require the expected outcome before accepting timed samples."
+++

# Cross-machine Formation delivery latency

Preregistration, 2026-12-12. The fixture manifest and analysis rules
were recorded before the first warm-up. Use
the [experiment protocol](../README.md) and
[single-host timing procedure](single-host-acceptance-timings.md) for
recording commands, outcomes, and evidence.

## Trial records

The [database comparison decision](../decisions/retain-v002-database-and-delivery-behavior.md#trial-record)
and the [Codex diagnosis decision](../decisions/defer-codex-delivery-stage-measurement.md#trial-record)
index the corresponding rows below.

Source line numbers refer to the measured revision. The preflight, comparison, and diagnosis share evidence without counting the same trials twice.

| Method and decision | Target (file:line) | Baseline and candidate | Machine conditions | Results and comparison | Reason | Machine dependence | Original evidence (SHA-256) | Revisit conditions |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| <a id="trial-timer-readiness"></a> 12 Dec 2026 — Timer and backend readiness preflight — **On hold** | `apps/server/src/lib.rs:325`; the external CLI timer calls the normal entry points documented below. | The backend switches used `6f3a6b49` on both sides; the older debug rehearsal was `9233f6dc`. No performance candidate benchmarked. | arm64 macOS rehearsal (18 logical CPUs, 64 GiB); isolated VM listener; separate PostgreSQL host. CPU assignment and load: No machine conditions recorded. | Two sequential switches, 2.15 s and 1.87 s to readiness, operator-reported; zero Delivery samples. A/A and A/B: Not measured. | The timer and listener were usable for the measurement; these switch observations cannot establish a latency improvement. | Not established; topology and machine were held for preflight only. | Timer script `1a0077e75230aa9a40c90be1c6a85a5230690a8a8aa8591c3ac7d13774ac895e`; server source archive `0ba854ac036d35a7a5b284b5c0240be108f29c286f30db7a90f89b6c482bc3d1`. Readiness log digest for the two preflight switches: Not measured. | For a switch-latency decision, preregister a readiness budget, use the same VM/listener and disposable Ledgers, and compare repeated stop-to-readiness samples against same-backend A/A while verifying Worker reconnect and saved outcomes. |
| 12 Dec 2026 — Paired database and native Delivery comparison — **Declined** | `apps/server/src/run_commands.rs:371`; `apps/server/src/workers.rs:761` (bind) and `apps/server/src/workers.rs:972` (Receipt). | `6f3a6b49ba8d9b43fe8d27ab79057aaabe1c56d1` for both backends; fixture tree `4f76101ae4f411cb62136ba8cce228b51046139d`. No code candidate. Lower-level source and executable digests are in [preflight](#preflight-2026-12-12). | Linux amd64 VM with host networking and isolated TLS; initialized Claude Code on Linux and Codex on arm64 macOS (18 logical CPUs, 64 GiB RAM). PostgreSQL 19 added a separate network hop; SQLite used local ext4. Per-block CPU load: No machine conditions recorded. | 20 A/A pairs per route/backend and 20 matched A/B pairs per route. Reservation-to-Receipt A/A maximum absolute deltas (PostgreSQL/SQLite): Claude Code 103/98 ms; Codex 6,247/7,579 ms. A/B PostgreSQL minus SQLite median: −28 ms and +76 ms, respectively. | Both paired medians lie within the observed A/A width. The experiment confounds backend with network placement and does not establish a release change. | Yes, the measurements include the observed network, host, and agent conditions. The storage-only effect is not isolated. | Final PostgreSQL and SQLite extracts: `88916a0ab8f636c6c8e9b685bd160f0e2e469a080c094ba84fcbf468c44e8b3a`, `d489f2c158b25cc89ef30b23ec53184c88e927d0a4dcbb485d90a7f8e8938132`. See [extracts](#preserved-ledger-extracts). Complete per-trial archive digest: Not measured. | Repeat the fixed Assignment and routes with warm agents, verified outcome parity, 20 A/A pairs per route/backend and 20 matched DB pairs per route. Reopen only for a user-visible gain beyond A/A on both backends at the same boundary; compare storage alone only on a matched topology. |
| 12 Dec 2026 — Ledger stage attribution and Codex fixed-wait source inspection — **On hold** | `apps/worker/src/delivery.rs:1092`; `apps/cli/src/hook_settings.rs:199`; `apps/worker/src/connection.rs:745`. | `6f3a6b49` inspected and used for both database cohorts; candidate instrumentation: Not measured. | Linux amd64 VM with host networking and isolated TLS; initialized Claude Code on Linux and Codex on arm64 macOS (18 logical CPUs, 64 GiB RAM). PostgreSQL 19 added a separate network hop; SQLite used local ext4. Per-block CPU load: No machine conditions recorded. | Same cohorts, no new pairs. Codex bind-to-Receipt A/A maxima 6,247/7,588 ms (PostgreSQL/SQLite), A/B cohort medians 1,984/2,184 ms. A/B for added instrumentation: Not measured. | The successful path contains no fixed two-second wait. Timestamp boundaries do not attribute elapsed time to observation, queue, agent, hook, forwarding, or durable commit. | Yes for the observed stage spans; the contribution of each machine and route has not been isolated. | Final PostgreSQL and SQLite extracts: `88916a0ab8f636c6c8e9b685bd160f0e2e469a080c094ba84fcbf468c44e8b3a`, `d489f2c158b25cc89ef30b23ec53184c88e927d0a4dcbb485d90a7f8e8938132`. See [extracts](#preserved-ledger-extracts). Complete per-trial archive digest: Not measured. | Use the same verified live route, paired A/A of the markers, and independent monotonic stages for turn start, hook, and durable receipt. Keep output and one input unchanged; compare to the [registered budgets](../../../openspec/changes/archive/2026-12-28-measure-formation-workflow/tasks.md#2-measure-native-delivery) only at matching boundaries. |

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
The first scheduled window on December 12, 2026 ended before the
provider sessions were ready and produced no samples. The rescheduled
window lasted one hour with a fixed stop. Record competing load at the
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
The measured Formation file and its complete SHA-256 could not be
recovered from the retained evidence. Both Ledger summaries begin with
three `member_seated_with_actor` Events after Run start. The lane
labels come from the retained picker output, and the roles and agents
come from the recorded fixture and trial routes.

| Lane label | Role | Agent |
| --- | --- | --- |
| `latency-lead` | Coordinator | Claude Code on Linux |
| `latency-claude` | Member | Claude Code on Linux |
| `latency-codex` | Member | Codex on macOS |

The macOS arm64 release-profile CLI and Worker candidate has SHA-256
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
substitute input and confirmed the runner enforced the collection
window. A preflight sequence switched PostgreSQL → SQLite → PostgreSQL,
with reported switch durations of 2.15 s and 1.87 s.
After the restart, a disposable Operator credential authenticated on
the isolated PostgreSQL listener, and the macOS client again verified
TLS 1.3. The isolated provider sessions were ready before collection.
Cross-host clock calibration remains unmeasured, so the primary
cross-host interval will remain unavailable unless calibration is
completed; local CLI intervals and observations will be retained.

The VM fixture uses the same image for the two database conditions.
The build record identifies the locally built `linux/amd64`
image ID `sha256:d67f30e803a4af78ddb50e7e8f6796e33b2e9bdc8c90e69329d186b06729d512`
and the `source.tar.gz` SHA-256
`0ba854ac036d35a7a5b284b5c0240be108f29c286f30db7a90f89b6c482bc3d1`
for revision `6f3a6b49ba8d9b43fe8d27ab79057aaabe1c56d1`.
The server operator confirmed both values by read-only inspection of
the retained VM artifacts. The image's local `RepoDigests` entry had
the same digest, and its `org.opencontainers.image.revision` label
matched the pinned revision.
The process uses host networking and an independent loopback health
listener. Both backends use the same resource policy and isolated TLS
listener. The existing service uses published ports on a container
bridge, so times from this fixture describe the host-network deployment.
SQLite uses the VM's local ext4 disk. The host connecting to PostgreSQL
still incurs the separate database network hop. PostgreSQL reached
readiness, then both agent hosts established TCP connections. An
independent preflight on each host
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
[measurement tasks](../../../openspec/changes/archive/2026-12-28-measure-formation-workflow/tasks.md#2-measure-native-delivery)
only for the matching boundaries.

## Exclusion log

An unrelated deployment and its smoke checks ended before
collection. No competing checks from that deployment ran on the
shared Linux host during the timed window, so this preflight excluded
no trial.

## Results

The PostgreSQL cohort ran first. A Codex identity probe
outside the timed series established its binding.

<a id="trial-codex-authentication-warm-up"></a>

The first Codex warm-up failed authentication because the command wrapper used the
default Worker credential directory. The Operator view confirmed
zero open or pending Assignments. The wrapper was then made to use
the active backend's protected credential directory on both hosts.

<a id="trial-codex-report-warm-up"></a>

The second warm-up produced a Codex `agent_hook` Receipt, but the
agent attempted its own Report instead of returning the expected reply.
The trial timed out. The operator stopped the agent's extra work,
recorded the excluded outcome, and closed the Assignment. Both agents
then received an unmeasured setup instruction to reply in chat and
leave Report submission to the harness. The timed Assignment body
stayed fixed. Two subsequent warm-ups per route completed on PostgreSQL. Both failed
warm-ups used the same revision and CLI Delivery workflow as the paired
trial above. Per-attempt CPU and load were not recorded. Timing values and
paired spread were Not measured for these excluded attempts. The first
had no open Assignment; the second reached a hook Receipt but failed the
reply criterion. Machine dependence is undetermined. A SHA-256 for each
warm-up log was not recorded.

### PostgreSQL A/A

At the end of the cohort, the coordinator's status reported zero open Assignments and zero pending Deliveries.
An off-cycle Operator picker read overlapped the second trial in one
Codex pair. That pair remains in the raw record but was replaced with
a new pair collected under the registered conditions.

Each route has 20 eligible pairs, with 40 trials. Durations are in
milliseconds. The Receipt observation includes the coordinator's
status polling and response time, and is an upper bound. It does not
measure the server's Receipt commit or the Worker-only path.

| Route | Metric | p50 | p95 | Range | Maximum absolute A/A pair delta |
| --- | --- | ---: | ---: | ---: | ---: |
| Claude Code | Assign CLI | 272.8 | 290.7 | 237.1–385.3 | 119.4 |
| Claude Code | Assign invocation to first Receipt confirmation | 554.2 | 677.7 | 526.4–1,850.0 | 1,259.9 |
| Claude Code | Report CLI | 270.3 | 290.7 | 227.4–361.6 | 105.3 |
| Claude Code | Close CLI | 270.3 | 284.1 | 238.7–386.0 | 105.0 |
| Codex | Assign CLI | 272.2 | 293.6 | 211.4–366.8 | 94.8 |
| Codex | Assign invocation to first Receipt confirmation | 6,923.3 | 10,825.0 | 1,815.6–11,083.4 | 6,378.8 |
| Codex | Report CLI | 195.7 | 254.6 | 179.0–262.2 | 49.8 |
| Codex | Close CLI | 268.1 | 284.3 | 235.4–380.6 | 113.7 |

The PostgreSQL cohort alone cannot establish a database effect.

### SQLite A/A and first comparison block

SQLite reached readiness after a reported 0.80 s switch. Both Workers enrolled in the SQLite Ledger and the
Operator view showed three current pane bindings. Both routes passed
two warm-ups before the SQLite A/A series began. The same binaries,
agent sessions, assignment body, and command wrappers were retained.
The database switch and the fresh Run setup were outside the
timed trials.

The SQLite A/A cohort had 20 eligible pairs per route. The first SQLite
comparison block had five trials per route. No SQLite trial in either
cohort was excluded.

| Route | Metric | p50 | p95 | Range | Maximum absolute A/A pair delta |
| --- | --- | ---: | ---: | ---: | ---: |
| Claude Code | Assign CLI | 278.7 | 311.7 | 243.0–338.7 | 76.4 |
| Claude Code | Assign invocation to first Receipt confirmation | 566.4 | 658.8 | 521.7–1,868.0 | 1,258.4 |
| Claude Code | Report CLI | 279.7 | 308.4 | 229.5–387.8 | 124.4 |
| Claude Code | Close CLI | 279.4 | 305.4 | 235.9–332.0 | 48.1 |
| Codex | Assign CLI | 281.8 | 305.9 | 235.9–310.2 | 40.6 |
| Codex | Assign invocation to first Receipt confirmation | 6,939.6 | 10,780.8 | 1,803.6–10,937.0 | 7,657.9 |
| Codex | Report CLI | 206.3 | 237.9 | 179.5–255.5 | 55.4 |
| Codex | Close CLI | 280.1 | 301.8 | 257.0–394.1 | 96.4 |

### Preserved Ledger extracts

The server operator made a read-only PostgreSQL extract for the A/A Run
with 700 rows and SHA-256
`3050ac66dcb826372c47b50e5893181ca7851db88c9f0467149626273411fe38`.
The read-only SQLite extract had 756 rows and SHA-256
`7a5940bddea14e35fd01026bf8e0b454d162a483bd23f1acf130993305da1c2c`.
A final read-only PostgreSQL metadata extract had 1,053 rows and
SHA-256 `88916a0ab8f636c6c8e9b685bd160f0e2e469a080c094ba84fcbf468c44e8b3a`.
The earlier extract counts and digests are operator-reported. The
final PostgreSQL extract's digest was verified on the received copy.
The final read-only SQLite extract had 1,029 rows and a locally verified
SHA-256 of `d489f2c158b25cc89ef30b23ec53184c88e927d0a4dcbb485d90a7f8e8938132`.

### Paired database comparison

The collection alternated database activations. The original PostgreSQL
Run and Worker registrations were reused. Each completed block supplied
five matched trials per route.

| Activation after the initial SQLite block | Reported time to readiness | Comparison blocks collected |
| --- | ---: | --- |
| First return to PostgreSQL | 0.85 s | 01 and 02, ten eligible trials per route |
| Second SQLite activation | 0.87 s | 02 and 03, ten eligible trials per route |
| Second return to PostgreSQL | 0.84 s | 03 and 04, ten eligible trials per route |
| Final SQLite activation | 0.79 s | 04, five eligible trials per route |

All four blocks completed, with 20 matched pairs per route. Each
database and route also retained 20 A/A pairs. The measured cohorts
contain 240 eligible trials in total. The two excluded A/A attempts
and all warm-ups remain outside that count.

The table shows milliseconds. The last three columns show nearest-rank
median signed differences (PostgreSQL minus SQLite) across all pairs
and in each block order.

| Route | Metric | PostgreSQL p50/p95 | SQLite p50/p95 | Paired p50 | SQLite first p50 | PostgreSQL first p50 |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Claude Code | Assign CLI | 296.8 / 303.9 | 305.7 / 320.8 | −12.2 | −8.5 | −16.2 |
| Claude Code | Assign to first Receipt confirmation (upper bound) | 605.6 / 677.5 | 608.7 / 672.2 | +0.9 | +8.7 | −6.3 |
| Claude Code | Report CLI | 291.9 / 303.3 | 304.8 / 320.1 | −18.0 | −17.5 | −18.4 |
| Claude Code | Close CLI | 289.9 / 305.4 | 312.6 / 324.8 | −21.0 | −22.7 | −20.1 |
| Codex | Assign CLI | 293.0 / 304.9 | 310.4 / 325.2 | −17.5 | −17.5 | −18.8 |
| Codex | Assign to first Receipt confirmation (upper bound) | 3,153.5 / 3,334.8 | 3,162.5 / 4,609.5 | −14.8 | −14.8 | −19.3 |
| Codex | Report CLI | 223.4 / 243.5 | 240.5 / 252.4 | −17.1 | −18.9 | −14.5 |
| Codex | Close CLI | 293.0 / 306.3 | 305.1 / 332.4 | −13.7 | −12.7 | −21.2 |

The median paired CLI differences were below the maximum absolute A/A
pair differences for both backends. The trial does not establish a
database-level speedup. Both Codex backends moved from approximately
6.9 s in A/A to approximately 3.2 s in the paired blocks for first
Receipt confirmation. That time includes polling, and the change
across cohorts was much larger than the paired database difference.

Prioritize measurement inside the Codex delivery path. The Worker
starts a `codex queue` subprocess, then the agent and hook produce
the evidence the server records. Time offer decode, Worker
observation, admission RPC, queue invocation, hook handling, and
Receipt submission separately. A seconds-scale improvement would
require finding and reducing the seconds-scale wait on this path.
The current experiment does not establish which of these stages
accounts for that wait. The standard image also provides no direct
measure of database commit return. The Ledger breakdown below uses
the read-only metadata extracts to narrow the wait.

Both test Runs ended with zero open Assignments and zero pending
Deliveries. Test Worker registrations were revoked in both Ledgers.
Local evidence was archived before the fixture directories and
terminal sessions were removed. The ordinary Claude Code installations
were verified before and after cleanup. The isolated listener and test resources were removed.

The nine timestamped server logs matched their published checksums.
They record process startup, Worker connections, and server shutdown.
For all five collection switches, the server's listening message
preceded the operator's successful readiness check by 122–168 ms.
These are distinct events. The logs contain no per-operation commit,
offer-arrival, adapter, or hook timings.

The measured cohorts include 240 eligible trials: 160 A/A trials and
80 matched database comparison trials. The published tables contain
aggregate results. Recomputing those results requires the per-trial
data, which the public checkout does not contain. The trial archive
identifier and digest and parts of the planned environment capture are
also missing from this record.

### Ledger stage breakdown

The final metadata extracts matched all 240 eligible trials by
Assignment and Delivery ID. Each trial had one fenced reservation,
one session bind, one admission, one `agent_hook` `turn_started`
Receipt, one Report, and one close in Ledger order. Assignment issue
and reservation share the same Event timestamp. The observed zero
between them provides no transaction duration.

The table uses the VM server's `occurred_at` timestamps. A/A has 40
trials per row (20 pairs), and the matched comparison has 20 trials
per row. All values are milliseconds.

| Database / route | Ledger interval | A/A p50 / p95 | A/A range | Max absolute A/A pair delta | Comparison p50 / p95 |
| --- | --- | ---: | ---: | ---: | ---: |
| PostgreSQL / Claude Code | Reservation to session bind | 62 / 75 | 54 to 169 | 104 | 73 / 77 |
| PostgreSQL / Claude Code | Session bind to Receipt Event | 136 / 156 | 116 to 160 | 44 | 153 / 160 |
| PostgreSQL / Claude Code | Reservation to Receipt Event | 199 / 222 | 178 to 313 | 103 | 226 / 235 |
| PostgreSQL / Codex | Reservation to session bind | 85 / 91 | 74 to 98 | 9 | 96 / 102 |
| PostgreSQL / Codex | Session bind to Receipt Event | 5,567 / 9,908 | 363 to 10,180 | 6,247 | 1,984 / 2,796 |
| PostgreSQL / Codex | Reservation to Receipt Event | 5,658 / 9,990 | 441 to 10,269 | 6,247 | 2,083 / 2,888 |
| SQLite / Claude Code | Reservation to session bind | 77 / 93 | 62 to 183 | 98 | 88 / 100 |
| SQLite / Claude Code | Session bind to Receipt Event | 148 / 168 | 92 to 172 | 61 | 168 / 180 |
| SQLite / Claude Code | Reservation to Receipt Event | 221 / 255 | 163 to 347 | 98 | 253 / 275 |
| SQLite / Codex | Reservation to session bind | 98 / 111 | 72 to 165 | 70 | 111 / 136 |
| SQLite / Codex | Session bind to Receipt Event | 5,836 / 9,888 | 251 to 10,192 | 7,588 | 2,184 / 3,056 |
| SQLite / Codex | Reservation to Receipt Event | 5,941 / 9,984 | 355 to 10,272 | 7,579 | 2,288 / 3,177 |

On SQLite, the in-process database uses the VM clock for the admission
Event. In the comparison, bind to admission had p50/p95 of 86/94 ms
for Claude Code and 85/91 ms for Codex. Admission to the Receipt Event
had p50/p95 of 80/87 ms for Claude Code and 2,099/2,972 ms for Codex.
Their A/A maximum absolute paired differences were 27/52 ms for
Claude Code and 15/7,603 ms for Codex, respectively. PostgreSQL stamps
admission using its database host's clock. The offset between that host
and the VM was unmeasured, so intervals spanning that Event are omitted
from the PostgreSQL stage breakdown.

Across 20 matched pairs, PostgreSQL minus SQLite for reservation to
session bind had a median of −16 ms on both routes. For reservation
to Receipt Event, the median was −28 ms on Claude Code (−55 to +32 ms)
and +76 ms on Codex (−8,104 to +1,539 ms). The Codex median was
−175 ms in SQLite-first blocks and +224 ms in PostgreSQL-first blocks.
For reservation to bind on Codex, the 16 ms magnitude exceeds the
PostgreSQL A/A maximum of 9 ms and is below the SQLite maximum of
70 ms. On Claude Code, it is below both A/A maxima (104 and 98 ms).
For reservation to Receipt Event, the absolute paired medians are below
both A/A maxima on their respective routes. The Report and close CLI
figures above measure their complete invocations. The Ledger time
from Receipt to Report also includes waiting for the agent's answer
and the harness, and the Report-to-close interval includes readback.

The session-bind Event precedes the input admission and does not mark
the actual arrival of an offer. The Receipt Event timestamp is assigned
before the Receipt write completes. The data separate the slow portion
of the Codex path from the preceding Ledger Events, but cannot isolate
time in Herdr observation, the native queue, the agent, Receipt
forwarding, or database commit.

The measured Azami revision has no fixed two-second wait on the
successful Codex path. After admission, the Worker refreshes the
Herdr session snapshot, starts `codex queue` once, and awaits the
subprocess within the delivery deadline. It does not poll for the
Codex turn after queueing. Codex invokes the Receipt hook on
`UserPromptSubmit`, and the Worker makes a newly received Receipt
eligible for forwarding immediately. The hook socket and session
observation retry pauses apply when an attempt fails, and forwarding
backoff applies when the server rejects the Receipt during a Ledger
upgrade. The measured interval does not separate subprocess time,
Codex turn start, session observation, or Receipt forwarding. The
code therefore points to timing those boundaries before choosing an
optimization. [Worker delivery and hook forwarding](../../../apps/worker/src/delivery.rs),
[hook configuration](../../../apps/cli/src/hook_settings.rs), and
[Worker connection](../../../apps/worker/src/connection.rs).

### Release decision inputs

| Candidate | Affected stage and expected effect | Implementation and verification cost |
| --- | --- | --- |
| Add opt-in timings around Worker offer decode, session observation, admission response, Codex queue start/exit, hook receipt and forwarding, and server commit return | Narrow the roughly 2 s median Codex bind-to-Receipt interval in the comparison. The timings are diagnostic and have no expected latency benefit by themselves. | Moderate. Add local monotonic markers at the Worker and server boundaries without changing the Ledger schema. Measure marker overhead in A/A and check that identifiers and payloads are excluded from logs. |
| Reduce native queue setup or waiting after identifying its contribution | The post-admission interval on SQLite is the relevant target. A reduction of approximately 0.4 s would represent one fifth of the observed median there, if that time can be attributed to a removable serialized wait. No gain is established. | Higher. Verify correct thread routing, one original submission, agent restart recovery, and timeouts before changing a native delivery path. |
| Change database backend or tune writes for this route | The measured paired differences do not establish a user-visible improvement from changing the backend. | Backend or transaction changes would require repeatable evidence and fresh acceptance and replay checks on both backends. |

For v0.0.2, retain the current delivery and database behavior. Use
the identified stage to scope the follow-up timing work before
considering an optimization.
