+++
date = "2026-12-16"
topic = "cli"
trial_kind = "diagnosis"
title = "Count connections and RPCs for seated Task close and cancel"
status = "Adopted"
reason = "Both commands went from three connections and seven RPCs to one connection and two RPCs on SQLite and PostgreSQL."
+++

# Seated Task completion connection and RPC counts

## Preregistration

Compare the CLI and Server at `6e8eb417` with the candidate built from the
same revision. Use the existing real-process fixture and RPC trace in
`apps/azami/tests/shared_entry_compat.rs`. Run SQLite and PostgreSQL 19
against disposable databases. Use the same Team, coordinator, and Task
state on each side. Seed a current Result before close and use a separate
open Task for cancellation. Exclude fixture setup from the counts.
The measurement entry point is
[`task_completion_samples`](../../../../apps/azami/tests/shared_entry_compat.rs)
at line 1671. The fixture invokes `task close TASK --team TEAM
--command-id ID` and `task cancel TASK --team TEAM --command-id ID
--reason "The fixture is complete"` from a verified coordinator pane.

Count recognized RPC requests and distinct RPC-bearing connections at
the CLI-to-Server proxy. The route list includes legacy completion,
credential discovery and exchange, handshakes, and shared entry.
Run a baseline A/A pair and a baseline/candidate A/B pair for each command
and backend. Keep exit, Task ID, command ID, cancellation notice state,
and committed transitions equivalent. Reject dispatch if the preparation
is replayed or if its bound intent differs. Measure only successful
seated invocations. The adoption condition is one connection and two
RPCs per candidate command with the production contract preserved.
This is deterministic traffic accounting without a latency claim.

## Conditions

The first queued run acquired its slot before the baseline executable was
ready. Its executable check stopped the run before starting any fixture
or recording samples. The next run waited for the baseline build to finish.

The baseline was the clean `6e8eb417` checkout. The candidate was that
revision with the source and fixture changes in this record's commit,
measured before updating the protocol unit test's route-number assertions.
Both used Rust 1.100.1 in the development profile on arm64 macOS 27.3 with
18 logical CPUs. PostgreSQL 19.0 and the TCP proxy were on the same machine
as the processes. The SQLite fixtures used separate temporary files.
The runner was shared with other builds and tests. The sampled one-minute
load average near execution was 18.82. CPU and duration were outside the
measurement.

| Executable | SHA-256 |
| --- | --- |
| Baseline | `f824246a73f64c98734dba63dfa6d707e47e6a0ff1a5d85fe4ee7b0b6d6949d2` |
| Candidate | `4cabf1527aae4749056c5cf1a366d6c21fc4e02f503bc750f93b5f81b60b868b` |

The fixture ran both baseline samples before both candidate samples on
each backend to reuse a separate database within each arm. A sample was
one CLI process, with no measured warm-up. The SQLite fixture added one
sample per command with the baseline CLI and candidate Server and Worker.

## Results

| Backend | Command | Baseline A/A | Candidate | Change |
| --- | --- | --- | --- | --- |
| SQLite | Close | 3 connections, 7 RPCs | 1 connection, 2 RPCs | 2 fewer connections, 5 fewer RPCs |
| SQLite | Cancel | 3 connections, 7 RPCs | 1 connection, 2 RPCs | 2 fewer connections, 5 fewer RPCs |
| PostgreSQL | Close | 3 connections, 7 RPCs | 1 connection, 2 RPCs | 2 fewer connections, 5 fewer RPCs |
| PostgreSQL | Cancel | 3 connections, 7 RPCs | 1 connection, 2 RPCs | 2 fewer connections, 5 fewer RPCs |

All 16 planned same-version samples completed. The baseline and candidate
each had two samples per command and backend, and both metrics had zero
within-arm spread. The two additional compatibility samples also
completed, with three connections and seven RPCs each. All invocations
exited successfully and returned the expected Task and command IDs.
Cancellation returned a pending notice in every sample. On the candidate,
retrying each command with the same ID left one completion transition.
Retries were excluded from the counts.

The baseline performed three handshakes, seat discovery, preparation and
exchange of a Member credential, and the completion RPC. The candidate
trace had just `PrepareFormationEntry` and `ExecuteFormationEntry` on the
same connection. These counts reflect the RPC sequence under successful
local fixture conditions and do not depend on the processor or database
speed.

The [original sample rows](../fixtures/seated-task-completion-entry/samples.csv)
have SHA-256
`530022e68f873c0839b53aa086f3c9e3af7c3946c41929a16a957d9b33417a75`.
All four focused tests passed. The shell wrapper exited 127 after Nextest
finished because the wrapper file changed during the run. PostgreSQL
shutdown was verified independently. No samples were excluded from the
completed run.

## Decision

Adopt the shared entry for seated close and cancel. Both commands meet the
traffic target on both backends. The preceding CLI still uses the legacy
credential and completion RPCs. Explicit Operator cancellation keeps its
Operator authorization path.

## Revisit conditions

Repeat the same paired trace of the seated commands if preparation,
authentication, or the HTTP transport changes. Check that successful
candidate invocations still use one RPC-bearing connection and two RPCs.

## Integration recheck

Build the baseline checkout at `6e8eb417` with
`cargo build --locked -p azami --bin azami` in a target directory
separate from the candidate build. Copy its executable to the
path in `AZAMI_TEST_TASK_COMPLETION_BASELINE` before building the integrated
candidate. Supply two distinct, empty databases from a disposable
PostgreSQL 19 instance. Use `AZAMI_TEST_POSTGRES_TASK_COMPLETION_URL`
for the candidate and `AZAMI_TEST_POSTGRES_TASK_COMPLETION_BASELINE_URL`
for the baseline. Both databases must belong to the fixture user.
For the SQLite-only comparison, omit the PostgreSQL variables and use
`--run-ignored default` in place of `--run-ignored all`.

```sh
export AZAMI_TEST_TASK_COMPLETION_BASELINE=/absolute/path/to/baseline/azami
export AZAMI_TEST_POSTGRES_DISPOSABLE=1
export AZAMI_TEST_POSTGRES_TASK_COMPLETION_URL="$candidate_database_url"
export AZAMI_TEST_POSTGRES_TASK_COMPLETION_BASELINE_URL="$baseline_database_url"
cargo nextest run --locked -p azami --test shared_entry_compat \
  --run-ignored all -E 'test(/task_completion_uses_shared_entry$/)' --no-capture
```

Collect the `COMPLETION_SAMPLE,` rows and strip the prefix when writing the
CSV. To reproduce the legacy CLI against the candidate before RPC retirement,
use the integrated revision recorded below. After retirement,
`AZAMI_TEST_RETIREMENT_CLI` selects a preceding CLI that uses shared entry.

The integrated candidate includes the list entry routes through
`9c3ef239`. The clean baseline executable reused its verified SHA-256
from the first measurement. The integrated executable had SHA-256
`1c24002813be9a37fcb05f46c0d518ce9955946a01f2fd167aa474f762c63010`. The 18
sample rows matched the original CSV byte for byte. The counts therefore
remain three connections and seven RPCs on the baseline and one
connection and two RPCs on the integrated candidate. The preceding CLI
completed both operations against the integrated SQLite Server. The same
process test also checked that a missing seat preserves `actor.mode`, and
the Server tests replayed an identical Execute proof after a successful
write and after a refusal.
