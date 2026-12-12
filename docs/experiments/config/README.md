# Configuration experiments

Experiments for shared configuration in `packages/config`.

[Experiment guide](../README.md) · [Improvements index](../improvements/README.md)

## Records

- [Shared configuration startup latency](shared-config-startup.md)

<!-- Generated topic decisions -->

## On hold

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-09 | Latency | CLI language override vs. file discovery | On hold | Measured discovery cost relative to the override. Instruction medians exceeded A/A, but no CLI p95 crossed both the 1 ms and A/A criteria. | [Record](../config/shared-config-startup.md#trial-cli-config-discovery) |
| 2026-12-09 | Latency | Resolver defaults and layered inputs | On hold | Wall medians were within A/A. Instruction counts include harness setup and warm-up, so the batch timing does not attribute that excess to individual resolutions. | [Record](../config/shared-config-startup.md#trial-resolver-batch) |

## Revisit conditions

- **CLI language override vs. file discovery** — Repeat release help/version with all three isolated config fixtures and the same override or discovery inputs. Require matching output. Investigate wall p95 only above both 1 ms and the A/A p95 spread, and compare instruction medians against A/A separately. ([Record](../config/shared-config-startup.md#trial-cli-config-discovery))
- **Resolver defaults and layered inputs** — Repeat both resolution cases with identical typed inputs and output origins. Compare the timed batch median and the whole-process instruction median against their own A/A p95 spreads. Attribute setup separately before drawing a per-resolution conclusion. ([Record](../config/shared-config-startup.md#trial-resolver-batch))
