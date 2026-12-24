+++
date = "2026-12-24"
topic = "cli"
trial_kind = "latency"
title = "Installed Team, Node and local CLI latency"
status = "On hold"
reason = "All 57 completed forms and expected refusals were below 100 ms p95. Full local service operations still need an isolated login domain."
revisit_when = "Use the same installed command, fixture and thresholds after a candidate change."
+++

# Installed Team, Node and local CLI latency

## Preregistration

Measure the installed arm64 `8c113febfe2abf9a5fa2c9a7b9ade424992444ea` binary from process launch through exit. Use the deployed Server only for seated read commands. Use a disposable PostgreSQL 19 restoration of a stopped dump for writes that reach the Server. Restore without original owner or grants and run ANALYZE. Use a private temporary home for local writes.

Run cohorts serially in the reserved shared window. Record pre/post load and 20 warm samples per case (two blocks of ten), following two uncounted warm-ups. Report successful commands separately from refusals and errors. Compute empirical nearest-rank p95/p99 and the median of the selected status group. Mark p50 or p95 ≥500 ms red, and p95 ≥100 ms yellow. An expected refusal measures the refusal path. Stop a cohort at two minutes. Classify timings outside the reserved window as reference. No product candidate was preregistered.

Inventory comes from root help, setup help and the Team, Node, Server Node and skills groups. Node-filtered Team list and the known recovery and cancellation queries are outside this trial. For a Server query with an observed tail, use at least ten executions on one PostgreSQL session and compare the first five with later executions. Distinguish SQL execution time from the rest of the CLI path.

## Conditions

- The reference executable is the current arm64 release binary
  `8c113febfe2abf9a5fa2c9a7b9ade424992444ea`, SHA-256
  `2cbc17c0bbe9eaf16971215d2724b7ce76424a459f153663e85ac1c31ea2429d`.
  The fixture source branch starts at `633726104` and preregistration is
  recorded at `f39edb231`. The code between the two source revisions
  differs only in development documentation and check selection. The read-only
  cohort runs in a Member seat against the running Server. Successful
  `team list` was also exercised in the copied database from a fixture
  coordinator because the live Member receives a permission refusal.
- The Team cohort uses a fake terminal provider and a measured-build
  Server, Worker and CLI; the preparatory bound-listener process is a test
  binary. HTTP loopback in that fixture and deployed HTTPS are distinct.
  Use the traced request counts to locate command phases, not to estimate
  deployed network latency. A retained Team is seeded before each round.
- The Node administration cohort uses a private local management socket
  with a Server connected to isolated PostgreSQL 19. The restored Node
  inventory is mapped to the fixture origin, and only synthetic Nodes
  and attempts are mutated. TLS local requester and shell phase timings
  use a separately generated fixture CA. The isolated start/review rate
  counters were reset outside each independent sample. Normal in-command
  limits remained in force. Approval terminal input is
  supplied by a PTY driver as soon as the corresponding prompt appears.
- The local cohort uses isolated settings and contents with the installed
  CLI. The version path approximates startup plus small output and is an
  upper bound on startup alone. The root and bare groups are validated
  separately from the explicitly requested help. A noninteractive
  refusal is a diagnostic latency, not a successful operation.
- See [fixture instructions](../fixtures/team-node-latency/README.md).
  The raw dump, any output from an actual Team, and SQL plans containing
  private bind values are restricted. Contact the maintainers using this
  record and the checksums for access. The repository contains the
  sanitized sample rows.

The development workstation ran macOS 27.3 on arm64 (18 logical CPUs).
PostgreSQL 19.0 ran in an arm64 Linux VM with two CPUs and about 2.83 GiB
of RAM. The main locked cohort ran 17:20:00–17:20:15 JST. Load averages
were 1.39/4.34/5.64 before and 2.04/4.33/5.61 after. The final requester
resample ran 17:22:44–17:22:46, with 1.43/3.15/4.91 before and after.
The process checks saw zero compiler and nextest processes at both
boundaries of each accepted cohort. The shared work queue and the
maintenance window's lock serialized the cohorts. The largest two-block
median shift among successful Team writes was 3.061 ms for Team create.
The separate diagnostic samples and uncounted warm-ups do not contribute
to the thresholds.

## Results

Across 57 forms and expected refusals, 1,140 warm observations were accepted. No completed command form or expected refusal crossed the 100 ms p95 or
500 ms p50/p95 thresholds in the quiet slot. The table reports warmed
p50/p95 in milliseconds. Each listed row has 20 attempts and 20
observations at the indicated status. See the [full sample summary](../fixtures/team-node-latency/evidence/summary.tsv)
for minima, maxima, p99, two-block medians, errors and all local help forms.

