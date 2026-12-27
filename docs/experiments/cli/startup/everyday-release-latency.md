+++
date = "2026-12-28"
topic = "cli"
trial_kind = "latency"
title = "Screen everyday CLI commands before release"
status = "Adopted"
reason = "All 34 successful forms were below the 100 ms p95 threshold on the fixed release screen."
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

## Conditions and pilot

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
distribution. The pilot is not a release-gate sample. A successful `node show` needs an isolated login-service fixture.

The measured Mac used Apple M1 Max, 10 logical CPUs, Darwin 27.3.0, and
Rust 1.101.0. One-minute load was 6.34 at the beginning and 5.89 at the
end. The shared queue was empty and no compiler process was present before
the run. The Server used a loopback HTTP listener, a disposable file-backed
SQLite Ledger, and a replayable synthetic Herdr observation. Two setup
attempts ended before any timed command: the noninteractive shell lacked
`sysctl` on PATH, and the transferred test executable needed its pinned
Herdr manifest at the compiled fixture path. The accepted run supplied
the system utility path and a temporary link to a copy of that manifest.


## Results

The run finished in 10.71 seconds. It attempted 35 forms 21 times,
including the first observation. All 34 successful forms had warm p50
and p95 below 100 ms. The maximum warm p95 was 28.441 ms and the maximum
warm observation was 33.520 ms, both for Team create. The maximum first
observation was 65.514 ms for Task list with 11,800 Ledger events. No
successful observation exceeded 500 ms. No successful form requires phase
attribution at the registered thresholds.

| Command | Warm n | p50 (ms) | p95 (ms) | Warm max (ms) |
| --- | ---: | ---: | ---: | ---: |
| `config-show` | 20 | 9.544 | 14.735 | 17.799 |
| `member-add` | 20 | 13.193 | 16.366 | 26.215 |
| `member-delete` | 20 | 13.535 | 15.565 | 15.925 |
| `member-list` | 20 | 12.612 | 14.664 | 17.346 |
| `member-move` | 20 | 14.461 | 20.003 | 26.204 |
| `member-show` | 20 | 13.129 | 16.512 | 17.158 |
| `message-history` | 20 | 12.497 | 15.699 | 19.282 |
| `message-list` | 20 | 13.496 | 18.676 | 21.714 |
| `message-read` | 20 | 12.477 | 14.265 | 15.698 |
| `message-read-id` | 20 | 12.697 | 13.851 | 14.028 |
| `message-write` | 20 | 14.379 | 16.154 | 32.313 |
| `pane-list` | 20 | 12.512 | 17.934 | 18.274 |
| `root-help` | 20 | 9.915 | 13.411 | 30.047 |
| `server-check-config` | 20 | 10.536 | 11.336 | 11.494 |
| `server-check-ready` | 20 | 10.737 | 12.477 | 18.209 |
| `setup-help` | 20 | 10.334 | 11.838 | 13.747 |
| `skills-read-member` | 20 | 9.317 | 11.008 | 16.164 |
| `skills-show` | 20 | 9.522 | 10.882 | 13.967 |
| `task-cancel` | 20 | 13.316 | 20.567 | 24.035 |
| `task-close` | 20 | 13.518 | 19.353 | 21.139 |
| `task-create` | 20 | 13.724 | 15.203 | 17.949 |
| `task-list` | 20 | 12.462 | 14.309 | 17.236 |
| `task-list-all` | 20 | 13.787 | 17.061 | 25.580 |
| `task-list-all-history` | 20 | 15.154 | 18.016 | 20.204 |
| `task-list-history` | 20 | 14.459 | 15.826 | 18.096 |
| `task-read` | 20 | 13.040 | 15.090 | 21.532 |
| `task-wait-existing` | 20 | 13.966 | 15.199 | 19.519 |
| `task-write-progress` | 20 | 13.107 | 16.043 | 20.512 |
| `task-write-result` | 20 | 12.852 | 16.300 | 20.653 |
| `team-create` | 20 | 20.292 | 28.441 | 33.520 |
| `team-list` | 20 | 12.452 | 14.767 | 14.965 |
| `team-rename` | 20 | 12.858 | 16.327 | 18.099 |
| `team-show` | 20 | 13.010 | 14.511 | 14.980 |
| `version` | 20 | 9.938 | 12.629 | 14.847 |

The 21 `node show` attempts returned `service_definition_conflict` (exit 5).
This fixture cannot provide a successful timing for the registered local
service. The raw refusal samples remain available. Interactive enrollment,
service mutations, and commands intentionally waiting for a Delivery or
Result are outside the everyday screen. The existing-Result case measures
a read with a Result already in the Ledger.

The within-run spread is in the [summary TSV](../fixtures/everyday-release/evidence/book-summary.tsv).
The two warm halves provide a same-run variation check. There were no
independent replicated deployments or paired baseline and candidate runs.
See the [raw samples](../fixtures/everyday-release/evidence/book-samples.tsv).

| Original | SHA-256 |
| --- | --- |
| `samples.tsv` | `c79c63064c93e71505fb195eddd4b88dbfc0fdc6e9310d30581c00446a358c65` |
| `summary.tsv` | `708e395c17cdab47474408c49b1eb194b008d513feb518558f1673ce4edda949` |
| `fixture.private` | `0b0386e85dd373bc7c69d59f75506cfcc2ca9fb138c1a03c0a5f9f1190707f2e` |
| Clean CLI | `98ddbbe542ba9c3bb879fab55a9d1a10f28b6e8cbfc25c1a7878a2b68f1a49a2` |
| Isolated fixture | `90dad46deead1b8b888936f3772b155816b9ceb1fc6f545b341e29d044fd128d` |

## Decision

Keep the current implementation for the measured command forms. This
checks an idle-build window on one Mac with an isolated SQLite Ledger.
Normal-service `node show`, remote HTTPS, and PostgreSQL remain distinct
conditions. See the [follow-up](everyday-remote-latency.md) for successful
Node status measurements, the cross-host PostgreSQL run, and the TODO
decision.

## Revisit conditions

Repeat on the same command forms with an isolated registered login service
for `node show`. Compare warm p50, p95, and maximum with the same limits.
