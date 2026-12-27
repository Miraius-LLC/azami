+++
[[trials]]
date = "2026-12-27"
topic = "cli"
trial_kind = "diagnosis"
title = "Attribute intermittent everyday read latency"
status = "On hold"
reason = "A 250 ms writer lock reproduced the Task-list tail. Two CPU workers, verified loopback TLS, and a small-Ledger restart did not reproduce the joint operational tails."
revisit_when = "At 100 ms p95, capture matching per-request waits and replay rows, then require a 20 ms p95 shift beyond A/A."
anchor = "isolated-contrasts"

[[trials]]
date = "2026-12-27"
topic = "cli"
trial_kind = "diagnosis"
title = "Qualify the everyday read diagnosis fixture"
status = "Stopped"
reason = "Early runs lacked a verified Team-list caller or a valid connection-control sample, or failed before starting PostgreSQL-backed reads."
revisit_when = "Use a fixed coordinator seat, authenticated disposable database readiness, and a verified TLS handshake, as in the completed run."
anchor = "earlier-fixture-attempts"

[[trials]]
date = "2026-12-27"
topic = "cli"
trial_kind = "latency"
title = "Remove the writer wait from Task lists"
status = "Adopted"
reason = "With the writer held for 250 ms, p95 fell from 267.5 to 20.3 ms for Task list and from 269.1 to 20.3 ms for Task list --all. Both no-lock differences stayed within A/A."
revisit_when = "Repeat both forms with the same lock, Team and paired counts if held-lock p95 reaches 100 ms or no-lock p95 regresses by 20 ms beyond A/A."
anchor = "paired-task-list-writer-lock-comparison"

[[trials]]
date = "2026-12-27"
topic = "cli"
trial_kind = "diagnosis"
title = "Locate live everyday read delays by phase"
status = "On hold"
reason = "Local caller verification dominated 54 of 80 live tails. Connection setup and post-connect response also dominated some calls, and client timing cannot identify a single cause."
revisit_when = "Repeat in the earlier load range and distinguish local Worker reply time from caller scheduling before changing verification."
anchor = "live-read-phase-timing"

[[trials]]
date = "2026-12-27"
topic = "cli"
trial_kind = "diagnosis"
title = "Separate Worker window lookup waits and CPU"
status = "On hold"
reason = "Verified 72 local lookups with two fresh foreground reads apiece. Overlapping requests repeated host reads, but the longest lookup was 14.445 ms and lock waits did not explain the operational tail."
revisit_when = "Correlate repeated foreground reads and background scans with slow requests at a matching load before changing the verification path."
anchor = "isolated-worker-window-lookups"

[[trials]]
date = "2026-12-28"
topic = "cli"
trial_kind = "diagnosis"
title = "Attribute the installed read tail after the twenty-third landing"
status = "On hold"
reason = "The quiet paired sweep found six post-connect and five connector tails; no instrumented tail was dominated by local Worker lookup. An isolated held Receipt separately reproduced a blocked lookup."
revisit_when = "Match connector and response timing under the earlier load before assigning a cause or estimating a production gain."
anchor = "installed-read-tail-after-the-twenty-third-landing"
+++

## Preregistration

Use the existing 20 warm operational rounds to count successful invocations
at or above 100 ms by round. Preserve round zero as warm-up. Compare the five
reported reads and the successful local help, version, and Node inspection
controls. Treat a common round as temporal proximity, without assigning a
cause from these durations alone.

Use the clean `fc0c5f28d` binary on both sides of a disposable macOS TLS and
PostgreSQL 19 fixture. Run the same five commands from a seated surrogate
session with one Team, one visible Task, and one received Message. Record
exit status and elapsed time. The local version invocation and a fresh
TLS request to the same isolated origin measure separate controls for
process startup and connection setup. The TLS control uses a different
HTTP client and does not measure the deployment path.

Measure 12 alternating A/A pairs, then 12 alternating A/B pairs with two
low-priority CPU workers, and six alternating A/B pairs with a PostgreSQL
transaction taking the application writer advisory lock for 250 ms per
sample. The matched lock control holds a transaction open for the same time
without taking the advisory lock. Confirm the lock before dispatch and
require the expected delay on a separate write positive control. Restart
the isolated Server five times and compare the first post-readiness batch
with the following warm batch using the same Ledger. A restart also
resets Server state and connections beyond any Ledger cache.

Use p50, p95 and p99 as descriptive order statistics. Flag a material
difference at p95 if it reaches 20 ms and exceeds the corresponding
A/A p95 difference. Keep failures and report successful sample counts
separately. Stop if the shared compute queue cannot be acquired, if the
fixture uses a deployment endpoint, or if the test cannot maintain the
fixed identities. No product change or adoption decision is proposed.

## Conditions

Both isolated conditions used the same clean release product,
`fc0c5f28daccba416b152f3ccbb643efcbb5968e`, SHA-256
`4a71290b07bd66c479ed9cbdaad3eb23acfd9cc2f911417d322588bf974234c8`.
The surrogate runner used `58a6b0c4b` with a local experiment entry point
in `tests/e2e/src/scenarios/server/restart.rs`. It staged the clean product
inside the existing disposable World. No product source or configuration
outside that World changed. The host had 18 logical Apple Silicon cores
(6 performance, 12 efficiency) on macOS 27.3. PostgreSQL 19.0 ran in a
separate 2-vCPU, 3-GiB arm64 VM with a loopback-only DB mapping. The
load treatment ran two low-priority, CPU-bound processes only for the
corresponding host batches. The shared execution queue admitted both the
release runner build and the isolated run. Background activity outside
the queue was not controlled. The fixture used a small Ledger, not a
copy of deployment data.

