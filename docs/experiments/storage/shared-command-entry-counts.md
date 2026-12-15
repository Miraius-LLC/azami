+++
date = "2026-12-15"
topic = "storage"
trial_kind = "diagnosis"
title = "Count SQL operations before and after shared Formation command entry"
status = "On hold"
reason = "The candidate passed the counted one-Team and ten-Team fixtures with fewer exchanges. Mixed-version and recovery verification govern adoption."
revisit_when = "Complete the mixed-version and recovery matrix, then compare latency on the preregistered off-host TLS path."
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

This comparison uses the mini heavy-check queue on arm64 macOS 27.2.1,
Rust 1.100.1, an unoptimized test build, and a standalone PostgreSQL
19.0 instance on loopback. Timing and host contention are outside the
statement-count claim. The remote TLS trial remains separate.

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

The measured write paths take two transactions each. They exceed the
design's 12–14 and 11–13 exchange estimates because admission separately
verifies Worker registration and the eligible placement set under the
writer fence, and command replay, Event activation, and fenced delivery
still issue their own statements. Reads retain fenced proof admission
and authorize data inside the read snapshots, including a separate
authority check when fetching retained Report bodies. These fixtures
count successful first attempts only. They provide no new latency,
volume or lock occupancy measurement.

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

## Decision

Keep the exact measured budgets as regression checks. The count results
support the shared-entry path. Adoption remains on hold until the
mixed-version and recovery checks pass.

## Revisit conditions

Complete the mixed-version and recovery checks. Repeat the fixture when
the protected authority reads or the command's SQL change, and use the
separately preregistered off-host test before making a latency claim.
