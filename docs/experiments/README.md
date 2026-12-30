# Experiments

Find records by workspace area, performance decisions by outcome, and
measurement evidence by workload. Historical fixture commands use the tools
and source revision recorded for their trial. See the
[development setup](../development.md#set-up-and-check-a-checkout) for current
checkout requirements.

<a id="topic-index"></a>

## Index by area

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
| [Application](application/README.md) | Formation command and status projections. |
| [Decisions](decisions/README.md) | Historical decision records and their outcomes. |
| [Improvements](improvements/README.md) | Generated performance and latency trial index. |

<a id="experiment-contract"></a>

## Shared experiment contract

### Scope

Record every performance or latency trial, including related prototypes,
investigations, and diagnoses. Keep successful, declined, deferred,
stopped, and unmeasurable attempts, as well as baseline-only observations
and A/A runs. The scope includes timing and wait time, retired instructions,
CPU time, memory (including RSS), I/O, size, and CI or test duration. Include
an attempt when it measured, compared, or aimed to measure speed or cost.

Keep other diagnoses, correctness and data decisions, operations,
structural work, and documentation in their existing package records,
review documents, design documents, or ADRs.

### Experiment record

Keep related trials together in a Markdown record under
`docs/experiments/<area>/<subject>.md` with a descriptive kebab-case name.
Use this order for completed records: **Preregistration**, **Conditions**,
**Results**, **Decision**, and **Revisit conditions**. Retain anchors when
updating existing records. Keep the original plan and cohorts identifiable
and append dated outcomes or corrections without erasing earlier values.

Use the owning workspace crate as the area when applicable. Azami uses
`check` and `distribution` for cross-workspace check and packaging trials.
Use one level by default. Add a second level for a feature only when it
helps readers find records, register its name in the area index, and
avoid deeper levels and empty directories. Keep individual records in
the areas and use `improvements/README.md` as the central index. Existing
decision files can retain their locations.

Record the conclusion, values, conditions, original data references,
and SHA-256 in the repository. A conclusion available only in a
handoff, report, evidence store, or conversation is missing from the
project record.

### Required fields

Every new or updated trial row must lead to a record with these nine
items. Historical rows may have gaps while their records are being
brought up to this format.

| Item | What to record |
| --- | --- |
| Method and decision | The approach and one of the seven decision values below. |
| Target | The repository-relative `file:line` of the code or entry point under test. |
| Revisions | Baseline and candidate commits. |
| Machine conditions | Public machine role or label, VM conditions, CPU range, colocated activity, and load. |
| Result | Units, paired sample counts, A/A spread, and A/B values. Distinguish measurements, estimates, and hypotheses. |
| Reason | Why the outcome or decision follows from the evidence. |
| Machine dependence | Whether the result depends on the machine, is independent of it, or is undetermined. |
| Originals | Paths for tracked raw data and SHA-256 for the originals. |
| Revisit conditions | For Declined, On hold, and Stopped, give the comparable input, entry point, metric, and preregistered criterion for reopening. |

Use `Not measured` for unmeasured values, `Unverified` for values that
cannot be confirmed from the originals, and `No machine conditions recorded`
for missing machine information. Use the separate **Unverified** decision
only when the trial or decision took place and its original evidence
was lost, leaving the outcome indeterminate.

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

Historical TypeScript fixtures and their shell launchers are available at
[`0f062f052:docs/experiments`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments).
Use that revision for the fixture commands in those records. New fixtures
use Rust, with POSIX sh reserved for thin command launchers.

Keep small publishable fixtures and raw outputs beside the record.
Azami stores larger originals in durable artifact storage. Record SHA-256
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

<a id="record-decisions"></a>

## Record improvement decisions

The [central index](improvements/README.md) and area tables use
`Date | Category | Title | Decision | Reason | Details`.
**Category** is the area directory in the central index and the trial
kind in each area index. Use the decision date for decided trials and the
observation date for baselines, diagnoses, and stops. Use `Unknown` when
the date cannot be established.

| Decision | When to use it |
| --- | --- |
| Adopted | The effect was verified and the proposal was adopted. |
| Declined | The trial was run and the proposal was rejected. |
| On hold | A decision is pending, the record is a baseline or A/A without an adoption decision, or a proposal has not been prototyped. Record how to revisit it. |
| In progress | Measurement is still under way at the time of reporting. |
| Stopped | Prototyping or measurement ended early. Record why it stopped and when to revisit it. |
| Unmeasurable | Measurement was attempted but the necessary conditions could not be established. |
| Unverified | The trial or decision took place and its originals were lost, so its outcome cannot be established. Use On hold for baseline observations and untried proposals. |

Start a performance trial record with TOML front matter between lines
containing only `+++`. Use `topic` for its area and `trial_kind` for its
primary metric or purpose. Azami uses `latency`, `instructions`, `cpu`,
`wall`, `memory`, `io`, `size`, `ci-time`, and `diagnosis`.
Leave `trial_kind` unset for records outside the scope of the index.

```toml
+++
date = "Unknown"
topic = "check"
trial_kind = "ci-time"
title = "Measure a cold workspace check"
status = "On hold"
reason = "A representative check fixture is pending."
revisit_when = "Run the workspace check on the pinned fixture and compare paired wall time against the preregistered threshold."
+++
```

For a record with multiple trials, use one `[[trials]]` TOML table
per trial. Repeat the same fields inside each table and use `anchor`
to link to the supporting heading or table row. Choose lowercase
letters, digits, and hyphens for anchors. Keep dates, reasons, decisions,
and revisit conditions specific to each trial, including unsuccessful
attempts. Use either the single-trial form above or `[[trials]]` in
a file.

Keep the nine required items in the linked record. The same front matter
generates both tables. Use `cargo xtask decisions` to preview the central
index and `cargo xtask decisions --write` to refresh both index levels.

| When | Who | Action |
| --- | --- | --- |
| Before measuring | Trial owner | Preregister the record and index row as On hold or In progress. Include the criteria. |
| At the decision | Trial owner | Update the record and generated row in the same candidate that ships the decision. Append dated results and the decision to a previously On hold record. |
| When reporting | Member | Include the record location and index row in progress and result reports. |
| Before declining an improvement | Trial owner and independent reviewer | Have a reviewer independent of the implementation and measurement verify that the measurement method supports declining the change. |
| Before shipping | Release coordinator | Check that every included performance trial has a row and that its decision agrees with the candidate, including documentation-only candidates that ship an evidence-based conclusion. |
| When copying values from temporary storage | Trial owner | Copy the originals to durable artifact storage and record SHA-256 before temporary retention expires. Leave the temporary originals in place. |

Ship a settled performance decision only with its completed row and
matching status.

<a id="measurement-index"></a>

## Index of speed and cost measurements

Conditions, sample counts, results, and original data references are recorded
in the linked records. A sample file below is linked only when it is
tracked in the repository.

| Area | Measurement record | Scope and recorded samples |
| --- | --- | --- |
| Checks | [Workspace check latency](check/workspace-check-latency-v0-0-1.md), [Apple Silicon workspace check](check/apple-silicon-macos-workspace-check.md), [limited debug information](check/limited-development-debug-info.md) | Check time, developer wait, macOS verification, and build profile effects. |
| Checks | [Storage test binaries](check/storage-integration-test-binaries.md), [Rust cache policy](check/shared-rust-cache-policy.md) | Test build cost and CI cache behavior. [Test binary samples](check/storage-integration-test-binaries.csv). |
| Client | [Connect client latency](client/connect-latency.md) | Shared client timings. [Samples](client/connect-latency-samples.csv). |
| Configuration and CLI | [CLI presentation](cli/startup/cli-presentation-startup.md), [CLI runtime](cli/startup/cli-runtime-startup.md), [shared configuration](config/shared-config-startup.md) | Startup and output checks. [Presentation samples](cli/startup/cli-presentation-startup-samples.csv). |
| Distribution | [Homebrew upgrade rehearsal](distribution/homebrew-v002-upgrade-rehearsal.md) | Upgrade durations and timing boundaries. |
| Formation | [Cross-machine Delivery](formation/cross-machine-delivery-latency.md), [release latency](formation/release-latency-p2.md), [Formation acceptance](formation/single-host-acceptance.md), [timing procedure](formation/single-host-acceptance-timings.md), [direct TLS acceptance](worker/direct-tls-worker-acceptance.md) | Command, delivery, and deployment acceptance conditions. Consult the records for observed coverage. |
| Server | [SQLite startup](server/sqlite-startup-baseline.md), [provider latency](herdr/plugin-host-provider-latency.md) | Server start and readiness, and provider call overhead. |
| Storage | [SQLite ledger baseline](storage/sqlite-ledger-baseline.md), [ledger reads during replay](storage/ledger-replay-read.md) | Append, read, and replay costs. [Replay samples](storage/fixtures/ledger-replay/samples.csv). |

### Planned measurements

- [Server replacement preregistration](#server-replacement-preregistration).
  This template contains no measured results.

### Server replacement preregistration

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

#### Timing and acceptance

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
