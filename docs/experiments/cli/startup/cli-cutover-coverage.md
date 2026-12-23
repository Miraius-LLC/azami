+++
date = "2026-12-24"
topic = "cli"
trial_kind = "latency"
title = "Measure previously unmeasured CLI cutover commands"
status = "In progress"
reason = "Fresh PostgreSQL 19 startup reached Ready in 53.2 ms p50 and 59.5 ms p95. An aged Worker restarted in a 297 ms median. Other command cohorts are pending."
+++

# Measure previously unmeasured CLI cutover commands

## Preregistration

Use the CLI and Server from `ca06ea977`, with a private HOME, loopback
listeners, and a disposable PostgreSQL 19 Ledger. Measure the foreground
command from spawn to exit. Report foreground Server startup through a
successful readiness response separately. Measure a first invocation
and 20 warm invocations per case. Use the midpoint median and nearest-rank
p95, and retain nonzero exits outside the success percentiles. Record host
load and defer sampling while a workspace build or check is running.

Use fresh settings and provider directories for local installer cases.
Keep authorization and target observations established outside the
timed calls for Formation commands. Report every requested route and
the reason for any missing timing. Separate mocked providers from real
provider launches, and live service management from invocation refusal.

## Conditions

- Apple Silicon Mac, M5 Pro, 18 logical CPUs (6 performance and 12
  efficiency), macOS 27.3 (26C62), Rust 1.100.1, Bun 1.5.0.
- Release CLI and Server at `ca06ea977cc4742a78a4ca3a456f6891f281d5af`.
  The test executable adds measurement calls to the existing fixtures.
  Node and Worker service measurements use a second release build with
  a dedicated LaunchAgent label. Plugin commands use that label too,
  because they inspect the local service while rendering their results.
- PostgreSQL 19.0 runs in a disposable local Linux VM container with a
  loopback listener. The startup cohort uses one new database per sample.
  Formation qualification uses an enrolled and seated fixture, and
  administrative qualification uses the existing private-CA fixture.
- Whole-process timings include startup, CLI work and output. Server
  start uses the first successful `/readyz` response, including up to
  one 15 ms fixture observation interval, and excludes shutdown.
  Configuration, skills and hooks use isolated local files. The Herdr
  plugin uses the distribution files with a fixture Herdr executable.
- The startup cohort ran in a gap between observed workspace jobs.
  Load was 8.42 / 16.81 / 17.17 over one, five and fifteen minutes.
  Later workspace jobs overlapped fixture qualification and blocked
  the remaining baseline collection. The numbers depend on this
  machine, its load and the fixture. A/A and A/B were not measured.

## Results

On a fresh PostgreSQL 19 database, `server start` reached Ready 21 of
21 times. First sample 56.066 ms, warm p50 53.169 ms, warm p95 59.493 ms,
warm range 48.721–60.248 ms.

The following rows are setup verification. The full cohorts remain
pending for these cases. The [busy local summary](../fixtures/cli-cutover-coverage/evidence/local-busy-qualification-summary.tsv)
contains 21 successful exits per case. Plugin install and uninstall had
warm p50 values of 118.771 ms and 97.367 ms against the fixture executable.

| Path | Qualification |
| --- | --- |
| Team list, Team rename, Member move by Role | One successful invocation each with a seated caller on PostgreSQL 19. |
| Server show, Server show config, Server Node list, add, cancel and delete | One successful invocation each with PostgreSQL 19 and the local TLS administration fixture. Node approval uses scripted PTY input and excludes human decision time. |
| Node add with an existing credential, repeat Node add, Worker restart, Worker stop, Node delete after stop | One successful invocation each with a dedicated LaunchAgent. Restart took 10.312 s in this qualification sample. |
| Skills read/show/install/uninstall, Hooks install/uninstall, Plugin install/uninstall, Config show | Verified in isolated local homes during other workspace activity. The first qualification exposed unsupported Claude skill directory overrides and missing bundled plugin files. The corrected fixture resolves both. |
| Server Node delete --all | The separate recovery fixture did not reach Ready. The release process returned `server_configuration_invalid` while loading its fixture TLS files. No reset timing was collected. |
| Fresh Node add | The service fixture starts with a saved, enrolled credential. Fresh registration needs an end-to-end requester and approval fixture with a working enrolled Worker. |
| Agent create | A genuine launch needs an isolated provider installation and login profile. No authorized disposable provider profile was available. |

[Original timings and checksums](../fixtures/cli-cutover-coverage/evidence)
and [reproduction steps](../fixtures/cli-cutover-coverage/README.md)
record per-invocation exits and load. The startup entry point is
`apps/azami/src/main.rs:1519`. Node service actions start at
`apps/azami/src/main.rs:3698`, and Server Node administration at
`apps/azami/src/code_enrollment/admin.rs:20`.

## Decision and revisit conditions

Keep the verified startup baseline. Measure the qualified cohorts on
the pinned release when workspace builds and checks permit about five
minutes of uninterrupted collection. Preserve separate process timings
for the first sample and 20 steady samples. Retry recovery coverage
when the private-CA fixture can start a disposable PostgreSQL registry
in recovery mode. Use a dedicated provider login profile for a genuine
Agent launch.

## Worker restart follow-up

Compare restart after 11 seconds of Ready service with a restart
immediately after the replacement is Ready. Use the same isolated
registered Node, PostgreSQL Ledger and launchd service. Keep the
11-second aging interval outside the timed command. Capture each
launchctl invocation from spawn through return with a disposable build
that adds timestamps and uses the dedicated service label.

The three pairs all completed successfully and produced a different
Ready Worker PID after each restart. The shared host was running other
workloads. Its one-minute load fell from 24.89 to 18.69 during the run.
The results are a diagnostic comparison on the same running service.

| Cohort | Samples | Command median (min–max) | launchctl kickstart median (min–max) |
| --- | ---: | ---: | ---: |
| Ready for at least 11 s | 3 | 297.0 ms (292.2–318.1) | 24.6 ms (23.8–25.8) |
| Restart immediately after the replacement is Ready | 3 | 10.286 s (9.325–10.301) | 10.009 s (9.023–10.022) |

The rapid restart spent 96.8–97.3% of its command time in the
`launchctl kickstart` invocation. The rest of the CLI and service
operations took 0.277–0.302 seconds. The age split is consistent with
the launchd spawn throttle documented in
[`Launchctl::output`](../../../../apps/azami/src/worker_service.rs#L167).
Use only the aged cohort in the command latency map. Leave the rapid
samples linked as a separate diagnostic. The uninstrumented cohort
also uses the 11-second wait outside the timed invocation.

- [Elapsed samples](../fixtures/cli-cutover-coverage/evidence/restart-age.tsv)
- [Manager phases](../fixtures/cli-cutover-coverage/evidence/restart-launchctl.tsv)
- [Host load](../fixtures/cli-cutover-coverage/evidence/restart-load.tsv)