Selected entry points include `apps/azami/src/main.rs:2333` for Team
directory, `apps/server/src/workers/formation_entry/read.rs:170` for Task
list and the adjacent Member and pane reads, and
`apps/server/src/workers/team_messages.rs:137` for Message reads. The test
started one Task and sent one Message through the real CLI. The
coordinator performed Team, Member, pane, and Task reads. The receiver
read Message history. CLI observations include the surrogate request
boundary and a fresh process. The local version control used the same
binary directly in the fixture sandbox. The connection control timed a
fresh loopback TCP connection and HTTP/2 TLS negotiation, with name and
fixture CA validation. It omitted both the CLI process and any RPC, so
subtracting it from a CLI sample would not isolate server time.

## Results

### Operational round clustering

The supplied journal contained 20 warm rounds, with row zero excluded.
The host reported one-minute load of 4.14 at the start and 5.23 at the
end, with five-minute load of 6.56–6.70. The five target forms were all
successful, with 15/100 samples at or above 100 ms. Round 12 had two
target reads above that threshold and round 17 had four. Across all
successful server-reading forms, rounds 16 and 17 accounted for 13 of
30 samples at or above 100 ms. The largest value, 657 ms for Message
history in round 14, was the only target form above 100 ms in that round.
The samples lack timestamps for request stages, so these groups show
proximity in the sequence. The original local help, version, and Node
inspection maxima were 5.48, 5.44, and 27.01 ms respectively. The two
other command forms that exited 2 were excluded from the slow-read count.

| Command | p50 (ms) | p95 (ms) |
| --- | ---: | ---: |
| `message read --history` | 28.38 | 384.59 |
| `team list` | 42.87 | 269.07 |
| `task list --all` | 31.83 | 236.49 |
| `pane list` | 26.78 | 232.41 |
| `member show` | 36.35 | 198.21 |

### Isolated contrasts

Times are p50 / p95 in milliseconds. All 534 timed samples in the
completed run succeeded, including warm-up and the two write controls.
A/A and CPU have 12 samples per side, restart has five per side, and
writer has six per side. At these sample sizes nearest-rank p99 equals
p95. The one-minute host load was 12.84–13.54 in this completed run.
The partial run from a lower load also found the Task-list lock effect.

| Command | A/A p95 difference (absolute) | CPU off → on | Restart first → warm | Writer sham → held |
| --- | ---: | ---: | ---: | ---: |
| `team-list` | 2.99 | 19.776 / 24.940 → 18.854 / 20.516 | 30.075 / 30.505 → 20.764 / 25.986 | 21.110 / 22.741 → 19.336 / 26.331 |
| `member-show` | 0.32 | 20.671 / 27.400 → 20.209 / 21.484 | 26.989 / 28.789 → 21.797 / 22.236 | 21.394 / 126.451 → 20.071 / 23.473 |
| `pane-list` | 0.78 | 19.522 / 21.017 → 18.512 / 26.189 | 21.601 / 22.687 → 20.201 / 21.498 | 19.163 / 23.697 → 20.674 / 49.248 |
| `task-list-all` | 0.43 | 20.567 / 29.933 → 19.475 / 42.973 | 21.003 / 24.099 → 21.810 / 25.103 | 20.716 / 22.212 → 267.378 / 270.231 |
| `message-history` | 0.47 | 18.522 / 38.327 → 18.847 / 21.143 | 19.981 / 29.710 → 19.577 / 20.574 | 22.772 / 72.488 → 19.958 / 27.827 |
| `version` | 13.44 | 15.546 / 22.548 → 13.527 / 14.978 | 15.814 / 16.538 → 13.807 / 15.160 | Not measured |
| `tcp-only` | 0.00 | 0.125 / 0.169 → 0.119 / 0.167 | 0.132 / 0.157 → 0.135 / 0.137 | Not measured |
| `connect+tls` | 0.12 | 2.680 / 3.792 → 2.677 / 2.866 | 2.797 / 2.935 → 2.660 / 4.338 | Not measured |

- **Writer ordering.** All six held-lock Task lists took 259–270 ms and
  the write positive control went from 34.3 to 269.7 ms. The independently
  completed four-read run reproduced the same Task-list contrast
  (19.8 to 307.1 ms at p95). The selected single-Team Task-list route uses
  `SharedWriterFence` in `apps/server/src/workers/formation_entry.rs:439`.
  `packages/storage/src/ledger/member_entry.rs:840` acquires the writer for
  that access class before loading the authorized snapshot, then releases
  it before projecting the response. The lock did not generate a matching
  250 ms plateau in the other four reads. Pane list had one 49.2 ms
  maximum with the lock. One Member show reached 126.5 ms in the sham
  transaction, so this delay is unexplained.
- **Client-host CPU.** None of the five p95 increases under the two
  low-priority workers reached the 20 ms criterion. Task list had the
  largest increase at 13.0 ms. The native scheduling or load shape of
  the operational bursts was not matched.
- **Connection.** Verified loopback TCP+TLS stayed below 4.4 ms across
  the completed control samples. This only bounds local connect and
  handshake in the fixture. Routing, DNS, remote transport, and
  per-command connection phases in the original operational samples
  were not measured.
