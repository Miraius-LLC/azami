# CLI experiments

Experiments for the command-line interface in `apps/cli`.

[Experiment guide](../README.md) · [Decision index](../decisions/README.md)

## Records

- [CLI presentation startup](cli-presentation-startup.md)
- [CLI runtime startup](cli-runtime-startup.md)

## Raw samples

- [cli-presentation-startup-samples.csv](cli-presentation-startup-samples.csv)

<!-- Generated topic decisions -->

## Adopted

| Date | Area | Kind | Improvement | Experiment and conditions | Evidence | Result | Rationale or revisit condition | Details |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 2026-12-11 | CLI | Performance | [Reduce CLI runtime startup cost](../decisions/cli-runtime-startup.md) | Compare synchronous help and version output, then a one-worker Tokio runtime for short-lived commands, against the current CLI. | — | With 30 A/B pairs per case, synchronous help and version saved 8.70–9.39% of instructions. One worker then saved 5.45% for config explain and 5.67% for status against an unavailable endpoint. Output and exits matched. | Both changes exceeded the preregistered instruction threshold. Keep the default worker count for Server and Worker. Shared-machine elapsed-time variation limits timing claims. | [See decision record](../decisions/cli-runtime-startup.md) |
| 2026-12-08 | CLI | Performance | [Share the parsed CLI message catalog](../decisions/shared-cli-presentation-catalog.md) | Compare the debug version command on the base and on the CLI presentation implementation. Use the same Japanese display locale and require byte-for-byte output equivalence. | — | The median instruction count increases 3.94% in 40 alternating pairs, within the 5% tolerance. Output and exit status match. Release startup and network latency are unmeasured. | Help and terminal diagnostics can share the parsed product catalog within an invocation. | [See decision record](../decisions/shared-cli-presentation-catalog.md) |

## Declined

| Date | Area | Kind | Improvement | Experiment and conditions | Evidence | Result | Rationale or revisit condition | Details |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |

## On hold

| Date | Area | Kind | Improvement | Experiment and conditions | Evidence | Result | Rationale or revisit condition | Details |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |

## In progress

| Date | Area | Kind | Improvement | Experiment and conditions | Evidence | Result | Rationale or revisit condition | Details |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |

## Revisit conditions

| Improvement | Condition or rationale |
| --- | --- |
