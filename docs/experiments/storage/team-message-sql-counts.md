+++
date = "2026-12-15"
topic = "storage"
trial_kind = "diagnosis"
title = "Count private Team Message storage exchanges"
status = "On hold"
reason = "Writer-fenced Message entry reduced cross-Node CLI write from 77 to 63 SQL exchanges, exact read from 41 to 33, and lookup from 42 to 34. Writer occupancy remains unmeasured."
revisit_when = "Measure writer occupancy in a separate controlled trial if the count or operational evidence warrants it."
+++

# Private Team Message storage exchanges

## Preregistration

Count awaited SQL statements plus explicit transaction boundaries in the
immutable-ID storage slice. Include the PostgreSQL advisory writer lock.
Exclude migration, pool checks outside transactions, statement preparation,
rollback paths, and test setup. Classify successful transactions by their
operation-specific SQL. Use the storage contract in
`packages/storage/src/ledger/messages/tests.rs` and confirm its outcomes
before reporting counts. Do not infer timing from counts.

## Conditions

One isolated PostgreSQL 19.0 installation on loopback on the arm64 macOS
development machine. Use the test profile and the disposable, newly migrated
schema with two Teams under one Operator on two Workers and a foreign Team.
Enable PostgreSQL statement logging for the fixture with bind parameter
values disabled. Count `statement` and `execute` records between BEGIN
and COMMIT per PostgreSQL process. Group by the distinguishing statements
for preparation, submission, reads, receipt and preparation lookup, sealing,
and cleanup. Aborted transactions are excluded. Baseline `67cc2684` has
no Message write or read. Candidate `a6156fb` adds the storage entries in
`packages/storage/src/ledger/messages.rs`. CPU allocations and host load
were not sampled.

## Results

| Operation | SQL exchanges | Committed transactions |
| --- | ---: | ---: |
| Prepare within a Team | 9 | 2 |
| Prepare across Teams | 10 | 38 |
| Submit within a Team | 20 | 2 |
| Submit across Teams | 21 | 26 |
| Read exact Message or inbox page | 7 | 12 |
| Lookup recorded outcome or replay submission | 6 | 4 |
| Lookup through the preparation table | 8 | 4 |
| Seal an open preparation | 7 | 4 |
| Sweep one preparation and three bodies | 11 | 1 |

The [statement tally](fixtures/team-message-sql-counts.txt) contains
only operation counts. Its SHA-256 is
`2a5a042825879d835897b6a5326330ef954e3ca9cd7586e4295124c1087b7deb`.
No paired change, A/A timing sample, or full CLI invocation was measured.

## Decision

Keep the counts as an initial storage baseline. They describe SQL operation
shape for this fixture and do not establish latency or writer occupancy.
The SQLite and PostgreSQL correctness contracts passed independently of
counting. CLI, protocol, and native notice registration are separate.

## Revisit conditions

Use the same successful immutable-ID cases on two Teams after wiring the
real CLI and scope discovery. Compare storage and full invocation counts
separately, and explain any storage count change that adds dependency stages.
Register a separate timing trial before making a latency or lock-occupancy
claim. The test fixture's application counts have no hardware timing input.

## Cross-Node CLI follow-up

Run `postgres_coordinators_discover_send_and_read_a_private_team_message` in
`apps/azami/tests/cli_smoke.rs` against a fresh disposable PostgreSQL 19 database.
The fixture uses two Teams under one Operator and separate Worker credentials
and observations. It counts SQLx statements within the CLI's server requests
plus two transaction boundaries for each observed commit. Background Worker
heartbeats, native input handling, setup, and the Server restart are outside
the counted invocations. The fixture performs a native socket handoff after
restart and deliberately receives no native acknowledgement before lookup.

| Invocation | Entry exchanges | Other RPC exchanges | Total |
| --- | ---: | ---: | ---: |
| `azami team list` | 32 | 5 | 37 |
| `azami message write TEAM_ID --team=SOURCE_TEAM_ID` | 32 | 45 | 77 |
| `azami message read MESSAGE_ID --team=RECIPIENT_TEAM_ID` | 29 | 12 | 41 |
| `azami message write --team=SOURCE_TEAM_ID --command-id=COMMAND_ID </dev/null` | 29 | 13 | 42 |

Both PostgreSQL runs completed and reported the same counts. The SQLite
fixture exercised the same behavior without counting database exchanges.
These figures include RPC authorization and CLI discovery and are separate
from the storage-only baseline. No timing or writer occupancy was measured.

## Writer-fenced entry follow-up

On 2026-12-15, repeat the CLI fixture at
`apps/azami/tests/cli_smoke.rs:3736` against fresh PostgreSQL 19.0 storage on
arm64 macOS. The comparison changes Message admission from separate ledger
reads to authorization and placement checks in the operation's writer
transaction. It preserves the two endpoint bindings and the same-ID lookup.
The candidate also retries pre-input notice failures. Background notice
processing remains outside the SQL counts. CPU range, allocation, and load
were not measured.

| Invocation | Baseline `85f465e1` | Candidate `d46eeec3` | Difference |
| --- | ---: | ---: | ---: |
| Team list | 37 | 37 | 0 |
| Message write | 77 | 63 | −14 |
| Exact Message read | 41 | 33 | −8 |
| Same-ID Message lookup | 42 | 34 | −8 |

The baseline records two matching runs above. The candidate records one
PostgreSQL run and one SQLite correctness run. A candidate A/A run, latency,
and writer occupancy were not measured. These counts apply to this fixture.
The [counter output](fixtures/team-message-writer-fence-counts.txt) is
normalized by invocation and has SHA-256
`b56758e5253db56437606e9db52ad2ecf447afb474c36d9c23411198e935b62c`.

Keep the writer-fenced checks. They preserve the authorization outcomes and
reduce completed SQL exchanges. Leave the occupancy question on hold. Reuse
the same topology and write entry point in a separate trial if a reproducible
writer-queue delay is reported. Register an occupancy threshold and sampling
plan before collecting timing data.
