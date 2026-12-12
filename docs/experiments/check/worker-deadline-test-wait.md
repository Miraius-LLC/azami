+++
date = "2026-12-12"
topic = "check"
trial_kind = "wall"
title = "Remove duplicate deadline waits from locale checks"
status = "Adopted"
reason = "The selected tests passed at both revisions. Their combined median execution time fell by 3.371 seconds."
+++

# Remove duplicate deadline waits from locale checks

## Preregistration

Compare execution time for the same two CLI smoke tests. Preserve the
live deadline paths and both English and Japanese diagnostic checks.
A preregistered performance threshold is not recorded.

## Conditions

- Baseline: `6f3a6b49ba8d9b43fe8d27ab79057aaabe1c56d1`.
- Candidate: `aa3b9c500553cc18a66ffc082e50d0fbf8b3f679`.
- Targets at the candidate revision: `apps/azami/tests/cli_smoke.rs:1816`
  and `apps/azami/tests/cli_smoke.rs:2461`.
- One Apple M5 Pro running macOS 27.2.1, Rust 1.100.1 and Nextest 0.9.152.
  Both builds used the default test profile and one test thread. CPU
  affinity, other workloads, and system load were not recorded.

```sh
mise exec -- cargo nextest run --locked -p azami --test cli_smoke \
  -E 'test(=report_retry_diagnostic_requires_the_original_stdin) | test(=worker_connection::coordinator_assigns_and_assignee_reads_and_reports_from_verified_panes)' \
  --test-threads=1
```

## Results

The candidate runs each live deadline scenario once and checks both
localized renderings without another socket wait. The selected tests
passed in all three sequential samples per revision. Compilation is
outside these elapsed times.

| Test | Base samples (s) | Candidate samples (s) |
| --- | --- | --- |
| Report retry diagnostic | 1.590, 1.595, 1.596 | 0.544, 0.547, 0.546 |
| Worker connection and Member reporting | 12.268, 12.278, 12.261 | 9.786, 9.940, 9.982 |
| Combined Nextest execution | 13.859, 13.874, 13.857 | 10.331, 10.488, 10.528 |

The combined median fell by 3.371 seconds. Each revision ran as a block
and the baseline samples spanned 0.017 seconds. Matched A/A or A/B pairs
and their paired spread were not measured. The comparison describes the
two selected tests and includes the removal of four duplicate waits.
The [Member Report fixture observation](../decisions/split-member-report-cli-fixture.md#baseline-timing-observation)
uses the same baseline and records the separate SQLite and PostgreSQL runs.
Machine dependence is undetermined.

The sample values were retained in the repository in the corresponding
[transport test record](../decisions/separate-worker-transport-tests.md#related-deadline-test-change).
The copy of that record at revision `194fc8ee` has SHA-256
`cec238f9843a738f20282f4bd0493e313b6286a9c36ba30b6367557eaefe8470`. The individual Nextest logs and their
SHA-256 are Unverified.

## Decision

Adopt the narrower waits. The combined execution time fell and the
candidate preserved both live deadline assertions and localized rendering
checks.
