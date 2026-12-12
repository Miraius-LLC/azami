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

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-11 | Instructions | Reduce CLI runtime startup cost | Adopted | Both changes exceeded the preregistered instruction threshold. Keep the default worker count for Server and Worker. Shared-machine elapsed-time variation limits timing claims. | [Record](../decisions/cli-runtime-startup.md) |
| 2026-12-08 | Instructions | Share the parsed CLI message catalog | Adopted | Help and terminal diagnostics can share the parsed product catalog within an invocation. | [Record](../decisions/shared-cli-presentation-catalog.md) |
