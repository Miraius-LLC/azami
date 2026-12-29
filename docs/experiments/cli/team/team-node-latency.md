+++
date = "2026-12-24"
topic = "cli"
trial_kind = "latency"
title = "Installed Team, Node and local CLI latency"
status = "On hold"
reason = "The 48 matched forms had one p95 slowdown and stayed under 100 ms; a separate missing-ID diagnostic reached 134 ms p95."
revisit_when = "Use the same installed command, fixture and thresholds after a candidate change."
+++

# Installed Team, Node and local CLI latency

> Historical fixture source at `0f062f052`: [`docs/experiments/cli/fixtures/team-node-latency`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/fixtures/team-node-latency).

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

### Follow-up conditions

The clean installed arm64 release reported
`4e47e7368a0d6b0cf3d171dfa91731a46ebb9bff`. Its SHA-256 was
`ad70c7e81d90667efe78ed45c7ed2f024d2cf02af8d8403b303a11d176e3d9e3`.
The stopped dump had SHA-256
`5c92d72147e3647c4c61128cacf41e415b8787f2c92a32461d6f974a0a51ec7a`.
The independent PostgreSQL 19 restorations were analyzed. The SQL
comparison used six registrations, 13 seats and 3,753 Events. The
installed binary provided the CLI and the measured Server/Worker.
The previous harness binary supplied the same Team and Node fixtures.

The follow-up ran from 17:44 to 17:48 JST. One-minute load across the
recorded boundaries ranged from 1.42 to 1.71. There were zero compiler
or nextest processes at the boundaries of the earlier live CLI and shell
cohorts. One separate nextest process was visible during the Picker and
isolated cohorts, with no cargo build or rustc process observed. The
scope of that overlap is unknown. These were operational measurements
under light load without a dedicated quiet interval. The measurement
cohorts were serialized. Two warm-ups were omitted per form.

A new Herdr shell pane supplied an unseated source. The plain shell
control removed Herdr and agent session variables and kept the same
login configuration. The stock installed Picker ran in a 100×29 PTY,
with launch context naming the genuine seated or unseated source pane.
The driver timed the first frame and verified the selected Teams row
after switching tabs. The output also records a rendered refusal with
status 1. The popup itself exited normally after Q. The first driver
trial missed the painted frame or warning; it is excluded from the warm
distributions. The deployed administrative list reached the local
configuration check. Its measured command exit was 78.

### Follow-up results

[Comparison and exit groups](../fixtures/team-node-latency/evidence/follow-up-4e47/comparison.tsv)
contains 70 CLI and Picker forms (1,400 warm samples), plus phase and SQL
components. Maximum command p95 was 74.206 ms. The comparison includes
the old median and p95 where the entry point and exit group match.
Picker figures are end-to-end through rendering. Each row below
contains 20 observations of the indicated result. Values are median /
p95 in milliseconds.

| Entry point | Scope | Result | Prior | Installed 4e47e7368 |
| --- | --- | --- | ---: | ---: |
| `team show` | Deployed seated Member | Exit 0 | 23.385 / 24.708 | 20.494 / 24.280 |
| `team list` | Deployed seated Member | Exit 6 | 23.107 / 25.301 | 21.397 / 24.884 |
| `member list` | Deployed seated Member | Exit 0 | — | 21.320 / 24.091 |
| `team list` | Unseated Herdr pane | Exit 15 | — | 4.715 / 4.829 |
| `member list` | Unseated Herdr pane | Exit 15 | — | 4.687 / 5.204 |
| `team list` | Plain shell control | Exit 15 | — | 3.663 / 3.802 |
| `member list` | Plain shell control | Exit 15 | — | 3.664 / 3.888 |
| Picker first frame | Deployed seated source | Rendered | — | 11.665 / 12.793 |
| Picker Teams tab to first row | Deployed seated source | Rendered | — | 14.137 / 23.584 |
| Picker Teams tab to warning | Unseated shell pane | Source unavailable | — | 3.878 / 4.248 |
| `server node list` | Deployed client machine | Exit 78 | — | 3.849 / 4.072 |
| `server node list` | Isolated PG19, local admin | Exit 0 | 14.242 / 14.847 | 8.704 / 9.241 |
| `server node delete` | Isolated PG19, full revocation | Exit 0 | 9.180 / 9.395 | 8.400 / 9.520 |
| `server node add` | Isolated PG19, PTY approval | Exit 0 | 74.735 / 77.804 | 73.383 / 74.206 |

