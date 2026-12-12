# TODO

## v0.0.2

This checklist tracks the remaining v0.0.2 release and distribution checks.
Record results in the [release notes](docs/release/v0-0-2.md) or the linked
experiment when each check meets its completion criteria.

- [ ] Obtain release approval and [publish v0.0.2](docs/release.md#prepare-and-publish-later-releases).
  Close when the [pre-release platform check](.github/workflows/platform-check.yml)
  and CI pass on the exact release commit and the tag points to that
  commit.
- [ ] [Publish the server image](docs/operations/server.md#verify-and-publish-a-release-image)
  for the release tag from the default branch. Close when the publish run
  records the tag and registry digest, the package is public, and an
  anonymous pull of that tag and digest succeeds.
- [ ] [Switch from a local container archive to the published image and
  roll back](docs/operations/server.md#replace-a-container-or-switch-to-a-published-image).
  Close when the deployment runs the recorded tag and digest and the
  rollback restores the previous image.
- [ ] Verify the published release. Close when the notes include upgrade
  instructions and known limitations, both archives and checksums are
  available and match, and the CLI version, server readiness, and Worker
  connection smoke checks pass on Linux and macOS.
- [ ] Verify [Homebrew fresh installation and upgrade](docs/release.md#verify-homebrew-installation-and-upgrade)
  after the official tap updates. For both a fresh install and an upgrade,
  confirm that `brew list --versions azami` and `azami --version` report the
  release version and that the installed executable passes the server and
  Worker smoke checks.

For completed checks, see the
[server replacement and recovery](docs/release/v0-0-2.md#server-replacement-and-recovery),
[live VM acceptance](docs/release/v0-0-2.md#live-vm-acceptance), and
[second-machine acceptance](docs/release/v0-0-2.md#second-machine-acceptance-status)
sections of the release notes. The
[live Formation record](docs/experiments/formation/live-formation-with-server-replacement.md)
covers cross-machine Assignments and a
[Report retry during a replacement](docs/experiments/formation/live-formation-with-server-replacement.md#report-retry-during-a-live-replacement).
For installation evidence, see the
[release distribution rehearsal](docs/release/v0-0-2.md#release-distribution-rehearsal),
[Homebrew rehearsal](docs/release/v0-0-2.md#homebrew-pre-release-rehearsal), and
[post-upgrade Delivery and Receipt check](docs/experiments/distribution/homebrew-v002-version-upgrade-rehearsal.md#live-delivery-and-receipt-follow-up).
The [cross-machine Delivery measurements](docs/experiments/formation/cross-machine-delivery-latency.md#release-decision-inputs)
record the observed latency and follow-up work.

See the [v0.0.3 roadmap](docs/roadmap/v0-0-3.md) for deferred work, including
[repository shipping settings](docs/roadmap/v0-0-3.md#repository-shipping-policy)
and [passcode pairing](docs/roadmap/v0-0-3.md#private-network-pairing).
