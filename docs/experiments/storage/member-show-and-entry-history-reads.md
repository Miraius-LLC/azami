+++
date = "2026-12-21"
topic = "storage"
trial_kind = "diagnosis"
title = "Count complete history reads at seated command entry"
status = "Adopted"
reason = "A retained Team now serves Member show and waited Reports without a full history read, with the same authority checks."
+++

# Count complete history reads at seated command entry

## Preregistration

Use integration tip `6a8418b9` with the already tested Member list
follow-up and its experiment record merged (`6b2fb2ee`). Compare
the same warmed, unchanged SQLite Team and authenticated requests
before and after modifying Member show and Report reads. Count
complete history reads and returned Event rows separately for
Prepare and Execute. Preserve the response and authority checks.
Read the selection and write paths for every admitted route and
distinguish code-path counts from directly exercised combinations.
The acceptance threshold for the changed paths is zero complete
history reads after warm-up. Timing and deployed capacity are
outside this count experiment.

## Conditions

The candidate was `20c42dd9`. The fixture used the real
`WorkerService/PrepareFormationEntry` and `WorkerService/ExecuteFormationEntry`
handlers on loopback. Each arm ran one fresh in-memory SQLite Ledger
on Apple silicon with Rust 1.100.1, the test profile, and the shared
execution queue. Timing was outside the test. Background load was
shared.

The fixture enrolled one Worker, seated a coordinator and a reviewer,
and primed the committed history before starting two Tasks and
recording a Result. It used the same serial command sequence in both
arms. Before the read group, the fixture refreshed the visible
history through the existing placement snapshot. The read group
used the seeded Result, an empty inbox, and live pane observations.
Later mutations exercised Task close and cancellation, Team rename
and close, and a coordinator rebind to another observed target.

Temporary test middleware counted direct complete-history reads and
cold cache fills in the RPC's own future. It instrumented the
transactional full read, the placement streaming callback, and the
fixture's existing public full-read and cold-replay counters. The
unit is a complete history read for one Team. Zero rows here can
still include SQL for credentials, seats, commands, or an empty
suffix, and CPU work over retained Events. The probe command was
`cargo test --locked -p azami-server --lib formation_entry_history_census -- --nocapture`
with the count probe attached to the Server directory fixture.

## Results

| Seated route and case | Prepare full reads, before → after | Execute full reads, before → after |
| --- | ---: | ---: |
| Member show, implicit Team | 1 → 0 | 1 → 0 |
| Member show, explicit Team | 0 → 0 | 0 → 0 |
| Member list, implicit and explicit Team | 0 → 0 | 0 → 0 |
| Team show, implicit and explicit Team | 0 → 0 | 0 → 0 |
| Team list | 0 → 0 | 0 → 0 |
| Pane list | 1 → 0 | 1 → 0 |
| Task list | 0 → 0 | 0 → 0 |
| Task read, latest | 0 → 0 | 0 → 0 |
| Task wait, individual Report with body | 1 → 0 | Open reader 1 → 0, read 2 → 0 |
| Task wait, batch metadata | 1 → 0 | Open reader 1 → 0, read 0 → 0 |
| Task wait, open Task with body | 1 → 0 | Open reader 1 → 0, read 1 → 0 |
| Message read, inbox | 1 → 0 | 0 → 0 |
| Message sent | 0 → 0 | 0 → 0 |
| Message write, own coordinator | 0 → 0 | 0 → 0 |
| Task create | 1 → 0 | 0 → 0 |
| Task write, Result | 1 → 0 | 0 → 0 |
| Task close | 0 → 0 | 0 → 0 |
| Task cancel | 0 → 0 | 1 → 0 |
| Team rename | 0 → 0 | 1 → 1 |
| Team close, without announcement | 0 → 0 | 1 → 0 |
| Member rebind preview | 1 → 0 | 2 → 0 |
| Member rebind | 0 → 0 | 1 → 1 |
| Member restart, inspect missing restart command | 0 → 0 | 1 → 1 |

The implicit Member show input contained ten Events. Prepare and
Execute each returned ten full-history rows on the baseline and
zero on the candidate. A held individual Report read previously
read the same history once for selection and once to recheck
body access. Open wait already selected the page through the
shared snapshot. Its additional full read came from body access.
The new body lookup still reauthorizes against the current view
inside the same transaction that fetches retained content.

The surviving successful full reads were in writer transactions.
Team rename uses the validated history for its owner, exact
placement, and recorded Command. Rebind uses the current placement,
reference, prior command facts, and seat transition in its writer.
Managed restart reads the current coordinator and placement before
deciding whether a saved restart can be used or a reservation made.
The measured restart case inspected a missing command. A fresh
reservation with an exited managed parent was outside the RPC probe.

The table covers one enrolled Worker, one Team, valid live seating,
and the command cases shown. Name ambiguity, an unseated caller,
command reconciliation, and alternate delivery or announcement
branches can select other reads. For example, an explicitly
selected Team with no matching seat can invoke the existing
binding discovery stream to distinguish a foreign Team from an
unseated pane. A recorded seating retry or a recorded command after
Team closure can still replay the retained prefix in memory to
verify the historical authority.

### When the first read recurs

The cache is scoped to a Storage instance. A cold Team needs a
complete read on first use and can then retain the decoded history.
Time spent idle alone leaves it eligible. The cache has a 512 MiB
weight budget. A Team beyond the budget cannot be retained, and
weight pressure can evict other Teams. A transaction whose visible
sequence predates the retained prefix, or cannot verify that prefix
in its snapshot, takes the full-read fallback. Those cases and a
Server restart can cause another full read. The matching retained
prefix and an unchanged visible sequence require zero full reads.

### Originals

[RPC counts and digests](fixtures/member-show-entry-census.txt)
records the 55 sampled RPCs per arm, original log hashes, and
probe source hashes. In the first exploratory run the fixture had
one seat and could only exercise the self-rebind rejection. In the
first two-seat run the restart command ID failed UUID validation
before storage. That preliminary row is preserved separately and
the final run uses a valid command ID. A build attempt before it
corrected an ambiguous protocol versus domain seating type. These
attempts are excluded from the results table. The tracked extract has SHA-256
`6bd581e2a1ea56aa28709790032666f9cda62835cf4f60902d208ceed8983b32`.

## Decision

Use the committed snapshot on the selected Prepare and Execute
paths and retain the same read or writer authority boundaries.
Keep historical replay only for the command cases that need it.
The old standalone prepared history reader remains a unit-test
reference. The production callers use the shared reader. The final candidate passed
51 targeted and application tests on SQLite with exit 0. All-target
Clippy for Server, Application, and Storage also exited 0.

## Revisit conditions

Repeat the phase counts on a representative backend or deployed
workload if full reads recur with an unchanged retained Team.
For remaining writer routes, preserve current-placement rejection
and recorded command outcomes before comparing the same fresh
and retry cases.
