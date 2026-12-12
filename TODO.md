# TODO

## v0.0.2

Close each item when the stated result holds. Record evidence in the
[v0.0.2 release record](docs/release/v0-0-2.md) or the linked experiment,
not here.

- [ ] Deliver to Claude Code and Codex through a Worker upgraded with
  Homebrew to the v0.0.2 candidate. Close when a live Delivery to each
  agent records a Receipt, including the first Codex sign-in and the
  folder and hook trust steps. The
  [version upgrade rehearsal](docs/experiments/config/homebrew-v002-version-upgrade-rehearsal.md)
  covers the upgrade itself.
- [ ] Measure cross-machine Delivery latency on SQLite and PostgreSQL 19
  across machines. Close when the stage breakdown is recorded next to the
  [single-host latency record](docs/experiments/formation/release-latency-p2.md)
  and any improvement chosen for v0.0.2 has shipped.
- [ ] Observe a Report retry that overlaps a server replacement on a live
  deployment. Close when the retry with the original command ID is
  recorded once after the replacement.
- [ ] [Switch from a local container archive to a published image and
  roll back](docs/operations/server.md#replace-a-container-or-switch-to-a-published-image).
  Close when an anonymous pull of the recorded tag and digest succeeds
  and the rollback restores the previous image.
- [ ] Obtain release approval and [publish v0.0.2](docs/release.md#prepare-and-publish-later-releases).
  Close when the [pre-release platform check](.github/workflows/platform-check.yml)
  and CI pass on the exact release commit and the tag points to that
  commit.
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
and the [release distribution rehearsal](docs/release/v0-0-2.md#release-distribution-rehearsal).
The [live Formation across two machines](docs/experiments/formation/live-formation-with-server-replacement.md)
records a coordinator assigning work across machines through a server
replacement.

See the [v0.0.3 roadmap](docs/roadmap/v0-0-3.md) for deferred work, including
[repository shipping settings](docs/roadmap/v0-0-3.md#repository-shipping-policy)
and [passcode pairing](docs/roadmap/v0-0-3.md#private-network-pairing).
