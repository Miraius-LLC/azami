+++
[[trials]]
date = "2026-12-15"
topic = "storage"
trial_kind = "latency"
title = "Attribute PostgreSQL command latency and test a warm pool"
status = "On hold"
reason = "The isolated harness passed its short rehearsal. Formal paired latency samples are pending."
revisit_when = "Reserve two quiet slots (30 and 50 minutes), pin the binaries, and enter slot 2 only if the delayed task create trial passes the registered slot 1 gate."

[[trials]]
date = "2026-12-15"
topic = "storage"
trial_kind = "latency"
title = "Prepare the direct and delayed PostgreSQL TLS transports"
status = "Stopped"
reason = "Two smoke attempts exited on a shadowed access rule and relay close handling before the corrected smoke."
revisit_when = "Verify TLS and backend reuse on both routes before starting the CLI budget fixture."
anchor = "transport-smoke"
+++

# PostgreSQL command latency and pool reuse

> Historical fixture source at `0f062f052`: [`docs/experiments/storage/fixtures/postgres-command-latency`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/storage/fixtures/postgres-command-latency).

The proposed warm-pool candidate is outside develop.

Target: the historical Task-create CLI and the fixture smoke entry point. The source line and final paired baseline and candidate revisions are Unverified; A/A and A/B timing are Not measured.

## Preregistration

**Question and primary metric.** Does retaining one PostgreSQL pool
connection reduce the wait for the result of `azami --json task create`?
Measure the median paired improvement (A minus B) in monotonic
milliseconds, from CLI spawn through output collection and exit, on
the 40 ms added RTT path after controlled idle. This measures the
operator's wait. Member receipt and overall deployment latency are
outside this trial. The historical 232.6 ms PostgreSQL versus 8.3 ms
SQLite report medians changed both transport and backend and provide
context only. [Historical observations](../../research/database-round-trips.md)

**Environment and workload.** Give each arm a fresh copy of one
PostgreSQL template and seed it with the same fixture. Match actor,
open tasks, pending deliveries and ledger sequence before timing.
Use the same SQLx build, delay path, input, synthetic Worker,
heartbeat procedure and deadlines. Only `min_connections` changes
from 0 (A) to 1 (B). Both use a 1 s idle timeout in slot 1 to expose
eviction during 12 s waits, and the normal 600 s timeout in slot 2.
Keep other pool parameters at their existing defaults. Prepare each
arm with five untimed `team show` calls. The transparent relay adds
20 ms in each direction starting at the idle marker, after preparation.
Alternate AB and BA for preparation and command order. Time one CLI
command at a time. Keep the fixture Worker's heartbeat running during
the wait and drain its final heartbeat before timing. Keep Server reader
lease renewal enabled. Count DB work outside the CLI request. Use
synthetic IDs, panes, credentials and task text.

**Isolation and preflight.** Create a loopback-only PostgreSQL 19
cluster, a fresh CA and server certificate, private admin socket,
unique cluster marker and new SCRAM credential. Launch Bun, psql and
SQLx with an explicit environment derived from an empty one and a
generated fixture home. Before creating databases, check the marker
over the private admin socket. Before Server startup or migrations,
inspect the exact URL each SQLx consumer will use. Require its generated
loopback endpoint, database, role and CA with `verify-full`. Check
wrong-password rejection (SQLSTATE `28P01`), TLS and the marker on a
read-only connection. Verify the existing count fixture's URLs the
same way. Abort if any check fails. The relay can only connect back to
the generated cluster.

Build from the committed candidate with locked dependencies before
the reserved windows. Record source, test and actual CLI binary
SHA-256, fixture digest, toolchain, PostgreSQL and Bun versions, OS,
logical CPUs, memory, resource allocation and arm settings alongside
the journal. Clear competing work. Before slot 1, require existing
exact SQL budgets and the retry, unknown-COMMIT, revoked Node, changed
seat and cancellation checks. The launcher runs the budget test in an
isolated 90 s preflight. Run the other checks separately before sampling
and retain the results. The shared-entry fixture covers create (23),
write (18), read and first wait page (20), and list, single-seat member
show and seated team show (15 each).
[Existing SQL count fixture](shared-command-entry-counts.md)

**Measurement boundaries.**