A user launching the seated Picker and switching at its first frame saw
the first Team row in 25.903 / 37.653 ms. The tab-only maximum was
81.139 ms. The shell denials were `client_member_credential_rejected`
before the enrolled read. [The CLI requires a bound caller before
issuing that query](../../../../apps/azami/src/main.rs#L2595).
The measured Picker used [the launching pane as the directory
source](https://github.com/Miraius-LLC/azami/blob/8c113febfe2abf9a5fa2c9a7b9ade424992444ea/apps/azami/src/herdr_picker.rs#L991-L1012). Its successful
Team tab read went to the deployed Server. The missing local
administrative config provides no measurement of the deployed admin
operation. The successful inventory row is from the installed Server's
local admin socket on the copy.

The revocation SQL below is the read inside **Server** Node revocation.
The separate [local `node delete` command](../../../../apps/azami/src/worker_registration.rs#L16)
reads a saved origin and the service definition before removing the
local Worker. It has no read-only invocation. The read-only `node show`
and launchctl print proxies measured 17.800 / 19.688 and 2.109 / 2.382 ms.
Full local deletion and enrollment still require an isolated login
domain. The Node requester measured through the approval prompt.

| Exact SQL lookup, same PG19 copy | Before p50 / p95 (ms) | 4e47e7368 p50 / p95 (ms) |
| --- | ---: | ---: |
| Local admin inventory | 5.633 / 6.986 | 0.671 / 0.852 |
| Revocation coordinator seats, read only | 5.493 / 5.621 | 0.639 / 0.663 |
| Registered Node's Team directory | 1,170.091 / 1,177.250 | 0.180 / 0.217 |

The historical 1.8 s was the last SQL lookup in a separate restored
database run described in [the Server experiment](../../server/current-recovery-contention.md#node-directory-and-local-administration).
This repeat used the same statements at the earlier and current
checkout with one PostgreSQL connection and 20 alternating pairs.
Both arms matched ordered results, with four inventory rows, one
revocation row and zero enrolled directory rows. The current arm's
first five and subsequent 15 executions averaged 0.729 / 0.688 ms for
inventory, 0.633 / 0.645 ms for revocation, and 0.172 / 0.190 ms for the
enrolled directory. Every current SQL execution remained below 1 ms.
The SQL component excludes CLI startup, RPC transport, and commit.

The [follow-up evidence directory](../fixtures/team-node-latency/evidence/follow-up-4e47/)
contains the sanitized samples, interrupted driver trials, and boundary
load measurements. The comparison SHA-256 is
`40b039ad9c87a78345ea5bbea11b90c3644d26662a6aab18af438be748b79fb0`.

### Follow-up decision

No timed current form reached the 500 ms mandatory line or the 100 ms
p95 investigation line. Keep the access refusals visible as a separate
finding. Successful plain-shell directory use and real administrative
latency remain unmeasured. A latency figure for the refusal cannot
stand in for either result.

### Follow-up revisit conditions

Measure successful plain-terminal directory listing if the product
adds a supported authority for that context. Use a read-only invocation
on the deployed administrative host to complete the observed inventory
map when that access is available. Keep local service removal on an
isolated OS login.

## Installed 0e1ec79da follow-up

### Preregistration

Repeat the 48 forms from the earlier live and local cohorts, using the
same invocation, arguments, seat, private local home and exit grouping.
Take 20 warm samples after two warm-ups, serially under the shared
heavy-check runner. Record load and tests or compilers at both boundaries.
Flag a slowdown when either the median or p95 grows by both 20% and 10 ms
relative to the matched 4e47e7368 form and exit. Also retain the existing
100 ms p95 and 500 ms p50 or p95 lines. A changed exit has its own row.

Measure Message output and sent-list reads, Node enrollment through the
approval prompt, and Task guidance separately. Keep deployed operations
read-only and exercise Message writes and Node enrollment against
analyzed PostgreSQL 19 copies of the same stopped dump. Supplemental
forms without a matching 4e47e7368 sample have no paired result.

### Conditions

The installed clean arm64 binary reported `0e1ec79da1afc9017695f9c45546dd89c948ad09`
and had SHA-256 `a64f1a2e63f240a3872ae7e5264ab8c65cb2136d853ffb33acc6511ed94e460d`.
The live and local cohorts ran at 18:48–18:49 JST after the other
workspace check finished. The supplemental cohorts ran through 18:54.
One-minute load at the recorded boundaries ranged from 1.11 to 2.67.
Each boundary check observed zero cargo, rustc or nextest processes.
Four independent restorations of the earlier stopped dump supplied the
Node administration, connected Message, Team comparison and offline
Message fixtures. Each restoration ran ANALYZE. Timed CLI, Server and
Worker processes used the installed version. The Node setup harness was
the same as the 4e47e7368 trial. The earlier credentials and state of the
running deployment were used for live reads only.

The offline cohort seated the recipient on a registered, disconnected
fixture Worker, with the sender still connected. It checked pending
delivery and the `worker_offline` reason in each write response and both
sent lists. The reply cohort read a fixture Message and used the exact
sender ID as the new destination. The Task refusal supplied a Command ID
without a Task and checked the resulting `task write --help` guidance.
Node add measured the requester through the approval prompt; the
separate administrator measurement completed on isolated PG19.

### Results

All 48 matched CLI forms retained their earlier exit group. The 960
warm samples had one matched slowdown at the preregistered cutoff.
For the missing Team name, p95 went from 58.016 to 72.190 ms
(+14.174 ms, +24.4%). The median went from 54.094 to 63.985 ms
(+9.891 ms, +18.3%). The prior and current exit was 5 with
`team_name_not_found`. The maximum p95 across the 48 main forms was
72.190 ms. No main form crossed 100 ms p95 or 500 ms p50 or p95.
All table rows below have 20 warm samples each. Times are p50 / p95 in
milliseconds.

| Form | Environment | Exit | 4e47e7368 | 0e1ec79da | Counted transport |
| --- | --- | ---: | ---: | ---: | --- |
| `--version` | Local | 0 | 3.627 / 4.401 | 3.541 / 3.727 | No connection |
| Team show, seated | Deployed | 0 | 20.494 / 24.280 | 23.163 / 27.522 | — |
| Team show, missing name | Deployed | 5 | 54.094 / 58.016 | 63.985 / 72.190 | — |
| Team show, missing name | Isolated PG19 | 5 | 8.515 / 9.414 | 8.100 / 8.676 | 1 connection, 1 RPC |
| Message reply to sender | Isolated PG19, connected | 0 | — | 19.458 / 22.302 | 1 connection, 3 RPCs |
| Message write | Isolated PG19, offline recipient | 0 | — | 20.082 / 25.707 | 1 connection, 3 RPCs |
| Message list | Isolated PG19, offline recipient | 0 | — | 10.888 / 12.034 | 1 connection, 2 RPCs |
| Message list, undelivered | Isolated PG19, offline recipient | 0 | — | 10.779 / 11.561 | 1 connection, 2 RPCs |
| Message list | Deployed | 0 | — | 24.532 / 59.861 | — |
| Message list, undelivered | Deployed | 0 | — | 24.512 / 67.070 | — |
| Message write, Command ID lookup | Deployed | 0 | — | 22.793 / 58.691 | — |
| Node add, through approval prompt | Isolated PG19 | 0 | 24.039 / 25.642 | 23.749 / 25.784 | Prompt boundary |
| Server Node add, full approval | Isolated PG19 | 0 | 73.383 / 74.206 | 73.341 / 74.984 | 2 local admin requests |
| Task write, Command ID without Task | Local validation in isolated fixture | 2 | — | 4.429 / 4.681 | No connection |
| Task read, invalid ID | Local validation in deployed CLI | 2 | — | 3.893 / 4.442 | — |

The Node administrator's p95 split was 10.203 ms to the code prompt,
28.821 ms for preview, and 28.519 ms from the approval phrase to exit.
These separately ranked phase values do not sum to the operation p95.
On the earlier 8c113feb deployment, Message list, undelivered list and
Command ID lookup had p50/p95 values of 20.63/47.65, 21.30/25.29 and
20.44/50.51 ms respectively. These are historical context from a
different live Ledger state and 40 samples per form.
[Message and Member survey](../message/message-and-member-latency-survey.md#results)

In a separate current-version diagnostic, the missing name repeated at
71.119 / 74.668 ms. A nonexistent immutable ID reached 75.010 / 134.145 ms,
so that additional refusal crossed the 100 ms p95 line. In that same
diagnostic the existing exact ID took 42.099 / 64.785 ms, compared with
22.736 / 33.653 ms in the main cohort. Local startup was stable and the
isolated missing-name route stayed below its earlier value with one
Prepare RPC. The Server refuses the name after selecting matching
seats. A missing immutable ID can also take the enrolled directory
fallback after a failed seat lookup. The live samples do not distinguish
caller observation, transport and Server time. The known-ID drift
limits attribution of either live tail to the name or ID implementation.
[Name selection](../../../../apps/server/src/workers/formation_entry.rs#L460) · [CLI fallback](../../../../apps/azami/src/main.rs#L1745)

The sanitized [comparison](../fixtures/team-node-latency/evidence/follow-up-0e1e/comparison.tsv)
has SHA-256 `9cbfb309797e682c5acd324ed2e40f544daee8c38e6e5a7832276a6db3232d0f`.
The same directory contains sample and load records. The four isolated
fixture runs all exited 0. Expected refusal exit codes remain in the
sample rows.

### Decision and revisit conditions

Keep the missing-name slowdown and the diagnostic missing-ID tail on
the latency map. A further comparison needs paired live samples and
timestamps around caller verification, Prepare, and any enrolled
directory fallback. The offline Message fixture shows the new reason
without an extra transport call in the measured invocation. Full local
Node enrollment and service teardown still require a separate login
domain.
