+++
date = "2026-12-15"
topic = "storage"
trial_kind = "diagnosis"
title = "Count application SQL statements for common CLI commands"
status = "Adopted"
reason = "The measured application SQL counts fell. The integrated CLI test guards both databases with one and 32 Teams."
revisit_when = "Run the CLI statement budget tests against fresh disposable databases and reconcile BEGIN, statements and COMMIT."
+++

# Application SQL statement budgets for common CLI commands

The historical budget candidate and counter fixture differ from the code on develop.

The counts are structural for the recorded fixtures. A/A wall-time spread and network latency: Not measured.

## Preregistration for the original one-Team PostgreSQL comparison

This section preserves the original counting method used for the
one-Team comparison. The [current observer](#local-cli-statement-counts)
records BEGIN and COMMIT independently.

Count application SQL statements on the successful first-attempt path, using the
[static audit](../../research/database-round-trips.md) counting convention
and the existing verified-pane CLI fixture. Compare the baseline and the
candidate on the same PostgreSQL release and fixture, with one active
Team and one verified seat per caller. Use the fenced Delivery path for
creation and an explicit Task for report write/read. No timing samples
or concurrency changes are in scope. Keep the existing authorization,
binding, cancellation, commit, conflict and retry contracts. Accept the
change only with fewer counted application SQL statements, the same successful
operations, and passing existing behavioral checks.

The baseline is `16710fc074904dc78c0eca5ce57a4614524c7282` with the same
counting fixture and trace coverage. The original candidate is `1b2b196`. Count SQLx
query summaries within the request spans for discovery, credential negotiation,
credential preparation and exchange, and each command's primary request.
The PostgreSQL SQLx driver does not log its queued BEGIN in the query
logger. Each successful explicit transaction has one BEGIN counted from
its logged COMMIT, and the test rejects a logged ROLLBACK. The count excludes
SQL outside those request spans, implicit transactions, pool pings, Parse and
Describe on a statement-cache miss, driver type lookups, and TCP/TLS
connection activity. The test runs one CLI invocation per command per
database. No A/A timing, A/B timing or speed threshold applies.

## Conditions for the original PostgreSQL comparison

At `1b2b196`, `worker_connection::postgres_member_cli_round_trip_budget`
ran the real CLI and server with a simulated Herdr endpoint and a fixture
Worker. Both observations used macOS arm64 and an isolated PostgreSQL 19.0
instance on loopback. Production migrations ran on an empty database per
arm and the fixture invoked one CLI command at a time. CPU range and
background load were not measured. The remote TLS time breakdown remains
[preregistered separately](postgres-cli-round-trips.md).

## Reproduce the original baseline

Provision a fresh disposable PostgreSQL 19 database and set
`AZAMI_TEST_POSTGRES_DISPOSABLE=1` and
`AZAMI_TEST_POSTGRES_ROUND_TRIPS_URL` for it. This variable name is for the
historical harness. Run from the repository root, through the shared check
queue on a shared machine. The two-file diff supplies the original fixture
and observer without applying the storage changes. The final diff checks
the seven baseline rows in place of the historical candidate's numeric
assertions. The baseline uses a fresh Cargo target directory. The command
success, fenced reservation, and rollback checks still run.

```sh
set -eu
baseline=16710fc074904dc78c0eca5ce57a4614524c7282
candidate=1b2b196e51edd22ec8478518eb829a2351eb17fb
expected="$PWD/docs/experiments/storage/fixtures/postgres-cli-exchanges/baseline-complete.txt"
scratch=$(mktemp -d)
mkdir "$scratch/source"
git archive "$baseline" | tar -xf - -C "$scratch/source"
git diff "$baseline" "$candidate" -- \
    apps/azami/tests/cli_smoke.rs apps/server/src/lib.rs > "$scratch/observer.patch"

mise exec -- sh -eu -c '
    cd "$1/source"
    git apply "$1/observer.patch"
    export CARGO_TARGET_DIR="$1/build"
    sed -e "/assert_eq!(count.statements, statements, \"{command} statements\");/d" \
        -e "/assert_eq!(count.commits, commits, \"{command} commits\");/d" \
        -e "s/(command, statements, commits))/(command, _statements, _commits))/" \
        apps/azami/tests/cli_smoke.rs > "$1/cli_smoke.rs"
    cp "$1/cli_smoke.rs" apps/azami/tests/cli_smoke.rs
    if ! cargo test --locked -p azami --test cli_smoke postgres_member_cli_round_trip_budget \
        -- --ignored --nocapture > "$1/baseline.log" 2>&1
    then
        cat "$1/baseline.log"
        exit 1
    fi
    awk "/: BEGIN\\/statement\\/COMMIT = /" "$1/baseline.log" > "$1/observed.txt"
    diff -u "$2" "$1/observed.txt"
' baseline "$scratch" "$expected"
```

Discard the temporary source and database after checking the output.

## Original PostgreSQL statement count

Both count captures passed the command and fenced-reservation assertions.
Each cell is one observation per arm. Values in the phase columns are
BEGIN / ordinary SQL / COMMIT.

| Command | Baseline | Candidate | Application SQL statements |
| --- | --- | --- | --- |
| `task create` | 9 / 33 / 9 | 4 / 27 / 4 | 51 → 35 |
| `task write` | 9 / 28 / 9 | 4 / 26 / 4 | 46 → 34 |
| `task read` | 9 / 21 / 9 | 4 / 19 / 4 | 39 → 27 |
| `task list` | 8 / 20 / 8 | 3 / 18 / 3 | 36 → 24 |
| `member show` | 8 / 20 / 8 | 3 / 18 / 3 | 36 → 24 |
| `team show` | 8 / 20 / 8 | 3 / 18 / 3 | 36 → 24 |
| `team show --operator --team TEAM` | 1 / 1 / 1 | 0 / 1 / 0 | 3 → 1 |

Prepare and exchange each combine the Worker registration check and current
sequence read inside the existing writer transaction. Those two checks
save two ordinary statements. The two credential snapshots and the three
main request history loads (negotiation authentication, RPC authentication,
and authorization or projection) each use the single SELECT's snapshot.
This saves five BEGIN/COMMIT pairs. Each verification still reads current
state where it did before; the locked write projection and fresh
binding check remain in place. Creation batches five compatibility checks
into one query under the advisory lock, saving another four statements.
Discovery is unchanged. Independent report-body reads still use their
existing transaction. Protocol, stored Event shapes, durable completion,
and Delivery or cancellation checks retain their contracts.

Original counter output extracted from unmodified test stdout (seven
lines per run, no build or harness timing):

- [Baseline](fixtures/postgres-cli-exchanges/baseline-complete.txt), SHA-256
  `d1aed15f99e3aca9d4b55808d12119ed1fa8400cba4d8eb122f53506adc5380d`.
- [Candidate](fixtures/postgres-cli-exchanges/candidate-counts.txt), SHA-256
  `70757305753e4f24b0f814afbcb3cb0e079aa7b43bf4e4ff5d5c9b5b9360b66a`.

An initial baseline collector omitted the Worker credential/discovery RPCs
because the router matches them under a dynamic route. It also did not
account for SQLx's unlogged BEGIN. That count was incomplete and excluded.
The corrected baseline and candidate use the same attribution and counting
rules.

The PostgreSQL verified-pane CLI workflow, Worker Delivery and credential
fence test, and mixed-reader activation test also passed against isolated
databases.

## Local CLI statement counts

### Seat discovery alone

The [CLI budget tests](../../../apps/azami/tests/cli_smoke.rs) ran the real
CLI and server with SQLite and with disposable PostgreSQL 19.0 over a local
socket on macOS arm64. Each cell is one successful first-attempt invocation
with a verified seat, an explicit Task on read and write, and a verified
fenced offer on create. The 32-Team case adds 31 ended Teams to the same
fixture. Both arms used the same instrumentation and a fresh database per
backend and arm. The baseline restores the seat discovery code from before
`a8d65de`, and the candidate uses its batched discovery. The Event activation
and authentication changes are outside this comparison.

The common observer counts SQLx query events in the CLI request spans. It
observes BEGIN and COMMIT independently after SQLx acknowledges each explicit
transaction operation and checks the PostgreSQL driver COMMIT count against
the storage observation. It excludes pool pings, Parse and Describe on a
statement-cache miss, driver type lookups, implicit transactions, TCP/TLS and
connection setup, and SQL outside the captured spans, including fixture setup,
Worker heartbeats and reader renewal.

The observer associates non-heartbeat requests with the current capture
when each request span opens. A new Worker acknowledgement or other
non-heartbeat RPC during capture could therefore add SQL. The counted
fixture finishes enrollment and observation reporting and opens its
Delivery subscription before capture. Its periodic heartbeat is excluded.
The fixture only receives offers from that stream after capture and sends
no acknowledgement, receipt, or observation RPC during capture. Keep
those fixture calls outside the measured command if adding them later.

| Command | SQLite, 1 Team | SQLite, 32 Teams | PostgreSQL, 1 Team | PostgreSQL, 32 Teams |
| --- | ---: | ---: | ---: | ---: |
| `task create` | 37 → 36 | 68 → 36 | 51 → 50 | 82 → 50 |
| `task write` | 32 → 31 | 63 → 31 | 46 → 45 | 77 → 45 |
| `task read` | 26 → 25 | 57 → 25 | 39 → 38 | 70 → 38 |
| `task list` | 23 → 22 | 54 → 22 | 36 → 35 | 67 → 35 |
| `member show` | 23 → 22 | 54 → 22 | 36 → 35 | 67 → 35 |
| `team show` (seated) | 23 → 22 | 54 → 22 | 36 → 35 | 67 → 35 |

### Reproduce the 32-Team PostgreSQL baseline

Use a fresh disposable PostgreSQL 19 database with
`AZAMI_TEST_POSTGRES_DISPOSABLE=1` and
`AZAMI_TEST_POSTGRES_ROUND_TRIPS_URL`, which is the variable used by the
pinned `5291a55` fixture. Run from the repository root through the shared
check queue on a shared machine. The
[baseline patch](fixtures/postgres-cli-exchanges/seat-discovery-baseline.patch)
restores the discovery code from `a8d65de^` and replaces the candidate's
numeric check with the final output diff. The CLI, SQL observer, fixture
setup and remaining assertions are unchanged. Apply the patch to the
pinned source and use a fresh Cargo target directory.

```sh
set -eu
pinned=5291a55e2241d3bc6477c4d847e831c1e9650fab
evidence="$PWD/docs/experiments/storage/fixtures/postgres-cli-exchanges"
scratch=$(mktemp -d "${TMPDIR:-/tmp}/azami-seat-baseline.XXXXXX")
mkdir "$scratch/source"
git archive "$pinned" | tar -xf - -C "$scratch/source"

mise exec -- sh -eu -c '
    cd "$1/source"
    git apply --unidiff-zero "$2/seat-discovery-baseline.patch"
    export CARGO_TARGET_DIR="$1/build"
    if ! cargo test --locked -p azami --test cli_smoke postgres_member_cli_round_trip_budget \
        -- --ignored --nocapture > "$1/seat-baseline.log" 2>&1
    then
        cat "$1/seat-baseline.log"
        exit 1
    fi
    awk "/^Postgres, 32 Teams, /" "$1/seat-baseline.log" > "$1/observed.txt"
    diff -u "$2/seat-discovery-baseline-postgres-32.txt" "$1/observed.txt"
' baseline "$scratch" "$evidence"
```

The [captured output](fixtures/postgres-cli-exchanges/seat-discovery-baseline-postgres-32.txt)
contains the six PostgreSQL counter lines from the original 32-Team
baseline run, with SHA-256
`72803d5294183ac615b5222913750ceaf109c3923d7fe3a96c4b103d56dd9d2c`.
The columns are BEGIN / other SQL / COMMIT. Their sums are the CHANGELOG
baselines of 82, 77, 70, 67, 67, and 67 statements. The replay on disposable
PostgreSQL 19.0 reproduced all six lines byte for byte. Discard the temporary
source and database after comparing the output.

### Integrated budgets

With both changes integrated, the same verified-pane fixture produced the
following totals. The live [SQLite and PostgreSQL tests](../../../apps/azami/tests/cli_smoke.rs)
assert each value at both Team counts. The Operator `team show` remains a
control that bypasses seat discovery.

| Command | SQLite, 1 Team | SQLite, 32 Teams | PostgreSQL, 1 Team | PostgreSQL, 32 Teams |
| --- | ---: | ---: | ---: | ---: |
| `task create` | 30 | 30 | 34 | 34 |
| `task write` | 29 | 29 | 33 | 33 |
| `task read` | 23 | 23 | 26 | 26 |
| `task list` | 20 | 20 | 23 | 23 |
| `member show` | 20 | 20 | 23 | 23 |
| `team show` (seated) | 20 | 20 | 23 | 23 |
| `team show --operator` | 1 | 1 | 1 | 1 |

### Checksums for accompanying artifacts

- [seat-discovery-baseline.patch](fixtures/postgres-cli-exchanges/seat-discovery-baseline.patch) — SHA-256 `19e59505167400660c17ea76797985d00086be163bdfc571e5b14bfbd585bc18`.

## Decision

Adopt the activation and authentication changes and the batched seat
discovery based on the application SQL counts. One CLI observer guards
the SQLite and PostgreSQL counts in CI. Elapsed time remains unmeasured.

## Revisit conditions

Run the same fresh database fixture when a command exceeds its budget.
Confirm which request or SQL operation changed before updating the expected
counts. Use the separate remote TLS plan for an elapsed-time comparison.