- **Ledger reread.** First-batch vs warm differences stayed below 10 ms
  at p95. `packages/storage/src/ledger/member_entry.rs:763` loads the
  committed-history snapshot for the authorization and projection of
  scoped reads. This small-Ledger restart tried the first calls after
  Worker reattachment. The trace does not establish which calls missed
  the history cache, how many Events they replayed, or representative
  live pool and replay pressure.

### Earlier fixture attempts

| Attempt | Disposition | Observation |
| --- | --- | --- |
| 1 | Stopped at warm-up, runner exit 1 | Team list from the non-coordinator surrogate returned exit 6. The system curl rejected the fixture certificate (exit 60). |
| 2 | Unmeasurable, runner exit 1 | The product could not authenticate to the disposable PostgreSQL endpoint before any sample. Subsequent runs waited for an authenticated read over the actual host mapping and used a named test database. |
| 3 | Partial diagnosis, runner exit 0 | The four valid reads, CPU and writer controls, and restart comparison ran. All 71 Team-list calls from outside a seat returned exit 15. All 59 curl calls still rejected the certificate. Those failure timings were excluded from the successful cohorts. The final run used the coordinator's seat and Rustls with the fixture CA for its fresh TLS controls. |

[Sample journal](read-tail-attribution-samples.tsv) contains the supplied
command rows and completed isolated rows. The operational original
sample journal SHA-256 is
`282d1f54102fcada9367427bd74935fbf44ddfc079bfca4cde47ff105b261285`.
Raw isolated logs include fixture identifiers and are restricted. Contact
the maintainers with this record and the original SHA-256:

- Completed: `ba6956290a2e3282f9620446d88973d4cd70979890be3702491f4455a8ef28fa`.
- Attempt 1: `f99014d6b04327fdc02b62bcb328a2168974a3b5eda7e0cf69621b791cbc1ac7`.
- Attempt 2: `ec6c5ccd820008cc2c24eefe20fa9187d07a39fd18c269cc7f5c7b058bc3b0ff`.
- Attempt 3: `ea1331ad6e6943a3fca01de45af64c16d3907d81e37c1a8ca5218434a3e3f94e`.

The runner source, launcher, build output, and environment are retained
with the restricted logs. The fixture's source SHA-256 is
`071e7b7f5144b4d3726fa537dd5036b1c10b9a26769ae7c7af51ed459fe1d788`.
The test PostgreSQL container was removed on exit, the disposable TLS
World was stopped, and the prior state of the dedicated VM was restored.

## Decision

On hold. Writer-lock contention can cause a Task-list tail of the
observed magnitude. The operational sample lacks writer timing and
does not establish how many of its slow Task reads waited there. One
writer fence does not explain the joint slow rounds, and the other
three isolated contrasts did not recreate the joint operational tails.
The isolated outcome depends on the workload and machine conditions.
There is no product change in this record.

## Revisit conditions

Repeat the five commands at matching history size and workload when
their successful p95 reaches 100 ms again. In one isolated fixture,
capture request ID and a monotonic breakdown for CLI startup,
connection, Worker admission, PostgreSQL pool and writer wait, and
Ledger snapshot fetch and replay. Measure replay rows and cache state
as well as duration. Use matching remote-like RTT and bursty CPU
conditions as separate treatments, 30 or more alternating pairs per
treatment, and the same 20 ms and A/A gates. Attribute the operational
bursts only when the stage evidence aligns for the same invocation.

## Paired Task list writer-lock comparison

### Preregistration

Compare the clean `1c061419c` and `a94586e89` release products. In one
isolated run, start two authenticated Worlds with matching synthetic
Teams, equivalent Task inputs, a surrogate Worker each, and distinct
databases on one disposable loopback PostgreSQL 19 service. The Worlds
use the same platform and trust policy. Use a fresh CLI invocation from
the same role and compare the normalized inbox contents, ignoring
fixture IDs and timestamps. Verify the presence of a known open Task.

Exercise both `task list --team TEAM` and `task list --all --team TEAM`.
Before taking A/B samples, collect six A/A pairs per command and
condition using the before build. Then collect 20 alternating A/B pairs
per command and condition, serially, reversing the order between
rounds. With writer contention, wait for PostgreSQL to confirm the
same Ledger advisory lock used in the first trial and hold it for
250 ms. The control opens a transaction for the same time without the
lock. Start the timed CLI after the marker, retain all statuses, and
record skipped or truncated samples rather than replacing them.
Warm up each command and build before taking samples. Bound the
measured session (warm-up, A/A and A/B) to 60 seconds, excluding VM and
fixture setup and teardown.

Compare nearest-rank p50 and p95 with sample counts. Consider the
expected improvement reproduced if both held-lock command forms
improve by at least 20 ms at p95 and more than the corresponding A/A
spread, while neither no-lock p95 regresses by 20 ms beyond A/A.
Treat p95 at this sample size as descriptive. Preserve the result even
if it misses this threshold.

### Conditions

Both products were built with the locked release profile and reported
`source clean`. The Apple Silicon macOS 27.3 host had 18 logical cores
(6 performance and 12 efficiency). The isolated arm64 VM had two CPUs and
3 GiB of memory and ran PostgreSQL 19.0. The shared queue admitted the
whole isolated run, with other host background activity uncontrolled.
Each product ran its own Server, Worker, TLS origin and fresh Ledger
database. Each coordinator listed a Team with the same one open Task and
one canceled Task. The runner checked the normalized sequence of summary,
status and entry kind on both sides, and required the canceled Task to
appear only in `--all`.

