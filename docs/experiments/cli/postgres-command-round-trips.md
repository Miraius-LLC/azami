+++
[[trials]]
date = "2026-12-24"
topic = "cli"
trial_kind = "latency"
title = "Count PostgreSQL and Server exchanges by CLI command"
status = "On hold"
reason = "The baseline identifies repeated ledger reads and closure polling. Candidate changes have not been measured."
anchor = "results"
revisit_when = "Measure the same seated and Operator command cases after changing closure notice completion or seating entry. Compare PostgreSQL exchanges and response correctness before elapsed time."
+++

# PostgreSQL round trips by CLI command

> Historical fixture source at `0f062f052`: [`docs/experiments/cli/fixtures/postgres-command-round-trips`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/fixtures/postgres-command-round-trips).

## Preregistration

Measure the 22 requested command forms with a fresh CLI process against one
disposable Azami Server and PostgreSQL 19. Use the latest develop revision at the
start of the measurement. This is a baseline census, with no product candidate
and no elapsed-time claim.

Use a seated coordinator and reviewer, a synthetic observed terminal host, and
the production request handlers. Use Operator authority for server node list
and for commands whose case requires an unseated caller. Keep literal payloads
and flags fixed. Give writes distinct command IDs and equivalent fresh
prerequisite state so that the measurement exercises the write rather than its
idempotent lookup. Exclude setup operations from the sample. Task wait uses an
already recorded Result and includes reading it.

Use one warm-up and 20 serial invocations per command. Record every successful or
failed invocation, with the same deadline. Distinguish PostgreSQL statements
from committed or rolled-back explicit transactions and from frontend protocol
synchronization exchanges. Count physical CLI-to-Server connections separately
from RPCs. Record post-office and Worker maintenance outside the foreground
command where attribution can be established. Flag ambiguous samples and keep
their evidence. Compare only matching routes with the December 16 data.

## Conditions

Baseline `4b9384db673021307485f154484d7fc4d5816b3e`; no product candidate.
The isolated Linux x86_64 host used 32 logical CPUs, Linux 7.3.6, Rust
1.100.1, Bun 1.5.0, debug binaries, and PostgreSQL 19.0. Sampling used the
shared heavy-check queue and serial CLI calls. The one-minute load was
1.23 at the start of the attributed cohort. Another independently
isolated fixture on the host exercised Server and Worker startup, so
these observations establish counts only, with no latency comparison.

The CLI and the fixture Server binary SHA-256 values are
`10f77bd6079a236af5fd3ac660f2aa233ba1d6e5313d78eb7592bd580b2a1f4f`
and `12b45d0ca9347aafb836932e8492d32f84731d52931fbfaec27f1b77021dc989`.
The fixture Server runs inside the latter binary with production RPC
handlers. The Worker and terminal observations are synthetic and
registered against the disposable Ledger. There is no real terminal input
or receipt from an agent. The Team under test has six roles and two
initial seats. The auxiliary Team for create and close has one role and
one seat. Task write submits a Result. Task wait reads that recorded
Result on the ready path. Message write sends to another seated Member of
the same Team. Message list selects `--sent`; Message read selects a
specific Message. The scenario uses an immutable Team ID where applicable.
The fixture reuses one running Server within each cohort. Completed writes
and auxiliary Teams can grow the Ledger across rounds, even though the
operation inputs and occupied-role forms stay equivalent. The first round
warms the same cases. Alternating rounds reverse the independent group.

The direct counter in [the probe](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/fixtures/postgres-command-round-trips/pg-wire.ts)
observes a simple Query or extended Sync and the corresponding
ReadyForQuery on the physical PostgreSQL connection. This is a
protocol exchange, independent of TCP packet boundaries. A prepared
statement can require a separate Sync before it executes. The
[temporary attribution in the disposable SQLx source](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/fixtures/postgres-command-round-trips/instrument.ts)
associates the RPC of origin with the backend PID, per-connection
ordinal and message kind. Each counted SQL statement matches both the
proxy's completed command and the server's `log_statement=all` output
for that PID. Count all SQL statements, including transaction control,
and report explicit BEGIN, COMMIT and ROLLBACK separately from SQLx's
implicit single-statement transactions. The command starts a new CLI
process and counts successful physical connections to the Server and
each outgoing RPC attempt, including Handshake. The database probe
uses plaintext loopback only and excludes PostgreSQL startup
authentication and the sample markers. No milliseconds were collected.

The [fixture samples](fixtures/postgres-command-round-trips/attributed-samples.tsv)
include the warm-up (round 00). The [checksums](fixtures/postgres-command-round-trips/SHA256SUMS)
cover the fixture and publishable numeric records. Server SQL, wire and
test-journal originals are retained privately because they contain
machine-local paths and deployment addresses. Use
[the original hashes](fixtures/postgres-command-round-trips/ORIGINAL-SHA256SUMS)
to request them from the project maintainers.

<a id="results"></a>

## Results

