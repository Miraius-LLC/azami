# TODO

## v0.0.2

Close each item when the stated result holds. Record evidence in the
[v0.0.2 release record](docs/release/v0-0-2.md) or the linked experiment,
not here.

- [ ] Observe a Report retry that overlaps a server replacement on a live
  deployment. Close when the retry with the original command ID is
  recorded once after the replacement.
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
  after the official tap updates. Close when mise resolves the release
  version and the installed executable passes the server and Worker smoke
  checks.

Completed checks are recorded in the release record:
[server replacement and recovery](docs/release/v0-0-2.md#server-replacement-and-recovery),
[live VM acceptance](docs/release/v0-0-2.md#live-vm-acceptance),
[second-machine acceptance](docs/release/v0-0-2.md#second-machine-acceptance-status),
the [Homebrew pre-release rehearsal](docs/release/v0-0-2.md#homebrew-pre-release-rehearsal),
the [release distribution rehearsal](docs/release/v0-0-2.md#release-distribution-rehearsal),
the [live Delivery and Receipt after a Homebrew upgrade](docs/experiments/config/homebrew-v002-version-upgrade-rehearsal.md#live-delivery-and-receipt-follow-up),
and the [cross-machine Delivery latency](docs/experiments/formation/cross-machine-delivery-latency.md#release-decision-inputs).
The [live Formation across two machines](docs/experiments/formation/live-formation-with-server-replacement.md)
records a coordinator assigning work across machines through a server
replacement.

See the [v0.0.3 roadmap](docs/roadmap/v0-0-3.md) for deferred work, including
[repository shipping settings](docs/roadmap/v0-0-3.md#repository-shipping-policy)
and [passcode pairing](docs/roadmap/v0-0-3.md#private-network-pairing).