Timing started after PostgreSQL returned the transaction-start marker and
ended at the substitute's CLI response. It includes the fresh CLI process
and the same surrogate request boundary as the first trial. Creating and
releasing the lock are outside the timed sample. The held case used the
writer advisory lock identified in `packages/storage/src/postgres.rs:828`
and the sham case ran the same 250 ms transaction without it. Products
alternated first position by round. The CLI commands used an explicit Team,
as in the earlier writer-lock diagnosis.

The one-minute host load was 11.97 at start and 11.58 at finish. The
test runner was built in release mode from `58a6b0c4b` with an isolated
scenario overlay. The tested builds and their SHA-256 digests were:

| Condition | Clean product commit | SHA-256 |
| --- | --- | --- |
| Before | `1c061419c1aafa9dfb54bddbf7357947196de364` | `6f78daf3ac2845d6ab8655616a188d14d5cf6e2ef4ce21ad2d1b15c3724c7e71` |
| After | `a94586e89e74f615127893b3e7016a0d4bfee068` | `3ace5aa3e8871ad44b32142f4719db3145ed367ab072abc56c0f4306dcd291e9` |

### Results

The measured session took 59.592 seconds. All 160 A/B samples, 48 A/A
samples, and four excluded warm-up samples exited 0. Normalized output
matched within each pair. The fixture and the VM setup and teardown
were outside the 59.592 seconds.

| Command | Writer lock | Samples per build | Before p50 / p95 (ms) | After p50 / p95 (ms) | A/A p95 difference (ms) |
| --- | --- | ---: | ---: | ---: | ---: |
| `task list` | 250 ms held | 20 | 259.930 / 267.514 | 17.341 / 20.294 | 0.826 |
| `task list` | No lock | 20 | 17.991 / 21.529 | 16.754 / 20.191 | 12.740 |
| `task list --all` | 250 ms held | 20 | 264.819 / 269.144 | 17.493 / 20.320 | 4.500 |
| `task list --all` | No lock | 20 | 18.157 / 20.598 | 17.566 / 22.236 | 7.466 |

Held-lock p95 fell by 247.220 ms for `task list` and 248.824 ms for
`--all`. With no lock, p95 changed by −1.338 ms and +1.638 ms
respectively. Neither no-lock change exceeded its A/A spread. Nearest-rank
p99 is the maximum with 20 samples and is available from the raw journal.

[Paired journal](task-list-writer-lock-samples.tsv) preserves the complete
public timing rows in execution order. The original trace is restricted
because it contains synthetic fixture identifiers. Maintainers can locate
it by SHA-256 `5ff794fcb960cd941b0faf2846c16003bb54336701fa82f2e9327d20602ebef9`.
The retained Rust scenario source has SHA-256
`a1bb0dff7fbeb656a3cb4e5eb0803a5244e84f4f6190f4ceb6e116e8b07b3ff0`.
The runner stopped both Worlds, the PostgreSQL container was removed,
and the dedicated VM returned to its stopped state.

### Decision

Adopted for Task-list seat authorization. The fixed route
(`apps/server/src/workers/formation_entry.rs:439`) uses the existing
committed read snapshot. Both forms cleared the held-lock gate with
equivalent results and no material regression without the lock. The
size of the reduction reflects the injected lock and workload. This
trial makes no estimate of the production tail or of other read paths.

### Revisit conditions

Repeat the same Team, CLI forms, lock hold and paired counts if either
form returns to 100 ms p95 while the writer is held, or if the no-lock
p95 regresses by 20 ms beyond A/A. Require the same authorization
outcomes and normalized inbox contents.

## Live read phase timing

### Protocol

Compare the clean `fc0c5f28d` release CLI with a disposable release CLI
built from the same source plus timing spans. Use ordinary authenticated
read commands against the active deployment. Keep credentials, terminal
evidence, command output, and response bodies out of the timing trace.
Use one seat per cohort and alternate the clean and instrumented CLI
within each round. Rotate the command order and allow up to 16 rounds,
about three seconds apart. Bound each window to approximately one minute
and keep unsuccessful calls in the attempt counts.

Count successful calls taking at least 100 ms and target at least ten
instrumented samples across separated windows. Use nearest-rank
percentiles. Compute each tail's phase excess over the corresponding
command's fast median in the same window. Treat a phase as dominant if
it accounts for at least half of the excess in wall time. A recurring
single cause requires the same evidence in multiple windows and across
a majority of the tails. Inspect other substantial delays separately.

The parent times process start and exit. The probe marks CLI startup,
local configuration and caller or Worker lookup, TCP and the HTTP
connector including TLS, RPC response and retry backoff, and output
rendering. Count overlapping spans once. RPC time outside setup and
backoff measures the caller's wait across the network and response path.
It does not isolate Server execution, and the trial reads no Server
logs. Local socket time covers both local transport and work performed
before the reply. Use process CPU counters, state, and load averages
as context for slow calls. Identify process observations outside the
request interval as adjacent. Leave other elapsed time unattributed.

### Conditions and samples

On 2026-12-27 the Apple Silicon macOS 27.3 client had 18 logical cores.
The Member windows took 52.7 and 56.1 seconds with a gap of 19.3 seconds.
The coordinator's Team-list window took 45.7 seconds, overlapping the
end of the first Member window. Keep the coordinator's samples separate
from the Member's samples. Team list was denied at the Member seat
during qualification with exit 6, so the coordinator ran it from their
own seat. The three scoped reads used the active Team without an
explicit selector. Output used JSON and was discarded after serialization.

