# Distribution experiments

Release archive, installation, and upgrade rehearsals.

[Experiment guide](../README.md) · [Decision index](../decisions/README.md)

## Records

- [Homebrew source upgrade rehearsal for v0.0.2](homebrew-v002-upgrade-rehearsal.md)
- [Homebrew version upgrade rehearsal for v0.0.2](homebrew-v002-version-upgrade-rehearsal.md)
- [v0.0.2 release rehearsal](v002-release-rehearsal.md)

<!-- Generated topic decisions -->

## Adopted

| Date | Area | Kind | Improvement | Experiment and conditions | Evidence | Result | Rationale or revisit condition | Details |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 2026-12-12 | Distribution | Operations | [Install with Homebrew from public release archives](../decisions/install-homebrew-from-release-archives.md) | Replace the source formula with a formula backed by the public release archives for Apple silicon macOS and x86-64 Linux. Verify formula updates using fixtures. | — | Before advancing the tap, the publication workflow compares the SHA-256 digests in the public release asset metadata with the downloaded checksum files. Fixtures cover source migration, idempotence, and downgrade prevention. Installing or upgrading from the published archive formula remains unverified. | Install the same release binaries as direct downloads over HTTPS. The source formula required repository access and a Cargo build on each installation machine. | [See decision record](../decisions/install-homebrew-from-release-archives.md) |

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
