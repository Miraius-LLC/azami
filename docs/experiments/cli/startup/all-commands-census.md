+++
[[trials]]
date = "2026-12-16"
topic = "cli"
trial_kind = "latency"
title = "Census of CLI command latency and ledger work"
status = "On hold"
reason = "The census ranks the measured paths and identifies which grow with Team history. Candidate changes have not been tested."
anchor = "results"
revisit_when = "Compare a shared entry or fewer full-history replays with the same command cases and sealed baseline cohorts. Keep the authorization and commit checks."

[[trials]]
date = "2026-12-16"
topic = "cli"
trial_kind = "latency"
title = "Start the initial CLI census database"
status = "Stopped"
reason = "The unpacked PostgreSQL client could not link against the installed libpq. No timed command ran."
anchor = "stopped-fixtures"
revisit_when = "Repeat the 5,900-Event qualification with a working compatible PostgreSQL client and verify successful seeding."

[[trials]]
date = "2026-12-16"
topic = "cli"
trial_kind = "latency"
title = "Qualify the initial CLI census terminal fixture"
status = "Stopped"
reason = "The disposable terminal assertion stopped the fixture after 25 warm-up commands."
anchor = "stopped-fixtures"
revisit_when = "Repeat the same 5,900-Event fixture with its own disposable PTY and verify Worker pairing exits successfully without exposing its input or output."

[[trials]]
date = "2026-12-16"
topic = "cli"
trial_kind = "latency"
title = "Collect CLI census with only the range history probe"
status = "On hold"
reason = "The first four cohorts completed, but the range probe missed histories from streaming reads. The expanded census supersedes these history counts."
anchor = "range-only"
revisit_when = "Use the expanded history probes and compare the same command cases. The range-only cohort is retained for its original timings and other counts."
+++

# CLI command latency and ledger work

> Historical fixture source at `0f062f052`: [`docs/experiments/cli/fixtures/all-commands-census`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/fixtures/all-commands-census), [`docs/experiments/storage/fixtures/idle-history`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/storage/fixtures/idle-history).

## Preregistration

Use revision `ec282484`, a release CLI and Server built together, and
the [idle-history fixture](../../storage/fixtures/idle-history/README.md)
with disposable PostgreSQL 19, three connected Worker streams, 24
registrations per Node, and synthetic pane observations. The fixture's
revision and committed source are the input specification. Record
executable and fixture digests, OS, core count, toolchain, and load at
the start and end. Use loopback HTTP and PostgreSQL TCP, a fresh
database for each cohort, and warmed services with a fresh CLI process
per sample. Run through the shared resource queue without reserving a
quiet window. Use no production service or settings.

