# Distribution experiments

Isolated release archive, installation, and upgrade checks and their timing records.

[Experiment guide](../README.md) · [Improvements index](../improvements/README.md)

## Records

- [Homebrew release archive installation and upgrade check for v0.0.2](homebrew-release-archive-rehearsal.md)
- [Homebrew source upgrade check for v0.0.2](homebrew-v002-upgrade-rehearsal.md)
- [Homebrew version upgrade check for v0.0.2](homebrew-v002-version-upgrade-rehearsal.md)
- [v0.0.2 release procedure check](v002-release-rehearsal.md)

<!-- Generated topic decisions -->

## On hold

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-12 | Wall | Homebrew release archive installation and upgrade timing baseline | On hold | The isolated archive check recorded one install or upgrade per scenario from different prefix states. | [Record](../distribution/homebrew-release-archive-rehearsal.md#decision) |
| 2026-12-12 | Wall | Homebrew source install and startup baseline | On hold | Cache reuse and queue admission differed across single samples. | [Record](../distribution/homebrew-v002-upgrade-rehearsal.md#trial-records) |
| 2026-12-12 | Wall | Homebrew version upgrade and readiness baseline | On hold | The isolated version upgrade check recorded individual startup and upgrade times without matched pairs. | [Record](../distribution/homebrew-v002-version-upgrade-rehearsal.md#trial-records) |
| 2026-12-12 | Wall | Homebrew live Delivery upgrade timing baseline | On hold | The live run verified Delivery and Receipt behavior and provides one upgrade duration. | [Record](../distribution/homebrew-v002-version-upgrade-rehearsal.md#trial-records) |

## Revisit conditions

- **Homebrew release archive installation and upgrade timing baseline** — Repeat the same archive versions and Homebrew commands with matched prefix and cache state, recording paired elapsed wall time. ([Record](../distribution/homebrew-release-archive-rehearsal.md#decision))
- **Homebrew source install and startup baseline** — Match cache state, exclude queue time, and compare repeated source installs and readiness samples on the same fixture. ([Record](../distribution/homebrew-v002-upgrade-rehearsal.md#trial-records))
- **Homebrew version upgrade and readiness baseline** — Repeat the version upgrade from the same copied keg and fixture with matched cache state, recording queue and readiness separately. ([Record](../distribution/homebrew-v002-version-upgrade-rehearsal.md#trial-records))
- **Homebrew live Delivery upgrade timing baseline** — Repeat the same live upgrade fixture under fixed cache and host conditions and preregister paired upgrade and reconnect timing criteria. ([Record](../distribution/homebrew-v002-version-upgrade-rehearsal.md#trial-records))
