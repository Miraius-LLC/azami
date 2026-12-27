+++
date = "2026-12-28"
topic = "cli"
trial_kind = "latency"
title = "Screen everyday CLI commands before release"
status = "In progress"
reason = "Measure the fixed release build against the everyday-command thresholds."
revisit_when = "Run the fixed build in the isolated SQLite Formation fixture on an otherwise ordinary Mac."
+++

# Screen everyday CLI commands before release

## Preregistration

Measure wall time from invoking the fixed optimized CLI through collecting its
output. The baseline inventory and prior samples are in
[the command latency baseline](command-latency-baseline.md); this screen stops
before interactive enrollment, service mutations, or a deliberately pending
Delivery or Result. Use synthetic successful reads and writes on a disposable
loopback Server and a file-backed SQLite Ledger. Keep explicit refusals and
timeouts separately. Task list is also measured after the historical
11,800-event fixture seed.

Time the first call separately, then run up to 20 observations per form in
serial rounds with a budget of about one minute. Report p50, nearest-rank
p95, maximum, and counts. Flag every observation at or above 500 ms. A
warm p50 or p95 at or above 500 ms fails the everyday-command release gate;
p95 at or above 100 ms requires phase evidence and a candidate. There
is no implementation A/B comparison. Revisit slower forms with a separate
phase probe on the same fixture. Check the host load before and after.

## Pilot and pending run

Pinned CLI `61fe01a237c790c14a9938121acbb2b7bb3750b3`, release
profile, clean build. The optimized Server dependencies are linked into the
isolated test harness. The final harness uses opt-level 0 for the test
target itself to shorten fixture compilation. The measured CLI remains
the clean release binary. The [fixture scripts](../fixtures/everyday-release/)
are applied from the pinned checkout before building the harness:

```sh
sh "$fixture/prepare.sh"
cargo rustc --locked --release -p azami --test cli_smoke --message-format=json -- -Copt-level=0
sh "$fixture/run.sh" "$clean_cli" "$test_executable" "$output" 20
```

Keep the clean CLI from a build made before applying the test overlay.
Use absolute executable paths. The script stores synthetic fixture output
locally, and a watchdog limits the run to approximately one minute.

A setup-only run on the build host attempted 35 forms twice. It recorded
68 successes, two `service_definition_conflict` refusals for `node show`,
and reached both Task-list variants with the 11,800-event fixture. The full
pilot took 1.72 s. An earlier pilot used legacy arguments from the previous
baseline. Those refusals are setup evidence and do not enter the timing
distribution. The pilot is not a release-gate sample. The representative
Book run is pending the shared measurement window. Successful
`node show` requires its own isolated login-service fixture.
