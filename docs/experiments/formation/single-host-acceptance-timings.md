# Single-host acceptance timings

Use this record alongside the [single-host acceptance procedure](single-host-acceptance.md)
and the [experiment protocol](../README.md). Collect the available intervals
during the acceptance exercise. Treat the measurements as advisory. The
acceptance criteria in the procedure govern the result.

## Set up the record

Before collecting results, fill in the conditions below. Use the acceptance
fixture with its disposable SQLite Ledger, loopback server, paired Worker,
and separate agent panes. Keep the workload serial and avoid concurrent builds
and tests. Record any interference and stop a trial if the fixture is no longer
isolated.

| Condition | Record before the run |
| --- | --- |
| Revision and tools | Acceptance revision, azami build profile, Rust toolchain, OS, CPU and architecture, Herdr and agent runtime versions |
| Resources | Resource limits, other load, cache state, concurrency, and any restarts |
| Fixture | Formation fixture or generation steps, digest of the shareable inputs, seed if used, and the scenario and pane aliases |
| Sampling | Warm-up count, planned measured attempts per command or delivery scenario, and the timeout and stop conditions |
| Evidence | Redacted commands, neutral correlation aliases, and the checksum and location of any shareable raw sample artifact |

Use one warm-up per command or route and session-state combination when
practical. Plan the measured count before starting. Keep warm-ups, first-run
costs, restarts, and deliberate recovery scenarios separate from steady runs.
Use a fresh command ID for each independent write. When the acceptance
procedure calls for replaying a command, use the original ID and record that
attempt as a replay. Record timestamps and durations in milliseconds.

## Collect command times

Use the actual commands in the acceptance procedure, with its fixture
configuration and authentication. Run start, seat, assign, and report are
separate series. Record the command name, exit code, JSON result or error
code when available, and the matching Run, Assignment, or report alias.
Run start and seat include resolving settings and reading the picker.
The measurement covers the fixture command from process startup through
exit, including any shell it uses to set up credentials.

Use an external monotonic clock around each command. With Python 3 available
on the fixture's PATH, define this helper alongside `fixture_exec` in the
Operator and Member shells. For a measured CLI invocation, replace its
`fixture_exec` call with `timed_fixture_exec`. For `fixture_operator`,
make that substitution inside the helper and leave its arguments as written.

```sh
timed_fixture_exec() {
  fixture_exec python3 -c '
import subprocess
import sys
import time

start = time.perf_counter_ns()
result = subprocess.run(sys.argv[1:])
elapsed_ms = (time.perf_counter_ns() - start) / 1_000_000
code = result.returncode if result.returncode >= 0 else 128 - result.returncode
print(f"elapsed_ms={elapsed_ms:.3f} exit={code}", file=sys.stderr, flush=True)
sys.exit(code)
' "$@"
}
```

Keep stdout and stderr separate and retain the exit status. The helper
leaves stdin available for commands that read a report. Keep credentials in
the fixture configuration or environment as directed by the acceptance
procedure. Only time commands that the tested binary exposes. Record unavailable
commands as **not measured**.

## Collect delivery times

Read the fixture Ledger after the sampled activity settles. For the default
fixture, this read-only query selects the correlation fields and timestamps
from version 1 Events. Each transition wraps its fields under the Event name.
For example, a reservation can contain
`{"delivery_offer_reserved":{"delivery":"delivery-1","generation":"generation-1"}}`.
Keep the CSV private and substitute neutral aliases in the public record.

```sh
sqlite3 -readonly -header -csv "$fixture/azami.db" <<'SQL'
SELECT sequence, run_id, event_id, event_type,
       CASE event_type
         WHEN 'delivery_offer_reserved'
           THEN json_extract(transition, '$.delivery_offer_reserved.delivery')
         WHEN 'delivery_receipt_recorded'
           THEN json_extract(transition, '$.delivery_receipt_recorded.delivery_id')
         WHEN 'delivery_deferred'
           THEN json_extract(transition, '$.delivery_deferred.delivery')
       END AS delivery_id,
       json_extract(transition, '$.delivery_receipt_recorded.stage') AS receipt_stage,
       json_extract(transition, '$.delivery_receipt_recorded.source') AS receipt_source,
       occurred_at AS event_ms, source_at AS source_ms
FROM azami_ledger_events
WHERE schema_version = 1
  AND event_type IN (
    'delivery_offer_reserved', 'delivery_receipt_recorded', 'delivery_deferred'
  )
ORDER BY sequence;
SQL
```

Match the reservation and later Receipt by Run and Delivery. Require a single
matching reservation for the ordinary route series. Keep reconnect, ambiguous
matches, duplicate evidence, missing timestamps, and negative deltas out of
that series and record their outcomes separately. For each observed Receipt,
record its stage, source, route and session state from the acceptance evidence.

| Interval | Calculation |
| --- | --- |
| Offer reservation to Receipt recording | Receipt `event_ms` minus reservation `event_ms`. Group `received` and `turn_started` separately. The reservation is recorded with the Assignment command's timestamp and includes time before dispatch. |
| Receipt-source observation to server Receipt recording | Receipt `event_ms` minus that Receipt's `source_ms` when present and attributable to the same host clock. Keep a separate series by stage and source. |
| Server dispatch to Receipt recording | **Not measured**. The Ledger does not record the actual dispatch boundary. See the [v0.0.3 delivery timing tasks](../../roadmap/v0-0-3.md#measurements). |
| Worker offer receipt to processing result | **Not measured**. Available output does not delimit Worker processing. See the [v0.0.3 delivery timing tasks](../../roadmap/v0-0-3.md#measurements). |

The Receipt event time is set when the server handles the Receipt. It does
not establish a database commit timestamp. Record deferred, timed-out,
pending, and unconfirmed outcomes with their counts and available evidence.
Count a native route only when the acceptance evidence identifies it. A
deferral alone provides no native handoff or Receipt sample.

## Record results

Retain individual durations and outcomes by trial alias. Keep failure
durations separate from successful measurements and record exclusion reasons.
Sort the eligible samples for each series. For percentile `p`, use the
sample at one-based rank `ceil(p × n)`, where `p` is 0.50, 0.95, or 0.99
and `n` is the number of eligible samples. Report the observed range and
planned and actual counts. Record p50 with at least two samples, p95 with
at least 20, and p99 with at least 100. Mark any percentile below its
minimum as **not measured** and retain the observed samples.

| Command or interval | Route, session state, and Receipt stage | Planned / attempted / eligible | Failure, timeout, deferred, pending or unconfirmed counts | Range (ms) | p50 (ms) | p95 (ms) | p99 (ms) | Evidence and exclusions |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Pending acceptance exercise | | | | Not measured | Not measured | Not measured | Not measured | |

Record the acceptance outcome, measurement limitations, and any follow-up
alongside the completed rows. Omit credentials, message and report bodies,
and identifying pane details from published extracts.