| Command form | Cohort | p50 / p95 (ms) | Exit | Phase evidence |
| --- | --- | ---: | ---: | --- |
| CLI version | Local | 3.715 / 4.236 | 0 | Process launch, dispatch, short output |
| `team show` | Deployed Member | 23.385 / 24.708 | 0 | Prepared read |
| `team show TEAM_ID` | Deployed Member | 21.857 / 50.707 | 0 | Prepared read of an explicit Team |
| `team show UNKNOWN_NAME` | Deployed Member | 54.787 / 57.136 | 5 | Name refusal, no Execute in the isolated trace |
| `team list` | Deployed Member | 23.107 / 25.301 | 6 | Permission refusal |
| `team list` | Isolated coordinator | 11.979 / 12.674 | 0 | 1 connection, 2 RPCs |
| `team create` from a seated source | Isolated PG19 | 41.179 / 56.205 | 0 | 4 connections, 7 RPCs |
| `team rename` | Isolated PG19 | 12.421 / 13.610 | 0 | 1 connection, 2 RPCs |
| `team close` | Isolated PG19 | 22.440 / 27.102 | 0 | 1 connection, 2 RPCs. No human receipt wait |
| `node show` | Deployed login service | 18.297 / 20.086 | 0 | Independently timed launchctl print 1.814 / 2.140 |
| `node add` to approval prompt | Isolated PG19 | 25.378 / 27.324 | 0 | Ends at requester prompt; fixture cancels and does not install |
| `server node list` | Isolated PG19 | 14.242 / 14.847 | 0 | One local inventory request for this fixture; SQL below |
| `server node add` | Isolated PG19 | 74.735 / 77.804 | 0 | PTY code and phrase, two local admin requests |
| `server node cancel` | Isolated PG19 | 9.811 / 10.505 | 0 | One local admin request |
| `server node delete` | Isolated PG19 | 9.180 / 9.395 | 0 | One synthetic Node with no live seat |
| `setup --yes --agent codex` | Isolated home | 32.508 / 34.845 | 0 | Local skills and hooks |
| `skills install --agent codex` | Isolated home | 28.321 / 28.835 | 0 | Local installation on a fresh per-round home |
| `skills uninstall --agent codex` | Isolated home | 5.723 / 6.032 | 0 | Removal after install in the same round |
| `completion zsh` | Isolated home | 3.966 / 4.371 | 2 | Unsupported command diagnostic |

The version measurement bounds CLI startup plus its minimal output.
An explicit name miss was slower than an ID read on the deployed endpoint.
It took 8.766 / 10.134 ms and one RPC through the loopback fixture. The
exact copied-database name lookup returned zero rows within 0.010 ms p95.
This local test does not apportion the deployed difference between the
terminal proof, network transport, and Server preparation. A two-sample
reference outside the quiet window reached roughly 129 ms; that reference
does not meet the comparison conditions. Sources are
`apps/azami/src/main.rs:1715`, `apps/azami/src/formation_entry.rs:2046`,
and `packages/storage/src/ledger/member_entry.rs:529`.

For Server Node approval, the launch-to-code phase was 10.396 / 10.939 ms,
code-to-phrase was 28.707 / 28.986 ms, and phrase-to-exit was 28.465 /
30.116 ms. These phase percentiles do not add to the command percentile.
Each latter phase includes terminal handling, the local socket exchange
and the Server operation. The two stdin waits each use a 20 ms empty-read
interval. The fixture responds to prompts immediately and its command
total includes the PTY driver's startup. Sources are
`apps/azami/src/code_enrollment.rs:748`,
`apps/azami/src/worker_registration.rs:219`, and
`apps/server/src/enrollment_admin.rs:332`.

### PostgreSQL 19 reuse on one connection

For each statement, one session executed the same prepared statement
12 times in `plan_cache_mode=auto`. All four switched to a generic plan
on execution 6. The table gives execution time p50/p95 in milliseconds.
The conditions ledger contained 3,753 Events, 13 projected seats and one
active Team. This coverage is specific to the restored distribution.

| SQL statement | Executions 1–5 | Executions 6–12 | Rows |
| --- | ---: | ---: | ---: |
| Node inventory page | 5.916 / 6.734 | 5.687 / 5.761 | 8 |
| Committed history suffix | 0.009 / 0.016 | 0.007 / 0.009 | 1 |
| Seated exact lookup | 0.005 / 0.007 | 0.005 / 0.006 | 1 |
| Missing named Team snapshot | 0.005 / 0.010 | 0.005 / 0.009 | 0 |