| Window | One-minute load range | Successful clean / instrumented reads | Clean / instrumented reads at least 100 ms |
| --- | ---: | ---: | ---: |
| Member 1 | 17.20–22.64 | 64 / 64 | 31 / 26 |
| Coordinator | 17.20–26.05 | 16 / 16 | 15 / 13 |
| Member 2 | 26.05–32.90 | 46 / 46 | 39 / 41 |

There were 252 successful reads and one instrumented Pane-list attempt
stopped by the window boundary. That attempt is counted separately from
CLI exit codes. Every successful instrumented read had startup, Prepare,
Execute, and output spans. Active build verification and concurrent
compute jobs were present. The earlier 4–5 load range was outside the
observed range. The first Member window's fast calls provide a local
reference inside this run.

| Window | Command | Clean n | Clean p50 / p95 (ms) | Instrumented n | Instrumented p50 / p95 (ms) |
| --- | --- | ---: | ---: | ---: | ---: |
| Coordinator | `team list` | 16 | 238.6 / 997.0 | 16 | 280.6 / 903.5 |
| Member 1 | `member show` | 16 | 115.9 / 1248.3 | 16 | 42.5 / 671.4 |
| Member 1 | `message read --history` | 16 | 78.0 / 932.7 | 16 | 79.1 / 795.0 |
| Member 1 | `pane list` | 16 | 108.3 / 806.4 | 16 | 51.1 / 771.1 |
| Member 1 | `team show` | 16 | 41.3 / 1057.7 | 16 | 114.6 / 1036.9 |
| Member 2 | `member show` | 11 | 609.3 / 1336.3 | 11 | 566.2 / 1007.3 |
| Member 2 | `message read --history` | 12 | 313.0 / 1714.7 | 12 | 419.3 / 3207.0 |
| Member 2 | `pane list` | 11 | 220.5 / 1237.7 | 11 | 234.1 / 1129.9 |
| Member 2 | `team show` | 12 | 410.9 / 1619.8 | 12 | 382.0 / 1123.7 |

### Phase results

| Window | Local caller verification | Connection setup | Post-connect response | Mixed or no fast comparison | Total at least 100 ms |
| --- | ---: | ---: | ---: | ---: | ---: |
| Member 1 | 18 | 1 | 5 | 2 | 26 |
| Coordinator | 10 | 0 | 1 | 2 | 13 |
| Member 2 | 26 | 2 | 2 | 11 | 41 |
| Total | 54 | 3 | 8 | 15 | 80 |

Eleven Member-show calls in the second Member window had no successful
sub-100 ms call in that command/window as a reference. Their median
local verification time was 519 ms, with 513 ms in the local Worker calls.
The first Member window's Team-show probe median was 115 ms. Its phase
medians were 5.8 ms startup, 16.9 ms local verification, 11.3 ms connection,
9.1 ms post-connect response and 0.1 ms rendering (phase medians are ranked
independently). See the representative tails for the within-call split.

| Command and window | Elapsed (ms) | Startup | Local | Connect | RPC wait | Render | Other |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Member 1, Team show | 1,036.9 | 8.7 | 991.9 | 14.0 | 19.3 | 0.2 | 2.9 |
| Coordinator, Team list | 903.5 | 20.9 | 781.9 | 30.0 | 57.9 | 0.2 | 12.6 |
| Member 2, Message history | 3,207.0 | 7.7 | 2,917.1 | 115.7 | 160.7 | 0.2 | 5.5 |
| Member 2, Pane list | 196.8 | 7.8 | 49.7 | 127.7 | 8.0 | 0.7 | 2.8 |
| Member 2, Message history | 661.7 | 5.5 | 239.7 | 34.3 | 379.3 | 0.1 | 2.8 |

Startup topped out at 27.2 ms and rendering at 1.53 ms across the slow
probes. Recorded backoff was zero. Most local excess occurred inside the
CLI's Unix-socket request to the Worker. The longest Message-history
sample made two such calls, lasting 1,266.0 and 1,649.6 ms.
The connection-dominant Pane list had 7.7 ms in TCP and 127.7 ms in its
full connector span. Other connector work, TLS and local scheduling
share the remainder. The RPC-dominant Message-history example had a
369.2 ms Execute attempt, including a 369.0 ms wait for HTTP response
headers on its reused connection.

Process observations overlapped 67 of 80 instrumented tails. The other 13
used the adjacent observation at most 0.7 ms after the request. Compiler
processes were among the sampled high-CPU processes for all 80.
Compilation and other compute activity appeared alongside slow calls,
with the clean CLI also exceeding 100 ms 85 times. That is timing
correlation under the observed load. CPU percentages and the client
spans cannot resolve which runnable or blocked task held a particular
request.

### Decision

The local Worker/window verification is the largest recurring wait under
the sampled load. Connector and post-connect response delays also occur.
The CLI-only trace does not separate Worker execution from client or
Worker scheduling, nor Server execution from the RPC's network and
client scheduling. Keep the decision on hold without assigning a single
root cause or a product change. The more moderate load of the original
operational tails remains untested by this probe.

### Revisit conditions

Repeat the paired experiment in the original load range. If local
verification still dominates, separate CLI socket connect and write
from reply wait, then reproduce the latter with isolated Worker-side
timing. Preserve all seat verification before testing a change to how
the local Worker serves concurrent reads.

The private trial archive retains numeric timing, process state and CPU
counters, and the CLI-only instrumentation. Its timing journals
(samples and spans respectively) can be matched by SHA-256:

