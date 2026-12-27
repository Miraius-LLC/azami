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