Enumerate every compiled leaf from
[`command_definition`](../../../../apps/cli/src/lib.rs#L95), including
hidden leaves. Aliases share a canonical leaf. Record each path,
exact synthetic arguments or exclusion reason, and distinguish
materially different forms such as Message status and send. Lifecycle
commands without a comparable finite CLI completion point, and paths
requiring an external host or service-manager side effect, are to be
listed with their specific reason when the fixture cannot provide them.
Use `--version` as the process-only control.

Measure one warm-up and 12 serial timed invocations per case and
history size. Interleave cases in forward and reverse order across
rounds. Use target Event counts of 5,900, 11,800, and 23,600 in
base/half/double/base order, keeping role and registration counts
fixed. Seed prerequisite state outside the timer; vary distinct IDs
for writes and record whether they affect fixture size. The two base
cohorts establish A/A variation. Keep failures with their exit and
fixed error codes. Exclude unsuccessful invocations from successful
latency statistics. Do not infer tails from these samples.

The primary result is median and maximum elapsed process time, sorted
by the first base cohort. Count successful API connections, RPC
attempts, the foreground SQL statements reported by SQLx, full Team
history reads and PostgreSQL ledger writer-lock acquisitions. Attribute
Server events by a synthetic request label so Worker maintenance and
fixture setup do not appear as foreground commands. Retain a repeatable
marker for full history reads and row counts. Mark time as history-size
sensitive only for a monotonic median change beyond base-cohort
variation; report growing history work separately when timing is
inconclusive. Stop a cohort on fixture infrastructure failure, record
partial data and identify the missing conditions. There is no product
candidate or adoption threshold in this census. Rank up to five next
measurements or optimizations by repeatable cost and shared reach.

## Conditions

All cohorts used the same product revision. The final base, half, double
and repeated base used identical instrumented release binaries. The fixture
ran on a shared arm64 macOS 27.3.0 host with 18 logical CPUs, Rust
1.100.1, Bun 1.4.5, and PostgreSQL 19.0. The Server ran inside the release
smoke harness, with three Worker protocol peers held open and a
synthetic Herdr provider. The peers received offers without starting
real agents. The seed supplies 24 Delivery registrations and four
cancellation notices per Node. Process timing ends when the CLI exits.

[Fixture source and reproduction](../fixtures/all-commands-census/README.md)
include the exact case arguments. The seed counts are at cohort start.
Each round used fresh write IDs and retired an auxiliary Team created
for the lifecycle cases. Cases with ordered prerequisites ran after the
alternating group. The first Worker retained the starting heartbeat and
also participated in the three-peer heartbeat group in every cohort.
Both 11,800-Event runs used the same round order. In-cohort writes and
observations continued normally, so the number of Events could grow.
Explicit Team selection used immutable IDs. Task write recorded a
Progress Report. Task wait targeted
a Task whose Result was already recorded, and read its body. Message
write sent to a Member of the same Team. Its status case queried a
known committed Command ID. Except Worker pairing, the command cases
used JSON output. Pairing used its required PTY, with input readiness
sampled at 10 ms intervals, so its wall time includes that fixture cost.

<a id="stopped-fixtures"></a>

### Fixture attempts

The [setup attempt record](../fixtures/all-commands-census/evidence/setup-attempts.txt)
covers the tool, compile, PostgreSQL client and PTY failures. The
database startup pilot exited 134 at the client before any timed command.
The PTY pilot stopped after 25 warm-up measurements. The next pilot
completed at 5,900 Events with a warm-up and one timed call per case.
Keep all pilot observations outside the ranked cohorts. The fixture sources have their own
[SHA-256 manifest](../fixtures/all-commands-census/FIXTURE-SHA256SUMS).
The binary hashes and published samples are preserved with the
[evidence manifest](../fixtures/all-commands-census/evidence/SHA256SUMS).

<a id="range-only"></a>

### First pass with the range probe

The [first four cohorts](../fixtures/all-commands-census/evidence/range-only/)
completed with the requested sample counts. The probe covered
range-based full histories and omitted streams grouped by Team.
Review found that [seat discovery](../../../../packages/storage/src/ledger.rs#L4133)
and [seat occupancy](../../../../packages/storage/src/ledger/enrolled_seats.rs#L46)
share the stream reader. Named lookup has its own
[decoder](../../../../packages/storage/src/ledger/team_names.rs#L27).
The final pass adds those observation points and reruns the complete
sequence. Keep the first timings and counts as collected. Use the final
pass for total history reads.

## Results

The base cohort is 11,800 Events. Half and double start at 5,900 and
23,600 Events. The repeat uses the original 11,800-Event seed. Each
ranked cohort attempted 12 timed calls per form after one warm-up.
The maximum is the slowest observation, including host scheduling
outliers. Counts show the observed range when they vary. Requests are
RPCs plus the direct HTTP Worker management and readiness calls.
Connections are successful new Server connections. SQL includes one
inferred transaction BEGIN when a completion is logged without it.
Individual logged statements and inferred totals are both in the
[evidence summary](../fixtures/all-commands-census/evidence/summary.tsv).

The history column counts full reads per Team, including reads with
no rows for a new Team. The underlying row counts separate repeated
reads of the long Team from the small auxiliary Teams. The table
marks **Rows** when the double-size cohort's minimum exceeds twice
the half-size maximum, and **time** when the half and double medians
bracket the two base medians and the difference exceeds the base
repeat difference. The same conditions were used across sizes, but
load could vary. These markers describe fixture sensitivity and do
not provide a slope for the deployed Server.

All 1,344 timed invocations and 112 warm-ups exited 0. The one-minute
host load recorded at cohort boundaries was 31.54–37.08. The two
base medians for the three slowest cases differed by 2–12 ms. Twenty
forms show both more history rows and higher median time as the
history grows. The startup control remained at 8.2–10.8 ms across
cohort medians. Team show and Task list had one connection and two
RPCs but read three full Team histories each. This also explains
why a change to connection setup alone cannot remove their measured
history-size sensitivity.

The disposable PostgreSQL cluster stopped after each run. The
harness released its Worker streams and Server listener. Synthetic
CLI config and data directories were removed after collecting the
evidence. The filtered raw records retain numeric samples and
allowlisted method and error labels. They omit payloads, credentials
and endpoints.

| Command | Base median / max ms | Connections | Requests | SQL | Full histories | Writer locks | Half / double median ms | Base repeat median ms | Growth |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| member add | 216.0 / 758.7 | 4 | 9 | 61 | 13–24 | 3 | 125.2 / 487.8 | 213.8 | Rows, time |
| member move | 199.9 / 1618.3 | 4 | 9 | 54 | 12–23 | 3 | 121.8 / 464.1 | 204.6 | Rows, time |
| member delete | 194.4 / 1944.9 | 4–5 | 9 | 54 | 12–23 | 3 | 130.6 / 449.4 | 205.7 | Rows, time |
| task close | 146.3 / 337.1 | 3 | 7 | 42 | 8–19 | 3 | 84.5 / 325.1 | 145.6 | Rows, time |
| team rename | 144.4 / 195.7 | 3 | 7 | 43 | 8–19 | 3 | 89.5 / 405.6 | 148.8 | Rows, time |
| task cancel | 142.1 / 254.7 | 3 | 7 | 45 | 8–19 | 3 | 86.7 / 342.1 | 146.4 | Rows, time |
| member list | 128.8 / 166.4 | 3 | 7 | 34 | 7–18 | 2 | 75.5 / 307.8 | 130.9 | Rows, time |
| message write (send) | 123.6 / 294.3 | 4 | 7 | 58–60 | 6–17 | 4 | 72.7 / 273.4 | 115.9 | Rows, time |
| pane list | 123.3 / 235.0 | 3 | 7 | 34 | 7–18 | 2 | 75.9 / 299.0 | 125.9 | Rows, time |
| team list | 121.6 / 160.2 | 3 | 7 | 36–47 | 8–30 | 2 | 84.3 / 317.3 | 136.7 | Rows, time |
| task wait (ready) | 107.0 / 150.9 | 1 | 4 | 24 | 5 | 2 | 68.7 / 295.6 | 106.7 | Rows, time |
| message write (status) | 103.4 / 713.7 | 3 | 6 | 34 | 6–17 | 2 | 67.3 / 248.2 | 111.4 | Rows, time |
| member show | 92.4 / 136.4 | 1 | 2 | 15 | 5–27 | 2 | 57.3 / 284.0 | 99.6 | Rows, time |
| message read (inbox) | 89.9 / 370.7 | 3 | 6 | 32 | 5–16 | 3 | 57.3 / 228.8 | 91.7 | Rows, time |
| message read (one) | 88.7 / 312.7 | 3 | 6 | 32 | 5–16 | 3 | 56.6 / 210.8 | 94.4 | Rows, time |
| task read | 87.7 / 114.7 | 1 | 2 | 20 | 4 | 2 | 55.7 / 232.0 | 89.1 | Rows, time |
| team show | 78.1 / 100.8 | 1 | 2 | 13 | 3 | 0 | 52.5 / 210.9 | 84.3 | Rows, time |
| task create | 68.7 / 151.1 | 1 | 2 | 23 | 3 | 2 | 46.3 / 164.2 | 70.2 | Rows, time |
| task list | 67.0 / 83.6 | 1 | 2 | 15 | 3 | 2 | 46.5 / 157.9 | 70.0 | Rows, time |
| task write | 67.0 / 87.1 | 1 | 2 | 18 | 3 | 2 | 46.3 / 170.3 | 69.8 | Rows, time |
| worker pairing | 45.0 / 150.7 | 1 | 1 | 5 | 0 | 1 | 45.9 / 44.8 | 43.7 | — |
| worker join | 21.7 / 104.8 | 1 | 2 | 5 | 0 | 1 | 23.6 / 27.6 | 20.2 | — |
| worker recover | 16.6 / 22.3 | 1 | 1 | 1 | 0 | 0 | 17.8 / 23.1 | 15.2 | — |
| team create | 13.2 / 24.9 | 2 | 4 | 14 | 2 | 1 | 15.6 / 26.3 | 16.8 | — |
| team close | 11.8 / 22.9 | 1 | 2 | 12 | 2 | 1 | 15.4 / 24.8 | 13.6 | — |
| worker revoke | 11.2 / 63.8 | 1 | 1 | 4 | 0 | 1 | 12.1 / 12.0 | 10.2 | — |
| server check-ready | 10.0 / 33.8 | 1 | 1 | 1 | 0 | 0 | 13.4 / 11.8 | 9.5 | — |
| --version | 8.5 / 19.4 | 0 | 0 | 0 | 0 | 0 | 10.8 / 8.9 | 8.2 | — |

### Command coverage

The [compiled clap inventory](../fixtures/all-commands-census/evidence/inventory.txt)
contains 43 leaves including hidden commands. The table covers 25
distinct server-facing leaves and 27 invocation forms. Message inbox,
exact read, send and status have separate rows. Version is a
process-only control. Aliases do not add leaves.

| Leaves outside the ranked table | Reason |
| --- | --- |
| help, config explain, skills install/status/uninstall/show, hooks install/uninstall, worker install/status/restart/uninstall | Local help, files, configuration, or service management. The version process supplies the local startup control. |
| server migrate | Talks directly to PostgreSQL. There is no client-to-Server exchange. |
| server start, worker start | Long-running processes. The census uses their established connections and its sample endpoint is CLI exit. Startup-to-ready is a distinct measurement. |
| team abandon-input | Requires admitted native input with no terminal outcome and an elapsed lease and grace period. The census creates synthetic observations and delivers no native input. A refusal would time a different path. |
| hook-receipt | Sends metadata to the local Worker intake and returns independently of the asynchronous Server Receipt. A hook-to-ledger measurement needs an active intake and a separate completion timestamp. |
| herdr-picker-popup | Interactive UI lifetime. The fixture supplies pane observations and has no Herdr popup or input loop. |

Team create and close run against the auxiliary Team. Their history
counts describe that small target. A large-Team close needs an
eligible terminal history at each repetition.

## Decision

This is a baseline with no adoption decision. Product code is unchanged.

Ranked follow-ups, based on cross-command reach and measured work:

1. **Use one execution snapshot for proof consumption and the read.**
   Team show and Task list already use one connection and two RPCs.
   Each still reads three long histories. Task read and satisfied
   wait read more. During execution, proof consumption re-reads
   placement, then the result path obtains an authorized history in
   another snapshot. Test whether both can consume one current read.
   The potential saving is one full read, about 11,800 returned Event
   rows per call at this size. Preserve the recheck after preparation,
   including seat generation and current observation.
   [Proof consumption](../../../../apps/server/src/workers/formation_entry.rs#L1007)
   and [authorized history](../../../../packages/storage/src/ledger/member_entry.rs#L364).
2. **Reuse verified entry for the legacy seated command paths.**
   Seat discovery, handshake, credential preparation and exchange
   occur before the useful work on Message, Team directory, pane
   inventory, membership changes, Task close and Task cancel. These
   calls use 6–9 requests and 3–5 connections in the base cohort.
   The existing two-request shared path is a comparison for the
   authorization prefix. Measure Message first, preserving sender
   and recipient validation and the write admission boundary.
   [Message call path](../../../../apps/azami/src/team_messages.rs#L45)
   and [shared client](../../../../packages/client/src/formation_entry.rs#L93).
3. **Stop directory and seat discovery from reading unrelated closed
   histories.** Team list's full-read count increases within each
   cohort as auxiliary Teams close. Its page size does not limit the
   preceding snapshot. Investigate reusing the existing SQL pattern
   that filters enrolled seat candidates, including unnamed Teams.
   Keep Team-directory ordering and late-Receipt eligibility for
   callers that need it. Test counts with many closed Teams before
   choosing a predicate.
   [Team directory snapshot](../../../../packages/storage/src/ledger.rs#L1220),
   [grouped discovery](../../../../packages/storage/src/ledger.rs#L4133),
   and [enrolled seat candidates](../../../../packages/storage/src/ledger/enrolled_seats.rs#L12).
4. **Qualify read-only Message lookups without their final writer
   lock.** Inbox and exact-body read take three locks, compared with
   two for Message status. The body and inbox paths still acquire the
   writer lock after credential issuance. Test whether the existing
   read-snapshot and live-observation checks can preserve the
   original recipient, revocations and private-body access while
   removing that one acquisition. Preserve both send write phases.
   [Message status](../../../../packages/storage/src/ledger/messages.rs#L688)
   and [body and inbox reads](../../../../packages/storage/src/ledger/messages.rs#L878).

No candidate was measured. The page-local Delivery scan improvement
from the earlier trial is already in the pinned base. This study
attributes the remaining foreground work and leaves the scan and
half/double workload intact.

## Revisit conditions

Follow each candidate with a paired comparison on the same success path,
including both baseline cohorts. Require a reduction in the relevant SQL,
full-history reads, or connections and a wall-time difference beyond
A/A variation. For changes to the authoritative snapshot or write lock,
preserve current Worker and seat checks, revoked placement rejection,
recorded-command retry, and the commit boundary. Add a two-Team Message
fixture before extrapolating same-Team results to remote recipients.