- One exchange: warm a SQLx prepared `SELECT 1`, then run ten calls
  per path on the same backend, first direct loopback then the
  delayed relay. Accept the difference between medians in [35, 45]
  ms. The reference includes database execution and scheduling.
  Loopback command timings do not enter the decision.
- One command: record CLI wall time, application statement/BEGIN/COMMIT
  count and SQLx durations for entry and body. Require successful
  output, one Task and its Delivery offer. Ping, prepare and connection
  negotiation are outside the application counts. Standalone ping and
  prepare times remain unmeasured. Statement spans are not CLI wall time.
- Reconnects: record SQLx connection readiness, reuse, relay accept
  and upstream TCP connect timestamps. Match one new SQLx connection to
  one relay accept in the command window. Accept-to-ready includes
  TCP, TLS and SCRAM, with upstream TCP available separately. TLS and
  SCRAM are not individually timed. Record setup and idle replacements
  separately from connections opened during the command.

**Schedule and gates.**

| Slot | Budget | Delayed path samples |
| --- | ---: | --- |
| 1 | 30 min | 6 idle A/A and 24 idle A/B pairs (12 minutes of serial waits), then 6 warm A/A, 6 warm A/B and 6 warm trace on/off pairs |
| 2 | 50 min | Only if slot 1 passes. 2 natural idle A/B pairs, 20 min 50 s per arm. Overlap waits within a pair and time CLI commands serially (about 42 minutes of scheduled waiting). |

For counted arms, require 23 application exchanges and matching
initial state. Wall and monotonic elapsed times must agree within
20 ms. For A/A and A/B require exact agreement on the number of
other SQL statements during idle and during the command, with at most
six during either command. Keep normal Worker and Server safeguards.

Slot 1 passes only if all pairs complete, the reference is in range
and all of the following hold:

- In all idle A/A pairs each arm opens exactly one command connection.
  In every idle A/B pair A opens exactly one and B opens zero. Both
  show reuse at least once, B opens at most two connections in the
  idle window, and A has one matched positive setup span no greater
  than A's command time.
- The primary median improvement is at least 10 ms and exceeds the
  largest absolute idle A/A delta. It differs from the median matched
  setup span by at most the greater of 10 ms and that A/A delta.
- Warm A/A and A/B open zero command connections. The warm A/B median
  can regress by at most the largest absolute warm A/A delta. The
  absolute median trace on/off delta is at most the greater of 5 ms
  and that warm A/A delta.

Slot 2 passes only if both pairs show positive improvement and meet
the idle A/B connection and background predicates. A reader renewal
can keep A warm through natural idle, or overlapping waits can yield
different background activity. Either leaves the decision On hold.
Have an independent reviewer examine a completed below-threshold
result before declining the change.

Begin each slot at a one-minute load below one quarter of assigned
logical CPUs. Stop at its deadline or after two consecutive
one-minute readings at or above that bound. Also stop on identity,
TLS or SCRAM failure, fixture drift, failed gates, lost instrumentation,
or concurrent builds or measurements. Keep partial pairs and all
attempts. Allow zero replacement pairs and zero block reruns in this
reservation. A later run requires a new journal and quiet reservation.
Budget 80 minutes for sampling, with preflight, build and cleanup
outside the slots. Report counts and per-arm and paired distributions.
Time other commands only in a separate reservation outside this
decision, with their existing behaviour and SQL guards still in place.

**Invocation.** From the checkout root, use the test executable path
from the locked build's cargo artifact output and a new results file.
`--smoke` rehearses the harness with shortened waits. Use `--run` only
during the reserved run.

```sh
cargo test --locked -p azami --test cli_smoke --no-run --message-format=json
sh docs/experiments/storage/fixtures/postgres-command-latency/run.sh \
  --run "$(pg_config --bindir)" "$(command -v psql)" \
  "$CLI_SMOKE_TEST_BINARY" "$RESULTS_FILE"
```

<a id="transport-smoke"></a>

## Original transport smoke

The smoke ran on an arm64 macOS 27.3 development host with 18 logical
CPUs, Bun 1.4.5 and PostgreSQL 19.0. It used one disposable local cluster
and a temporary certificate with a loopback IP subject alternative name.
It did not reserve the host for timing. A local load check near the smoke
showed a one-minute load of about 14.