| Window | Sample journal | Span journal |
| --- | --- | --- |
| Member 1 | `30275ca8aba163157d37678e4a629ee4face1feb30aa23614dd798c3be593bca` | `26680bc2f6eab7f1c91652f61f9195797a0c3ed91282ca613d08ff8fa35bde58` |
| Coordinator | `486d14e79d78f6308e300152b3529d6816ab9e90069a914e2a2220efda027dfa` | `149ba29307332f18dc48a899ca29d1c889dd2ab5f04a107d95e597b6761ad6d5` |
| Member 2 | `7fc28fb2fd46803e64aa9e45bd574b26ec40b45a7da4ce0ebe9cbda2e04a679d` | `4aabd84e086a6fa5bdf638d261996dd0f13af70aff4c4d5f6a4e37afdca03946` |

## Isolated Worker window lookups

### Protocol

Use the `fc0c5f28d` code with a disposable timing overlay, a managed
Worker parent and child, an isolated TLS Server with SQLite, and Herdr
0.9.5 with 13 substitute Claude panes. Run the same successful Member
show from a verified seat, alternating one invocation and two concurrent
invocations of the same read from the same pane. Rely on background host
activity. Keep the measured window under a minute and exclude setup.

Join the native socket, parent, and child spans by caller PID and the
parent's lookup sequence. Measure intake until the parent finishes
reading, then parent/child dispatch delays, mutex acquisition and
blocking pool admission, foreground process RPCs, other conversation
and terminal checks, and reply from the child result to the caller.
Use the thread CPU clock only while polling the child lookup and while
running each of its two blocking verification closures. The remaining
elapsed time includes external work and scheduling. Count foreground
RPCs independently from the Worker's full PID enumeration. Foreground
RPC intervals overlapping in flight record overlapping requests; they
do not imply parallel process enumeration inside the host.

### Source boundaries