Both the 20-round interval cohort and the later 20-round RPC-attributed
cohort exited zero. For the latter, 420 measured calls succeeded and 20
`server node list` calls returned the same unknown-command diagnostic.
That command is absent from the
[Server CLI definition](../../../apps/cli/src/lib.rs#L309); its zeroes
show that parsing stopped before connecting. The table reports the
attributed 20 calls for each form. The range is the observed minimum
and maximum. Transaction counts are explicit transaction starts. The
sample journal separates commits and rollbacks.

| Command | SQL statements, including transaction control | Explicit transactions | PostgreSQL exchanges | Server connections | RPCs |
| --- | ---: | ---: | ---: | ---: | ---: |
| `member add` | 86–87 | 17 | 108–111 | 4 | 9 |
| `member delete` | 66–67 | 15 | 86–88 | 4 | 9 |
| `member list` | 9 | 2 | 12 | 1 | 2 |
| `member move` | 66 | 15 | 86–92 | 4 | 9 |
| `member show` | 15 | 3 | 20–22 | 1 | 2 |
| `message list` | 13 | 2 | 16–18 | 1 | 2 |
| `message read` | 12 | 2 | 15–18 | 1 | 2 |
| `message write` | 45 | 3 | 49–64 | 1 | 2 |
| `pane list` | 9 | 2 | 12–13 | 1 | 2 |
| `server node list` | 0 | 0 | 0 | 0 | 0 |
| `task cancel` | 21 | 3 | 25–31 | 1 | 2 |
| `task close` | 18 | 3 | 22 | 1 | 2 |
| `task create` | 20 | 2 | 23–24 | 1 | 2 |
| `task list` | 11 | 2 | 14–15 | 1 | 2 |
| `task read` | 18 | 4 | 23–24 | 1 | 2 |
| `task wait` | 22 | 5 | 28–29 | 1 | 4 |
| `task write` | 17 | 2 | 20–22 | 1 | 2 |
| `team close` | 383–397 | 55–57 | 445–466 | 1 | 2 |
| `team create` | 40 | 3 | 47–55 | 2 | 4 |
| `team list` | 9–10 | 2 | 12–13 | 1 | 2 |
| `team rename` | 17 | 2 | 20–25 | 1 | 2 |
| `team show` | 11 | 2 | 15–16 | 1 | 2 |

Seated Team, Member and Pane list retained the December 16 improvement
from [3 connections and 7 RPCs to 1 connection and 2 RPCs](team/seated-list-entry.md#results).
They now measure 12–13 PostgreSQL exchanges in this fixture. The
[December 16 census](startup/all-commands-census.md#results) counted SQLx
statements and used a different ledger size and revision. Its statement
counts and timings are distinct from the PostgreSQL exchange counts
above. The [earlier SQL budget](../../research/database-round-trips.md)
inferred exchanges from statements and transaction control. Here, for
example, Task list uses 11 statements and 14–15 exchanges because
statement preparation can add a protocol cycle.

The first attribution attempt stopped in warm-up at Team rename because
the fixture omitted the required command ID. With that fixture argument
supplied, the interval cohort completed. It captured unrelated
background work in the marked intervals. Four samples had activity
crossing an interval boundary. Member delete reached 205 exchanges in
that cohort, versus 86–88 inside the request path in the attributed
cohort. Preserve the
[interval-only samples](fixtures/postgres-command-round-trips/interval-samples.tsv)
as evidence of the distinction. One attributed close sample had
pipelining observed in its interval and one explicit rollback; the
table counts completed protocol cycles, which need not impose separate
serial network waits. Closure and seating RPCs can start background
delivery work. That separate work is outside the attributed counts.

## Decision

Keep this baseline. Areas worth checking next, in order of measured
cost:

1. **Team close with one unconfirmed notice.**
   [EndRun](../../../apps/server/src/run_commands.rs#L1872) enters the
   [per-recipient polling loop](../../../apps/server/src/workers/direct_delivery.rs#L165).
   [Each check opens a Ledger read transaction](../../../packages/storage/src/ledger/messages.rs#L2041).
   The 20 calls executed the notice lookup 964 times, around 48 per
   close, with 2 RPCs per call. With multiple unconfirmed recipients the
   inner loop performs a status read per recipient. Test one grouped
   status read first. Also compare a final check on receipt or deadline
   instead of polling SQL while an unchanged notice is waiting. Keep
   refusal behavior and the correct list of unconfirmed Roles.
2. **Member add, move and delete.**
   [Seating reads the picker and then applies its reviewed plan](../../../apps/cli/src/formation.rs#L4107).
   The measured route also performs discovery and credential exchange.
   The same worker-registration lookup ran 160 times in 20 calls of
   each form. The same indexed Ledger range statement ran 180 times
   for add and 160 times each for move and delete, across the 20 calls.
   Compare a shared seated preparation and commit using the existing
   [Formation entry](../../../apps/azami/src/formation_entry.rs) and
   reuse the scoped history within each authorization snapshot. Keep
   final revision and writer checks when the seat changes.
3. **Message write.**
   [Message preparation and submission](../../../packages/storage/src/ledger/messages.rs#L944)
   use 45 statements across 2 RPCs. The same
   [placement Event read](../../../packages/storage/src/ledger.rs#L5511)
   ran 80 times in 20 sends. Sender and recipient have distinct placement
   Events. Fetch each Event with its current seat inside the same
   transaction. Keep the writer's current-seat and
   eligibility checks, and compare cross-Team sends separately.

## Revisit conditions

Use the same invocation forms, fixture, 20-sample counts and metrics for
the next candidate. For Team close separately exercise an already
settled notice, one unconfirmed recipient and several unconfirmed
recipients. For seating, retain the correct result when a target changes
between preview and commit. Recheck the measured RPC and PostgreSQL
counts before making any latency claim. Platform and load dependence
of the ranges is unverified.
