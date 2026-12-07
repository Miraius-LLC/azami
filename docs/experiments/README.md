# Experiments

Keep a Markdown record for each question under its topic directory in
`docs/experiments/`. Use a descriptive file name without a date. Link
improvement experiments from their [decision records](decisions/README.md).
See [ADR 0005](../adr/0005-storage-and-speed.md#distribution-and-performance)
for guidance on selecting a workload and evaluating performance.

Record the conditions and decision criteria before collecting results. Add the
observed results and outcome to the record afterward. Keep failed and
inconclusive trials with the conditions that produced them.

## Record decisions

Before a performance change, refactor, dependency addition or replacement,
check change, or CI change, search [the decision records](decisions/) by
affected path and approach. Use a descriptive kebab-case file name without a
date under `docs/experiments/decisions/`. Keep one Markdown file per proposal
and update that file when its status changes.

Start the file with TOML front matter between lines containing only `+++`.
The optional Markdown body can hold further context.

```toml
+++
date = "2026-12-07"
area = "Checks"
title = "Example check improvement"
status = "On hold"
experiment = "Describe the approach, affected file:line, baseline, and conditions."
result = "Performance: not measured."
reason = "Revisit when the workload has a representative fixture."
+++
```

Use a date in `YYYY-MM-DD` format. Choose `Adopted`, `Declined`, `On hold`,
or `In progress` for the status. When a detailed experiment record exists,
add a `details` field with a Markdown link relative to the decision file.
Include units and sample counts for measured results. Mark missing evidence
`unverified` and unmeasured values `not measured`.

Run `cargo xtask decisions` to view the current table. Update individual
records as proposals change. The checked-in table is refreshed during
[release preparation](../release.md).

## Experiment record

| Record | Include |
| --- | --- |
| Question and decision criteria | Before measuring, state the hypothesis, the one factor to vary, the fixed conditions, the primary metric, the adoption threshold, the behavior to preserve, and the stop conditions. |
| Versions and conditions | Pin the baseline and candidate revisions. Record the machine, CPU, OS, Rust toolchain version, build profile, resource limits, concurrency, cache state, warm-up, sample count, and relevant background load. |
| Inputs | Record the fixture, its source or generation steps, parameters, seeds, and a content digest. Use the same inputs and workload for both sides of a comparison. |
| Entry point | Record the exact command, arguments, and setup needed to reproduce the run. Measure the entry point that users exercise when making a claim about their workload. |
| Results and outcome | Record the before and after values, units, sample counts, spread, and output comparison. Note failures, excluded samples and their reasons, remaining uncertainty, and the decision with its scope. |
| Original results | Keep small public inputs and raw outputs beside the record. For larger originals, use durable artifact storage and record a stable link or artifact ID, checksum, and access requirements. Publish only material that can be shared. |

## A/A and A/B comparisons

1. Run **A/A** using the same baseline revision on both sides with the intended
   harness, input, and conditions. Use it to check that the outputs agree and
   to estimate normal measurement variation. Investigate unexplained differences
   or excessive variation before interpreting an A/B result.
2. Run **A/B** with the baseline on one side and the candidate on the other.
   Keep the inputs, entry point, and setup fixed. Run each pair in alternating
   order: A then B, followed by B then A. Verify equivalent outputs, exit
   statuses, and error codes for matching cases.
3. Report the measured difference and its variation alongside the A/A spread
   and the predefined threshold. If the effect cannot be distinguished from
   ordinary variation, record it as inconclusive.

For CPU-bound work, use retired instructions as the primary metric, for
example `perf stat -e instructions:u`. Record elapsed wall time as supporting
evidence. For waits, report p50, p95, and p99 with units and sample counts.
[Linux perf stat manual](https://www.man7.org/linux/man-pages/man1/perf-stat.1.html)

## Separate concurrent workloads

Run the compared samples one at a time on the same measurement resources.
Keep unrelated builds, tests, and experiments off shared CPU, memory, storage,
or network resources that could affect the metric. When the workload itself
requires concurrency, set and record the same concurrency on both sides.
If interference cannot be controlled, record it and qualify the result.

Add the outcome and a link to the experiment in its decision record.
