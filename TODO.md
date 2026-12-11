# TODO

## v0.0.2

Run the restart, deployment, and schema rollout checks with a server and
Worker on separate machines. Exercise SQLite and PostgreSQL 19 in separate
deployments.

- [ ] Verify that an active Run continues after restarting the server and the
  Worker separately.
- [ ] Replace the server and Worker during an active Run. Verify recovery
  without manual replay, duplicate input, or reconciliation:
  - [ ] Find and deliver Assignments whose Delivery has not started.
  - [ ] Hold pending Receipts and resend them after reconnecting.
  - [ ] Recover Reports by retrying with the original command ID.
  - [ ] Set a retry deadline that outlasts replacement. Verify that pending
    operations recover within that deadline.
- [ ] Measure deployment time through readiness and resumed Run progress.
  Set the release time limit before the trial, meet it on both databases,
  and record the times against the limit.
- [ ] Rehearse the [Ledger rollout](docs/operations/server.md#replace-the-server)
  on both backends. Stop the previous server, back up the Ledger, and start
  the replacement. Verify that startup applies only additive DDL within
  the migration budget. On a separate disposable deployment, test
  `azami server migrate` with additive DDL while the previous server is
  serving to verify [compatibility](docs/adr/0005-storage-and-speed.md#migrations-and-version-compatibility).
- [ ] Rehearse the [switch from a local container archive to a published
  image and rollback](docs/operations/server.md#replace-a-container-or-switch-to-a-published-image).
  After image publication, verify visibility and an anonymous pull of
  the recorded tag and digest.
- [ ] Rehearse fresh `brew install` and `brew upgrade` from the previous
  version on each supported Homebrew machine. Use a rehearsal tap with a formula
  pinned to the release candidate commit. Start the server and Worker with the
  resulting binary.
- [ ] Run `azami install hooks` and `azami uninstall hooks` with that Homebrew
  binary. Verify that both providers' receipt hooks round-trip and other
  settings are preserved.
- [ ] [Rehearse the release](docs/release.md#rehearse-without-publishing).
  Keep the cargo-dist plan for the Linux x86-64 and Apple silicon macOS
  [archives, runners, and checksums](docs/release.md#release-assets).
  Run the pre-push version check on the candidate manifest and lockfile
  and preview the notes from the intended version section.
- [ ] Run the [pre-release platform check](.github/workflows/platform-check.yml)
  on the intended `develop` commit. Record passing Linux and macOS jobs
  and the `azami-plugin` public API comparison.
- [ ] Obtain release approval and [publish v0.0.2](docs/release.md#prepare-and-publish-later-releases).
  Verify that CI passes on the exact `main` release commit before pushing the tag.
- [ ] After publication, verify that the tag points to the approved commit,
  the notes include upgrade instructions and known limitations, and both
  archives and checksums are available. Check each archive's checksum before
  installing. Smoke-test the CLI version, server readiness, and Worker
  connection on Linux and macOS. Record platform limits separately.
- [ ] Verify [Homebrew fresh installation and upgrade](docs/release.md#verify-homebrew-installation-and-upgrade)
  after the official tap updates. Verify mise resolves the release version
  and run the server and Worker smoke checks with the installed executable.

See the [release verification record](docs/release/v0-0-2.md#release-verification)
for the completed single-host and database CI checks. Direct TLS acceptance
passed [with SQLite in both placements](docs/release/v0-0-2.md#second-machine-acceptance-status)
and [with PostgreSQL 19 in the first placement](docs/experiments/formation/direct-tls-worker-acceptance.md#postgresql-19-live-delivery).

See the [v0.0.3 roadmap](docs/roadmap/v0-0-3.md) for deferred work, including
[repository shipping settings](docs/roadmap/v0-0-3.md#repository-shipping-policy)
and [passcode pairing](docs/roadmap/v0-0-3.md#private-network-pairing).