Targets are `packages/storage/src/workers.rs:183`,
`packages/storage/src/ledger.rs:5924`,
`packages/storage/src/ledger/enrolled_seats.rs:516`, and
`packages/storage/src/ledger/member_entry.rs:529`. The
[serial plan samples](../fixtures/team-node-latency/evidence/plan-samples.tsv)
also give planning time and the generic/custom counters.

### Coverage limitations and stopped attempts

The running macOS login service and credential store were never changed.
Full successful `node add`, `node delete`, and full-machine `setup`
require an isolated macOS login domain for the installed build. A changed
HOME alone still selects the production launchd label.
See `apps/azami/src/main.rs:3374` and
`apps/azami/src/worker_service.rs:2279`. The reset form
`server node delete --all` is a recovery operation with separate
preconditions. This test covers deletion of one synthetic Node.
No native completion command was exposed. The completion probe measures
the typed refusal, and there is no completion generation timing.

Before the quiet window, an isolated Server initially refused a
configuration without its enrollment authority; the trial restarted with
a synthetic authority. An initial follow-on Team creation had a mismatched
formation, and a second setup reused an already reserved test digest.
The third restored database and the explicit matching Formation were used
to validate successful Team writes. The requester initially rejected a
self-signed leaf; separate CA and end-entity certificates corrected the
fixture trust chain. These attempts and all timing outside the shared
window are reference or stopped, outside threshold decisions.

The first requester series left four pending attempts from one source.
There were 4 observed prompts and 16 failures across 20 timed invocations.
The next series canceled the stale attempts through the private admin
endpoint between trials. It reused temporary homes and produced 16
observed prompts and 4 failures across 20 timed invocations, all four
errors at homes that had pending state from the first series. The
comparison with fresh homes supports that diagnosis, though the driver
did not preserve the individual rejection codes. The third series
allocated fresh homes, canceled the previous synthetic attempt outside
the timer and observed 20 of 20 prompts. The stopped series remain in
the evidence as `request-capacity.tsv` and `request-reused-home.tsv`;
their driver exit 96 is separate from a command's exit.

## Decision

Baseline recorded. There is no mandatory or yellow fix from the
completed measurements. Two lower-latency paths have specific candidates
if they regress. A Team follow-on still opens four connections for seven
RPCs; reuse the existing enrolled and shared Prepare/Execute connections
where the intended actor, credentials and selected context agree. Keep
the verified source and final seating check. For Server Node approval,
replace the terminal empty-read timer with cancellable readiness of the
existing PTY descriptor, retaining signal handling and terminal
restoration. Neither change was implemented.

## Revisit conditions

Repeat the same forms and load controls after changes affecting the CLI
entry routes or when p95 crosses 100 ms. In particular, use an isolated
macOS login domain for the uncovered complete service operations. If the
named refusal regresses, first measure Prepare on the deployed-shaped
HTTPS path and log database statement time in that fixture before deciding
which phase to change. The effect of provider delay and the actual
macOS service-manager durations cannot be generalized from loopback.

### Originals and cleanup

The [evidence checksums](../fixtures/team-node-latency/evidence/SHA256SUMS)
cover the public case rows, plan counts and console-free load summaries.
The restricted input dump SHA-256 is
`5c92d72147e3647c4c61128cacf41e415b8787f2c92a32461d6f974a0a51ec7a`.
The restricted plan output hashes are
`2cf10ade9cd18acaf87d79844d0a8d2b2654ed00f61cc7e71c04e4f845367547`
for the quiet run and
`f92ff72ecff9a25c0554f2f327bc545d6afb768a5052fb1855ea9a8536e1c290`
for the expanded reference run. The refused repeated Team setup log
hashes to `9a0f78f8fc148346f2c110175691da62e3f09eb45d2bd07391591e2cfe48ed8d`;
the stopped first admin preparation log hashes to
`8fc028a4c8b86e2b084110aa126da1191ab4b647b80ff3474c325f5f42b5b173`.
These contain local fixture paths or bind values and are retained in the
private evidence directory, outside Git.

Both fixture test gates closed, the isolated Server was stopped, the
disposable PG19 container was removed, and the isolated readiness
listener no longer responded. The original dump and private logs were
retained. No runtime resources remain reserved.

## Installed 4e47e7368 follow-up

Compare the same warm 20-sample forms and exit groups against the
first trial. Record load and compiler processes at both boundaries and
serialize timed cohorts through the shared runner. Use the live deployment
only for reads. Repeat writes on the analyzed PostgreSQL 19 copy, and
report read-only SQL for the destructive Node operation separately.
For the Picker, record process launch to the first Picker frame and
tab selection to the first populated (or explicitly empty) Teams frame.
Record plain-shell and unseated-pane outcomes separately from Member
and administrative results.
