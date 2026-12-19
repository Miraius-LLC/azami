+++
date = "2026-12-15"
topic = "storage"
trial_kind = "diagnosis"
title = "Count SQL operations before and after shared Formation command entry"
status = "On hold"
reason = "The candidate passed the counted one-Team and ten-Team fixtures with fewer exchanges. The fixed process matrices and ledger rollback passed. Simultaneous mixed Servers and backup recovery remain unchecked."
revisit_when = "Complete simultaneous mixed-Server and backup recovery checks. Preregister the off-host TLS comparison when a separate infrastructure team can provide isolated resources."
+++

# SQL counts for shared Formation command entry

## Preregistration

Compare the existing Member exchange to shared entry while keeping the
same successful command outputs, pinned authority, stored ledger effects,
delivery reservation, and no retries in the counted cohort. Baseline code
is `0e0fbf1` with the counting fixture, before changes to entry behavior.
Use the candidate's same counter and fixture. Count the whole real CLI
invocation, through both endpoint setup and command SQL.

Use the [PostgreSQL attribution plan](postgres-cli-round-trips.md#preregistration).
The application count is one per awaited SQLx query, plus explicit
transaction boundaries. On a successful explicit PostgreSQL transaction,
the logged COMMIT also accounts for the BEGIN queued by the driver.
Reject rollback or a changed command result in the successful fixture.
Count authentication and negotiation in entry, and keep authorization at
the command decision in the body. Pool pings, statement preparation, TLS,
reader renewal and Worker heartbeats remain separate. Keep the public CLI
command and HTTP/DB path in the test.

Run the one-Team fixture and the fixture with nine additional ended
Teams against independent disposable PostgreSQL 19 databases with the
same active Team, pre-seated fixture panes and fenced offer. Measure
successful Task create, report write and read, Task list, Member show,
seated and Operator Team show, and the first Task wait Result page.
The workload uses explicit Task targets and real report stdin, with
a known retained Result by the time report read and wait run. The
fixture should count one invocation per command per database. Repeat
on a reset database to investigate any difference before adjusting
an asserted budget. Record the raw count lines with checksums.
Accept only a reduction in the representative Member paths with
unchanged outcomes. Keep rejected, recovery and compatibility paths as
separate checks. No elapsed-time sample or latency claim is in scope.

## Conditions

This comparison uses the heavy-check queue on the arm64 macOS 27.2.1 check host,
Rust 1.100.1, an unoptimized test build, and a standalone PostgreSQL
19.0 instance on loopback. Timing and host contention are outside the
statement-count claim. Remote latency was not measured because the isolated
VM and PostgreSQL TLS measurement path were unavailable.

## Results

The serial fixture passed once for each cohort. The observed baseline
is identical with one and ten Teams.

| Command | Entry | Body | Total |
| --- | ---: | ---: | ---: |
| `task create` | 32 | 18 | 50 |
| `task write` | 32 | 13 | 45 |
| `task read` | 32 | 6 | 38 |
| `task list` | 32 | 3 | 35 |
| `member show` | 32 | 3 | 35 |
| Seated `team show` | 32 | 3 | 35 |
| Operator `team show` | 0 | 3 | 3 |
| `task wait`, first Result page | 32 | 6 | 38 |

The [one-Team](fixtures/shared-command-entry/baseline-one-team.txt) and
[ten-Team](fixtures/shared-command-entry/baseline-ten-teams.txt) count
lines both have SHA-256
`28ff17ddd84f100404b7616a4adfce780f11ffb88ab1278861e627deb06b200b`.
Each contains eight successful counts from the unmodified output lines.
The two cohorts' normalized CLI success markers are in
[baseline outcomes](fixtures/shared-command-entry/baseline-outcomes.txt).
SHA-256: `08d7cfee099e1870927e4eca18e9cb81cea0063bd711cd230c961c79cbed003e`.

The candidate passed the same two fixtures with these exact budgets:

| Command | Entry | Body | Total | Change |
| --- | ---: | ---: | ---: | ---: |
| `task create` | 6 | 17 | 23 | 50 → 23 |
| `task write` | 6 | 12 | 18 | 45 → 18 |
| `task read` | 6 | 14 | 20 | 38 → 20 |
| `task list` | 6 | 9 | 15 | 35 → 15 |
| `member show` | 6 | 9 | 15 | 35 → 15 |
| Seated `team show` | 6 | 9 | 15 | 35 → 15 |
| Operator `team show` | 0 | 3 | 3 | 3 → 3 |
| `task wait`, first Result page | 6 | 14 | 20 | 38 → 20 |

The [one-Team candidate](fixtures/shared-command-entry/candidate-one-team.txt)
and [ten-Team candidate](fixtures/shared-command-entry/candidate-ten-teams.txt)
have SHA-256
`b71d6fc4ca0c514a7bf57c645e3887bac2abece74818927dc0e2be471998e31c`.
The [candidate outcomes](fixtures/shared-command-entry/candidate-outcomes.txt)
have SHA-256
`4a1f8f4a376027542812fcb622f08610d30f2a40781bf22a696a5fed57e14379`.
The first candidate invocation completed all eight commands and triggered
the old exact budgets, before the revised budgets passed both cohorts.

Create measured 23 exchanges against the estimate of 12–14, and
Report write measured 18 against 11–13. Preparation is six exchanges
instead of four. The estimate budgeted BEGIN, advisory lock, a combined
authority read and COMMIT. The implementation looks up the Worker
before the fence and rereads its registration and the eligible placement
history in separate statements after acquiring the lock. The write body
takes 17 exchanges for create and 12 for Report, against 8–10 and 7–9.
Within that transaction, admission again reads registration and
placements separately. Command lookup checks both the command-range
table and the legacy Event index on a miss. The decision rereads current
Team history, applies Event activation checks and appends the Event and
command range. Fenced create also checks separate delivery gates and
appends registration and reservation Events. Report writes retained
content separately. Both paths still use exactly two transactions.

Excluded attempts: the first database setup failed before sampling
because the bundled `createdb` could not load its `libpq` symbol.
A concurrent fixture invocation produced a mismatched count and a
setup timeout. The serial fixture uses the matching Homebrew client
tools and runs one CLI invocation at a time.

A mutation check temporarily added one awaited Worker registration
lookup per Member authentication. The real `task create` path rose
from 32 to 34 ordinary statements (one at negotiation and one at the
command). The exact budget rejected it. The extra query is removed
from the baseline.

The disposable real-process SQLite comparison used Homebrew v0.0.2,
the clean `ad501e9` development binary, and the candidate. The current
CLI used the preceding path against `ad501e9` and matched its seated
`member show` output except for the advancing observation age. The
`ad501e9` CLI returned the same seated view against the candidate
Server. Homebrew v0.0.2 lacks Member discovery. The candidate and
`ad501e9` CLI both reported the existing incompatibility there, and
the candidate Operator status agreed with the release CLI on the Team
ID, formation, seat count, Task counts, end state, and Ledger sequence.
Invalid Worker credentials were rejected in all three configurations.

### Pinned CLI, Server and Worker matrix and rollback

The preceding clean build was
`ad501e97238e8d98a1b5ddcb8c5af07a56f2dd18`, SHA-256
`c5548a876fc31b8d2ff2f534f1c7d07b707cccd22afe02dd6701d7fd5072fcd2`.
The candidate clean build was
`b4d5de17b167a6cda998dcb5e12c81b1b4542cac`, SHA-256
`fc53544d8a5c011a475a9b8f87421cb7b1414aa4c1b60b21f1202f94e9491202`.
Each cell used real CLI, Server and Worker processes, a fresh local
database, an isolated configuration and a fixture Herdr socket. The
Worker published two pane observations. There was no native agent to
receive input, so the Worker deferred delivery while the CLI wrote
and read a fixture Report.

All eight cells on each backend returned the expected Task ID,
Report ID, assignee and exact retained body. A loopback trace recorded
only known RPC paths. Both candidate CLI and candidate Server were
needed for shared execution. Candidate CLI against the preceding
Server attempted Prepare and used the preceding credential and command
routes. The preceding CLI always used those routes.

Both paths rejected the coordinator's attempt to report on the
reviewer's Task. In the six legacy cells the CLI reported
`team_actor_required` (exit 6). In the two shared-entry cells it
reported `client_server_error_unknown` (exit 14), regardless of
Worker version. The preceding application policy rejects the actor
before appending. Shared entry reaches the fenced domain transition,
where `AssigneeRequired` becomes `LedgerError::InvalidEvent` and is
reported as an internal failure. The authorized write that followed
recorded exactly one Report. Both matrix tests fail their final
diagnostic parity assertion after running every cell and rollback.

With all processes on the candidate, the fixture stopped the Worker
and Server and started the preceding Server on the same database
without restoring a backup. The preceding CLI and Worker read the
exact Report response and replayed the same Report Command ID with
the original body. The decoded Team history, including Event versions
and identities, matched before and after the replay. These checks
passed on both engines. Raw database bytes, simultaneous mixed Servers,
and backup restoration were outside this trial.

[Normalized matrix output](fixtures/shared-command-entry/process-matrix.txt)
uses `0` for the preceding build and `1` for the candidate.
SHA-256: `bb5c984079f96c04dac88ed8b2d155f460dfcb3e67c21ef4d3bde14516f9fa17`.

The following command is for the historical checkout used in this trial.
For current verification, see the [Ledger cutover restore tests](../../development.md#rehearse-restoring-both-sides-of-the-ledger-cutover).

To reproduce, set `AZAMI_TEST_COMPAT_DEVELOP` and
`AZAMI_TEST_COMPAT_CANDIDATE` to the two pinned executables and run
`cargo test --locked -p azami --test shared_entry_compat process_matrix_and_rollback -- --ignored --nocapture --test-threads=1`.
For PostgreSQL, use eight fresh databases named
`shared_entry_matrix_0` through `shared_entry_matrix_7`. Set
`AZAMI_TEST_POSTGRES_DISPOSABLE=1` and
`AZAMI_TEST_POSTGRES_SHARED_ENTRY_MATRIX_URL` to the disposable database
URL with `/shared_entry_matrix_` as the database-name prefix.

### Rerun after the diagnostic and reconciliation fixes

The new clean candidate `7fcb984ef84a3e5ae3ebb077aba29cffb06642bb`
had SHA-256
`201e67f89833098502ad6ad9c7719e92e9f39684a656ec62a9095673989ae1c6`.
The same preceding build and all eight configurations on each
backend passed. Shared and legacy paths now return
`team_actor_required` for the wrong-seat report. Starting the
preceding Server on the candidate database again preserved the
Report response and Command ID replay on both backends.
See the [fixed matrix output](fixtures/shared-command-entry/fixed-process-matrix.txt),
SHA-256 `eb8aee58b17082827be87e541426a3f014dc4a221e1cc811c75a573852a24220`.

The database completion fixture injected a lost acknowledgement
after the actual SQLite or PostgreSQL commit, at the storage
boundary, while letting the HTTP reply reach its caller. Each
database retained the Report. Both an explicit retry and a
lookup-only retry found the original Report without another Event.
A changed Report in lookup-only preparation returned the command
conflict. A separate client test checked the typed outcome at RPC
receipt and refused reader renewal before opening a replacement
reader when the placement Event changed.

### Active Teams and continuation page

A separate cohort kept three Teams active on the same observed panes.
Unscoped `member show` returned all three contexts and took 23
exchanges (6 prepare, 17 body) instead of 15 for one active context.
The other explicitly scoped commands retained their previous budgets.
A Task with 50 Progress reports followed by one Result took 29
exchanges through `task wait`, compared with 20 for a Result on the
first page. The continued nonempty page added nine exchanges.
The fixture initially seeded 101 reports and visited three pages
(38 exchanges). The guard uses 51 reports to exercise one continuation.

[Active cohort counts](fixtures/shared-command-entry/active-team-counts.txt)
have SHA-256 `e88078996be362ef0020c5126081c6b81f354ece5e25a0fec7762a3d21a22ebf`.
The exact count test covers all three cohorts using independent
disposable PostgreSQL databases.

### Develop merge verification

The one-Team count test initially failed (exit 101) after merging the
delivery diagnostics from `db96359f`. Task create used 24 exchanges because
fenced offer selection and validation each checked the same Event version.
The merge `f60441c0` records the successful check in the transaction's
existing set of verified kinds so validation reuses it. It preserves the
version gate and the exact test expectations.

The rerun passed (exit 0) on three clean PostgreSQL 19 databases on loopback.
Task create used 23 exchanges, write 18, read and the first wait page 20,
and list, one-context member show, and seated team show 15 each. Operator
team show used 3. Three-context member show used 23, and a wait including
one continuation page used 29. The [captured SQL counts](fixtures/shared-command-entry/develop-merge-counts.txt)
have SHA-256 `50aa8738fddaabadc75a377d69d2f5b4fc69f9eb0914f90dcbff1063cca011a4`.
No elapsed-time sample was taken.

### Writer occupancy with long histories

Without a Team selector, preparation streams the Event rows for every
Team, including ended Teams, and replays each history before checking
seat eligibility. The writer fence stays held across the fetch, decoding
and replay. This scan is one counted SQL exchange, so the exchange
budget cannot detect growing row volume. For example, ten Teams with
10,000 Events each require about 100,000 Event rows during one
unscoped preparation. A fresh write with an omitted Team repeats that
scan during admission and reads the selected Team's history again for
the decision. In this example that is about 210,000 row reads across
two separate writer acquisitions. These are estimates from the query
and replay path. Lock duration was not measured. It depends on row
size, transfer time and replay cost, so the SQL count does not give an
elapsed-time bound.

## Decision

Keep the exact measured budgets as regression checks. The count results
support the shared-entry path, and both process matrices and ledger
rollback passed with the fixed candidate. Remaining qualification
includes simultaneous mixed Servers and separate backup recovery.

## Revisit conditions

Complete the remaining mixed-Server and backup recovery checks. Repeat
the count fixture when protected authority reads or command SQL change.
Preregister the isolated off-host comparison before making a latency claim.