The [smoke script](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/storage/fixtures/postgres-command-latency/smoke.sh) runs
against a disposable cluster. Pass the PostgreSQL 19 binary directory and
the path to `psql` as arguments. The [relay and client fixture](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/storage/fixtures/postgres-command-latency/smoke.ts)
used two client processes and three successful queries for each path.
Both paths verified TLS and same-backend reuse followed by a new backend.
The delayed path forwarded traffic in both directions with 20 ms timers.
The smoke did not calibrate added RTT or time the calls. The first attempt
hit a shadowed TLS access rule. The second reached direct TLS but the
smoke relay treated traffic queued at client close as backpressure.
Both exited 1 and cleaned up their fixture. The final attempt exited 0.

[Original success output](fixtures/postgres-command-latency/smoke-output.txt),
SHA-256 `4490ba3cf17fdef66fedbf7fcef3eae79175311a268fea34bf35bac39483ad39`.
Failure logs contain local paths and are excluded from Git. Their SHA-256
values in attempt order are
`67819f08180cc794b7ee995989191d945d528556ca3d6a026d16f078832ad012` and
`9881d8137f39fe2fb652aa49a7c551ada1ec18156769a453ab2bd7ca85b8a80c`.
The task owner retained the local originals for maintainers. Following the
successful run, no listener on the fixture DB port and no fixture scratch
directory remained. The relay stopped in the Bun process's cleanup.

## Harness rehearsal, 2026-12-15

On the same development host, `run.sh --smoke` exited 0 using
PostgreSQL 19.0. Inherited bogus connection settings were ignored.
SQLx rejected a wrong cluster marker, verified the generated TLS and
SCRAM paths for both routes, and ran the existing PostgreSQL SQL budget
test (exit 0). Two short pairs exercised serial preparation and
overlapping waits with serial timing. The four actual CLI creates
each returned the expected Task, produced a Delivery offer and
recorded 23 application exchanges. Cleanup stopped PostgreSQL and
removed the scratch directory. No listener remained on the fixture port.

[Raw rehearsal journal](fixtures/postgres-command-latency/rehearsal.jsonl),
SHA-256 `03df9178165b8451d78606a71d5bd818df059f8e71d0f01a55b995e90fbf5d71`.
Three preceding fixture attempts stopped with exit 1. SQLx rejected
the first certificate because it reused the CA certificate as a leaf.
Two later attempts reached the synthetic Server and failed assertions
about the structure of the JSON result. Their local journals remain
in attempt order with these SHA-256 values:

- `585f484d96d5353a6482975d435eb392e99062bce0b4f24e8826ee0f86d93455`
- `6607dc74cbfecb376f7ae58ef129978229cc7288c1b59745736dcfe4d15ba1d8`
- `371a14bb1b55ad3b19dcf6b79c735b7273c12f6cd731810780cb14b4e58fcf4e`

The rehearsal did not reserve the host, exercise the formal benefit
gates, or expose a reconnect in the timed sample windows. Formal CLI
latency, exchange duration, handshake duration and pool benefit remain
unmeasured. Formal A/A and A/B sample counts are zero.

### Checksums for accompanying artifacts

- [run.sh](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/storage/fixtures/postgres-command-latency/run.sh) — SHA-256 `cc458a31efc26ad723fa46f2f65a03cc30b487cfaa775d358622c9abccdecb23`.
- [run.ts](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/storage/fixtures/postgres-command-latency/run.ts) — SHA-256 `df9263442ee60c548f02db2531c3a90d2b1f6b819b621966665ad61ae87b72b9`.
- [smoke.sh](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/storage/fixtures/postgres-command-latency/smoke.sh) — SHA-256 `f562a6e70f19becbb2a65698734aa75292dbffa426d5a90e4682d61dd4295d7d`.
- [smoke.ts](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/storage/fixtures/postgres-command-latency/smoke.ts) — SHA-256 `558ff839a15d7218a911012eb58153f1fa4e03d767e71dc7586126b73dba2eb7`.

## Decision

On hold. No pool option or production behavior changes are proposed from
a tool smoke. Machine dependence is undetermined.

## Revisit conditions

Reserve the quiet slots, pin the binaries and fixture, complete the
safety preflight, and apply the registered gates before choosing a
pool setting. Attribute overlapping or unmapped connection activity
as unresolved if it prevents a gate from passing.
