# Experiments

Use the topic index to find experiment records, the measurement index to
find timings and raw samples, and the decision index to see what was
adopted, declined, put on hold, or is in progress.

## Topic index

| Topic | Records |
| --- | --- |
| [Checks](check/README.md) | Workspace checks, build costs, test binaries, and CI caching. |
| [Client](client/README.md) | Latency of the shared Connect client. |
| [CLI](cli/README.md) | CLI presentation and runtime startup. |
| [Configuration](config/README.md) | Shared configuration loading. |
| [Distribution](distribution/README.md) | Release archive, installation, and upgrade rehearsals. |
| [Formation](formation/README.md) | Run replay, delivery acceptance, and agent identity. |
| [Herdr](herdr/README.md) | Host-provider observation and native agent session identity. |
| [Protocol](protocol/README.md) | Worker connection and observation wire contracts. |
| [Server](server/README.md) | Startup, replacement, and server-side recovery and projection. |
| [Worker](worker/README.md) | Enrollment, connection recovery, local binding, and observation continuity. |
| [Storage](storage/README.md) | SQLite ledger append, reads, and replay. |
| [Decisions](decisions/README.md) | Individual records for improvement proposals and their outcomes. |
| [Improvements](improvements/README.md) | Entry point for finding prior work by decision status. |

## Experiment contract

### Experiment record