The timer separates the full PID enumeration in
`packages/plugin/src/claude_process.rs` from the managed child's
`pane.process_info` requests. On macOS, the pinned Herdr handler reads
the pane shell's foreground group and enumerates that group. The list
call can retry with a larger buffer. The endpoint also reads each
foreground process's argument buffer separately for `argv` and `argv0`.
This follows the [Herdr 0.9.5 handler and macOS code](https://github.com/herdrdev/herdr/blob/v0.9.5/src/platform/macos.rs#L430).
The trace times socket round trips and counts endpoint calls. It does
not count kernel calls or isolate the process enumeration inside each RPC.

The request's `Windows::resolve` mutex protects a copy of published
candidates, then releases before fresh terminal verification. Background
`Windows::merge` holds that same mutex across the merge. Its window-pin
branches can open and read files and can persist changed pins with
file and directory synchronization. The experiment records those
intervals separately from foreground RPC work.

### Results

The managed parent and child ran from a temporary profile with 13 visible
substitute panes. The commands alternated in 24 batches, approximately
1.5 seconds apart. The measured window took 34.54 seconds. One-minute
host load moved from 11.24 to 12.80, below the earlier high-load live
trial. Both Herdr and the Worker used the normal timing and verification
paths with the diagnostic overlay. The Azami CLI was a debug build.
All 36 commands exited 0. Each command made two lookups, for 72 complete
traces. The first setup attempt measured no commands because the fixture
omitted the managed parent's explicit provider socket. Its original
output was retained. The measured fixture exited 0 and stopped its
isolated processes.

| Phase | Serial n | Serial p50 / p95 (ms) | Paired n | Paired p50 / p95 (ms) |
| --- | ---: | ---: | ---: | ---: |
| Complete socket lookup | 24 | 4.071 / 5.177 | 48 | 4.319 / 13.783 |
| Client start through request read | 24 | 0.175 / 0.388 | 48 | 0.185 / 0.818 |
| Dispatch, lock and blocking pool wait | 24 | 0.334 / 0.471 | 48 | 0.328 / 1.000 |
| Foreground-process RPC | 24 | 0.678 / 0.877 | 48 | 0.832 / 2.658 |
| Remaining conversation and terminal verification | 24 | 2.577 / 3.114 | 48 | 2.672 / 7.598 |
| Child result to client receipt | 24 | 0.298 / 0.361 | 48 | 0.303 / 0.433 |
| Child request CPU, including blocking verification | 24 | 1.577 / 1.878 | 48 | 1.456 / 1.792 |
| Elapsed minus measured child request CPU | 24 | 2.426 / 3.409 | 48 | 2.919 / 12.120 |

The CPU fraction by sum of lookup duration was 38.4% serial and 28.1%
paired. The remaining 61.6% and 71.9% include work elsewhere in the
parent, caller and Herdr, as well as time spent waiting. Herdr's
process-wide CPU counter increased by 0.59 seconds during the window,
including its background work on all panes. The longest local lookup
was 14.445 ms, of which 1.978 ms was measured child CPU.

Each lookup sent two foreground RPCs, for 144 total. The current Claude
qualification reads the foreground before and after its registration
and socket checks. Among the 48 paired lookups from the same pane, 46
had a foreground RPC in flight at the same time as another lookup's
RPC. They still sent both reads per lookup. This establishes repeated
RPCs with no sharing at this boundary. It does not establish parallel
execution inside Herdr or that either validation read can be dropped.

There were no request-scoped full PID enumerations. The Worker parent
and child each performed 78 unscoped enumerations during the window.
Across both processes, 78 of those 156 intervals overlapped an
enumeration in the other process. Their p50 / p95 was 6.359 / 7.732 ms.
None was nested inside a tracked window-map merge. The 28 background
merge holds had p50 / p95 0.057 / 0.094 ms. The pin read and persist
branches did not run in this steady-state sample. The foreground request
waited for the map mutex at p95 0.007 ms serial and 0.038 ms paired,
with a maximum of 0.045 ms. No measured lock wait overlapped a tracked
background merge.

### Decision and revisit conditions

The controlled run shows where the reads repeat while keeping seat
verification intact. It does not reproduce the operational tail or
isolate one fix. Leave the decision on hold. Revisit if a same-load
sample connects a slow request to either a foreground RPC, overlap with
background enumeration, or pin I/O under the map mutex.

Original trace SHA-256
`6a8bea159ba6d82ff63adeef56c1544e5519147a21f667ff5625ac8236fa0555`.
Joined lookup table SHA-256
`477b976e8f43572bdb827c3a2d054189d1c73af9a58d4765b7d04ac2185bd954`.

## Installed read tail after the twenty-third landing

### Preregistration

Use the installed `2a69f579c` CLI and the same revision built in release mode
with the existing CLI-only phase observer. Rotate command order and alternate
the clean and instrumented binary. Record start time, elapsed time, exit and
phase bounds per invocation, with client-host load and process observations.
Keep each seat's cohort distinct. At most 12 paired rounds per window and
56 seconds of dispatch. Use nearest-rank p50 and p95. For successful calls
at or above 100 ms, count distinct slow commands per round and attribute a
dominant phase when it accounts for at least half the excess over the fast
median of that command in that seat/window. Use a separate scope for each
seat, retain any refusals, and read no production Server logs.

The probe covers CLI startup, configuration and caller verification,
`apps/azami/src/composition.rs:251` local Worker requests, connection setup
and response-header wait in `packages/client/src/lib.rs:3312`, and rendering.
The post-connect span includes Server, network and caller scheduling. A local
socket span includes the Worker, terminal host and scheduling on both sides.

### Conditions

The first two reported cohorts were sequential runs of 20 per command from
one coordinator seat on the Apple Silicon client, using the installed
`2a69f579c` release CLI and a remote HTTPS Server. The second reported
one-minute load average was 6.10. Only aggregate order statistics survive
from these two cohorts. The second summary's SHA-256 is
`5e3a98734b7e3b3ad7f240062fa3be9481dac487b9570e2257a0f6bc5640f85b`;
the command script's SHA-256 is
`7261167a32549677066b75005146b10ca4ee584254f90f6b1ada49f144cabdba`.
The first cohort was reported in the task brief. Neither cohort provides
request timestamps or paired raw samples.

### Results

| Command | First p50 / p95 (ms) | Second p50 / p95 (ms) |
| --- | ---: | ---: |
| Task list | 43 / 204 | 47 / 329 |
| Message list | 48 / 261 | 44 / 85 |
| Team list | 73 / 368 | 68 / 327 |
| Team show | 56 / 248 | 55 / 161 |
| Pane list | 50 / 83 | 66 / 241 |
| Member show | 59 / 138 | 79 / 154 |
| Node show | 28 / 30 | 26 / 36 |

No read failed. Team list reached 1,798 ms in the first cohort and 505 ms in
the second. The separately reported HTTPS control was 14 / 37 ms with a
60 ms maximum. It is a control for an inexpensive HTTPS request, not a
timestamp-matched observation of any Formation RPC.

### Paired capture

Both coordinator windows completed 12 rotating paired rounds from one
seat. All 384 invocations exited zero. The first window ran 33.685 seconds
and the second 33.596 seconds. The second started 41 ms after the first
ended. One-minute client load ranged from 1.05 to 1.49.
The shared verification queue was idle. The initial `all` invocation
returned `unknown mode` before capturing samples. Both saved windows used
the collector's `coordinator` mode.

Each cell is nearest-rank p50 / p95 / maximum in milliseconds, pooling
24 invocations per command and variant across the two windows.

| Command | Installed | Instrumented |
| --- | ---: | ---: |
| Task list | 25.868 / 221.178 / 241.171 | 27.369 / 122.371 / 146.873 |
| Message list | 25.610 / 49.999 / 146.940 | 26.212 / 39.848 / 52.049 |
| Message history | 24.090 / 224.028 / 304.621 | 25.339 / 174.163 / 256.389 |
| Team list | 40.660 / 63.494 / 65.390 | 39.884 / 166.194 / 574.822 |
| Team show | 36.139 / 149.614 / 446.168 | 36.693 / 112.245 / 131.153 |
| Pane list | 23.983 / 160.657 / 279.447 | 23.257 / 38.771 / 46.008 |
| Member show | 33.423 / 42.479 / 47.024 | 35.129 / 45.454 / 57.670 |
| Node show | 19.613 / 25.199 / 46.135 | 19.665 / 24.785 / 26.408 |

At or above 100 ms, the first window had four installed and three
instrumented calls. The second had five installed and eight instrumented.
Twelve of 24 rounds contained a tail. Four rounds had more than one slow
command. In the first window, Pane list, Team show and Team list began
within 514 ms. In the second, Task list and Message list were consecutive,
149 ms apart, and Message history, Team show and Task list began within
748 ms in a later round. The 19 tails included only two pairs in which the
same command was slow on both binaries. Calls were serial, so these
clusters establish proximity. Node show stayed below 47 ms throughout.

| Window and sample | Command | Total (ms) | Worker socket calls (ms) | Connector (ms) | RPC residual (ms) | Dominant excess |
| --- | --- | ---: | ---: | ---: | ---: | --- |
| 1 / 44 | Team list | 132.019 | 3.154 + 3.577 | 7.278 | 110.941 | RPC |
| 1 / 49 | Message history | 256.389 | 5.838 + 6.691 | 76.857 | 153.074 | RPC |
| 1 / 98 | Team show | 131.153 | 7.177 + 3.852 | 62.791 | 40.358 | Connector |
| 2 / 46 | Task list | 146.873 | 2.718 + 2.940 | 5.896 | 129.476 | RPC |
| 2 / 49 | Message history | 174.163 | 4.741 + 6.776 | 127.687 | 24.831 | Connector |
| 2 / 85 | Team list | 574.822 | 2.842 + 3.948 | 114.299 | 447.788 | RPC |
| 2 / 102 | Task list | 122.371 | 3.714 + 4.772 | 7.478 | 96.273 | RPC |
| 2 / 113 | Team list | 166.194 | 6.478 + 7.322 | 105.237 | 28.047 | Connector |
| 2 / 157 | Team list | 162.103 | 3.049 + 3.032 | 6.077 | 143.802 | RPC |
| 2 / 164 | Message history | 157.713 | 4.463 + 4.193 | 120.083 | 19.691 | Connector |
| 2 / 170 | Team show | 112.245 | 3.095 + 3.785 | 71.048 | 23.993 | Connector |

Post-connect RPC dominated six instrumented tails and the connector
dominated five. For the four instrumented Team-list tails, Execute
dominated two, Prepare and Execute were both elevated in one, and the
connector dominated one. Each local Worker socket call took at most
7.322 ms, with at most 13.800 ms across both in a tail. Retries were zero.
The Worker socket includes terminal-host and local scheduling time.
The probe has no separate Herdr span. The connector includes TCP, TLS
and client scheduling. The RPC residual includes the remote service,
transport and client scheduling. The local process monitor saw the
tunnel daemon, terminal host and a VM throughout both windows. Samples
also include periods of higher local process activity, with no common
process signature that explains all tails. The remote Server, its
database and remote VM peers have no matching telemetry in this capture.

For the fixed-release comparison, apply the existing command-latency
summary schema to these same samples. That schema excludes the first
observation per form, uses the arithmetic median for an even sample
count, and keeps nearest-rank p95. The common forms have 23 warm
observations per variant here and 20 in the earlier release reference.
The successful Node control uses its separate release reference because
the original fixed-release Node call exited 5. These comparisons are
descriptive because the earlier isolated host, deployment and workload
differ.

| Command | Fixed-release warm p50 / p95 / max (ms) | Installed warm p50 / p95 / max (ms) |
| --- | ---: | ---: |
| Task list | 12.462 / 14.309 / 17.236 | 25.868 / 221.178 / 241.171 |
| Message list | 13.496 / 18.676 / 21.714 | 25.696 / 49.999 / 146.940 |
| Message history | 12.497 / 15.699 / 19.282 | 24.090 / 224.028 / 304.621 |
| Team list | 12.452 / 14.767 / 14.965 | 40.660 / 63.494 / 65.390 |
| Team show | 13.010 / 14.511 / 14.980 | 36.139 / 149.614 / 446.168 |
| Pane list | 12.512 / 17.934 / 18.274 | 24.081 / 160.657 / 279.447 |
| Member show | 13.129 / 16.512 / 17.158 | 33.423 / 42.479 / 47.024 |
| Node show | 37.821 / 46.873 / 60.683 | 19.613 / 25.199 / 46.135 |

Raw sample SHA-256 values are
`0fd683e4712f18cd85e8705c395125ada8e33493417cd80511b55ca5688b9d43`
and `4abdb6e5a239e3ab812f74dc754964a00b18bcba421d45310d63038a39a59cb5`.
Phase trace SHA-256 values are
`6f0e89d37488e0e340e42b5b89ab26f2d10fa0b2be90c51de39fb6cef26ba4db`
and `9d3bc13c223cabbcb0b2a545d40f68b91e357a22c45db80046048eed18040dff`.

### Decision

The quiet capture does not reproduce a local Worker-dominant tail.
The isolated held-Receipt comparison establishes an independent defect:
the managed child's inline Receipt RPC prevented a selected-window
lookup from replying until the response was released. A host control
reproduced the same ordering. The repair candidate `f7f32ff57` allows the
lookup to reply during the hold and preserves ordered, deduplicated
Receipt submission on SQLite and PostgreSQL. The quiet capture does not
measure its production benefit. Nine slow installed invocations have
no phase data, and the earlier high-load measurements remain unresolved.

Pursue attribution in descending order of the observed quiet tails:

1. Use isolated Prepare and Execute timing to check the extra Team-list
   Node display-name read at `apps/server/src/formation_reads.rs:905`.
   If it explains an Execute tail, return the display name with the
   existing authorized page. Estimate 30–50 lines and one fewer pool
   acquisition and query per nonempty page. No time saving is measured.
2. Separate connector/TLS and remote response using matched client and
   disposable Server timestamps. Estimate 0 product lines for the
   measurement. The connector dominates five tails, and no change or
   latency saving can be assigned without identifying the wait.

The Task-list writer-lock removal and the Herdr foreground read
reduction are already in the measured revision. Preserve current caller
requalification across a conversation change.

### Revisit conditions

Repeat under the earlier client load with matched connection and
response counters. Attribute a tunnel, database, remote VM or local
scheduler only when its interval can be compared with the individual
request. Require a p95 change beyond paired variation and the same
changed-conversation and authorization outcomes before adopting a
latency change.