Keep one Markdown record per experiment under its topic in
`docs/experiments/`. Use a descriptive kebab-case name and put the dates
in the record. Save the plan before measurement and append the outcome
afterward. Keep failed, interrupted, and inconclusive trials. If the
plan changes after collection starts, record the change and keep the
original cohort identifiable. See [ADR 0005](../adr/0005-storage-and-speed.md#distribution-and-performance)
for guidance on selecting a workload.

Use this order in completed records: **Preregistration**, **Conditions**,
**Results**, **Decision**, and **Revisit conditions**. For a rehearsal or
diagnosis, record the verification result and keep only applicable
sections. Preserve anchor IDs when reorganizing an existing record.

Record measurements, rehearsals, and live observations under
`docs/experiments/<topic>/`. Preserve adopted, declined, and deferred
approaches and failed attempts. Include the record and update the decision
index in the same change. A candidate that relies on this evidence or
records an improvement decision can ship only when its records and index
entries are complete.

### Preregistration

| Item | Record before measuring |
| --- | --- |
| Question | Hypothesis, the factor to vary, fixed conditions, primary metric, behavior to preserve, and adoption and stop criteria. |
| Versions and environment | Baseline and candidate commits and binary digests, platform, CPU, OS, toolchain, build profile, resource limits, cache state, concurrency, and expected background load. Check actual conditions when starting. |
| Fixture and entry point | Input source or generation steps, parameters, seeds, content digest, and the exact command and arguments. Use the entry point relevant to the claim and the same workload on both sides. |
| Sampling | Unit of a sample, counts for A/A and A/B, warm-ups, run order, and time or resource budget. Specify how to handle failed, invalid, interrupted, and unobserved runs. State what the sample count can support. |

### A/A and A/B comparisons

1. Run **A/A** with the same baseline revision on both sides. Verify
   equivalent outputs and measure ordinary variation with the intended
   fixture and harness. Investigate unexplained differences before
   interpreting A/B data.
2. Run **A/B** with the baseline and candidate under matched conditions.
   Alternate pair order (A then B, B then A) when the setup allows it.
   Compare normalized outputs, exit statuses, and error codes. Record and
   justify any normalization before measuring.
3. Report values and units, attempted and completed sample counts,
   observed spread, and the difference relative to A/A and the registered
   threshold. Record inconclusive results when the effect is within
   ordinary variation. Include failures and each exclusion reason.

Run paired samples one at a time on the same resources. Keep unrelated
builds, tests, and experiments off shared CPU, memory, storage, or network
resources that can affect the metric. When concurrency is part of the
workload, hold it fixed across conditions. Record any competing load and
qualify results when it cannot be controlled. For CPU-bound work use retired instructions where
available, for example `perf stat -e instructions:u`, with wall time
as supporting evidence. For waits, report p50, p95, and p99 with units and
sample counts. Mark tail estimates from small samples as descriptive.
[Linux perf stat manual](https://www.man7.org/linux/man-pages/man1/perf-stat.1.html)

### Raw records and cleanup

Keep small publishable fixtures and raw outputs beside the record.
Save larger originals in durable artifact storage and record a checksum
and a public link when available. For restricted originals, state which
records are unavailable and how authorized readers can obtain access.
For access, contact the project maintainers with the experiment link and
the archive checksum, sample journal checksum, or artifact ID. List the
public inputs and execution entry point separately. State which steps
require restricted materials, and mark missing originals as unverified. Use public-safe environment
descriptions and portable commands. Keep credentials, internal
hostnames and paths, and private raw records out of Git.

Before cleanup, identify experiment-owned processes and artifacts.
Stop the fixture, verify that listeners and resources have been released,
and preserve originals and checksums before removing disposable data.
Record the cleanup result separately from the experiment outcome, with
any remaining resources and why they were retained.

### Comparison figures

Generate comparison figures with `mise exec -- cargo xtask figures --write`
and check them with `mise exec -- cargo xtask figures`, as described in
[Development](../development.md#regenerate-figures). Store each figure's input
TOML and generated SVG together under `docs/assets/experiments/` and link
the SVG from its experiment record.
Link the source measurement and identify both conditions, units, sample
counts, and the spread or uncertainty shown. Use the same units and
scales for comparable panels. Check the generated SVG against the
registered measurements, and update the TOML and SVG together.

## Record decisions

Before a performance change, refactor, dependency change, or change to
checks or CI, search [the decision records](decisions/) by affected path
and approach. Use one Markdown file per proposal and update it when the
status changes. Set `status` to one of these four values.

- [Adopted](decisions/README.md#adopted)
- [Declined](decisions/README.md#declined)
- [On hold](decisions/README.md#on-hold)
- [In progress](decisions/README.md#in-progress)

Start the file with TOML front matter between lines containing only
`+++`. The optional Markdown body can hold further context.

```toml
+++
date = "2026-12-07"
area = "Checks"
topic = "check"
kind = "performance"
title = "Example check improvement"
status = "On hold"
experiment = "Describe the approach, affected file:line, baseline, and conditions."
result = "Performance: not measured."
reason = "The available fixture does not represent the workload."
revisit_when = "A representative fixture is available."
+++
```

Use a date in `YYYY-MM-DD` format and add a `details` field with a relative
Markdown link when a detailed experiment record exists. Include units,
sample counts, and the rationale or condition for revisiting. Use
`unverified` for missing evidence and `not measured` for unmeasured values.
Run `cargo xtask decisions` to preview the table. Run
`cargo xtask decisions --write` and include the refreshed index in the
same change as the decision records it describes.

Use `topic` for a folder name from the [topic index](#topic-index). The
generator uses it to place the decision in the corresponding topic page.
Use `kind` for `performance`, `correctness`, `operations`, `baseline`,
`verification`, `diagnosis`, `reproducibility`, or `design`. The `area`
field remains the display label in the decision table. Historical records
without a `topic` still appear in the global table.

Record comparison conditions under **Conditions** in an experiment. If
the decision itself is the evidence record, capture its conditions under
`[evidence]` in its TOML front matter. The fields are `baseline` and
`candidate` for measured commits, `environment` for a public description,
`samples` for counts with units, `aa_spread` for the observed baseline
spread and statistic, and `sha256` for the digest of the named evidence.
Omit fields that do not apply. Link tracked raw data or the detailed
experiment in `details`. Give a declined or deferred proposal a
`revisit_when` field when a specific condition is known.

## Measurement index

Conditions, sample counts, results, and original locations are recorded
in the linked records. A sample file below is linked only when it is
tracked in the repository.

| Area | Measurement record | Scope and recorded samples |
| --- | --- | --- |
| Checks | [Workspace check latency](check/workspace-check-latency-v0-0-1.md), [Apple Silicon workspace check](check/apple-silicon-macos-workspace-check.md), [limited debug information](check/limited-development-debug-info.md) | Check time, developer wait, macOS verification, and build profile effects. |
| Checks | [Storage test binaries](check/storage-integration-test-binaries.md), [Rust cache policy](check/shared-rust-cache-policy.md) | Test build cost and CI cache behavior. [Test binary samples](check/storage-integration-test-binaries.csv). |
| Client | [Connect client latency](client/connect-latency.md) | Shared client timings. [Samples](client/connect-latency-samples.csv). |
| Configuration and CLI | [CLI presentation](cli/cli-presentation-startup.md), [CLI runtime](cli/cli-runtime-startup.md), [shared configuration](config/shared-config-startup.md), [Homebrew upgrade rehearsal](distribution/homebrew-v002-upgrade-rehearsal.md) | Startup, installation, and output checks. [Presentation samples](cli/cli-presentation-startup-samples.csv). |
| Formation | [Formation acceptance](formation/single-host-acceptance.md), [timing procedure](formation/single-host-acceptance-timings.md), [direct TLS acceptance](worker/direct-tls-worker-acceptance.md) | Command, delivery, and deployment acceptance conditions. Consult the records for observed coverage. |
| Server | [SQLite startup](server/sqlite-startup-baseline.md), [provider latency](herdr/plugin-host-provider-latency.md) | Server start and readiness, and provider call overhead. |
| Storage | [SQLite ledger baseline](storage/sqlite-ledger-baseline.md), [ledger reads during replay](storage/ledger-replay-read.md) | Append, read, and replay costs. [Replay samples](storage/fixtures/ledger-replay/samples.csv). |

### Planned measurements

- [Server replacement preregistration](#server-replacement-preregistration).
  This template contains no measured results.

## Server replacement preregistration

Copy this section into the experiment record and fill in the values
before collecting samples. Use synthetic work and disposable databases.

| Field | Fill in before the run |
| --- | --- |
| Question and pass criteria | Can a Formation keep working through the replacement with no lost or duplicate delivery receipts or Member reports, unchanged work identity, and no manual recovery? Set interruption limits per operation and a deployment time limit. |
| Versions | Pin old and candidate commits, binary digests, protocol versions, and schema state. Register same-version replacement as A/A. List the compatible old-to-new pairs for A/B. Record unsupported paths and any migration that requires a separate maintenance trial. |
| Database and layout | Register each two-host layout, server and Worker roles, provider, and database version. Run SQLite and PostgreSQL as separate cohorts. Each old/new pair uses the same origin, TLS validation, credentials, and disposable ledger. SQLite uses one server-local file per trial. |
| Workload | Fix Run, Assignment, Worker and Member roles, synthetic inputs and digests, and stable operation IDs. Continue delivery, Member reports, Operator and Member reads, and a foreground check during the replacement. Keep the Worker and agent sessions running. |
| Boundaries | Register how to observe requests in flight at drain and replacement, including a delivery awaiting its receipt and a report awaiting its reply. Record the actual boundary reached. Mark trials that miss the intended boundary as unobserved. |
| Sample plan | Register A/A and A/B counts per database and layout, ordering, warm-ups, probe interval and deadlines, maximum trial duration, and the treatment of failures or missed boundaries. Record the load and use monotonic clocks for durations on each host. For cross-host timeline comparisons, record the clock offset and its uncertainty. |

### Timing and acceptance

- **Deployment time:** From acceptance of the pinned candidate SHA by the
  deployment command to the first successful readiness probe on the
  replacement process. Confirm its identity and sustained readiness.
  Record fetch, queue, build or package retrieval, drain, process
  replacement, migration, and startup boundaries where observable.
- **User-visible interruption:** For each operation at the same origin,
  record the last success, first and last failure or missed deadline,
  and first recovery success. Report the probe interval and the longest
  interruption. If no failure was sampled, record that observation
  with the probe interval. Measure readiness, Worker reconnection, and
  durable report or receipt convergence separately.
- **Correctness:** Match operation identities before and after the
  replacement. Check the ledger and local evidence for one durable
  result per receipt or report, continuing Formation work, and no manual
  repair. Record duplicates, losses, typed failures, and manual recovery
  as outcomes. Do not count manual recovery as automatic recovery.
- **Results and cleanup:** Record timestamps, counts, timings, exits,
  evidence references and checksums, remaining limitations, and the
  decision for each cohort. Save the originals and record the outcome
  of fixture teardown separately.
