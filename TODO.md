# TODO

## v0.0.2

Run the restart, deployment, and schema rollout checks with a server and
Worker on separate machines. Exercise SQLite and PostgreSQL 19 in separate
deployments.

- [ ] Verify that an active Run continues after restarting the server and the
  Worker separately.
- [ ] Replace the server and Worker during an active Run. Verify recovery
  without manual replay or reconciliation:
  - [ ] Find and deliver Assignments whose Delivery has not started.
  - [ ] Hold pending Receipts and resend them after reconnecting.
  - [ ] Recover Reports by retrying with the original command ID.
  - [ ] Set a retry deadline that outlasts replacement. Verify that pending
    operations recover within that deadline.
- [ ] Measure deployment time through readiness and resumed Run progress.
  Set the release time limit before the trial and meet it on both databases.
- [ ] Rehearse a live [Ledger schema rollout](docs/adr/0005-storage-and-speed.md#migrations-and-version-compatibility).
  Apply only additive DDL with `azami server migrate` while the previous
  server is serving. Switch versions in a separate step while the Run continues.
- [ ] Rehearse fresh `brew install` and `brew upgrade` from the previous
  version on each supported Homebrew machine. Use a rehearsal tap with a formula
  pinned to the release candidate commit. Start the server and Worker with the
  resulting binary.
- [ ] Run `azami install hooks` and `azami uninstall hooks` with that Homebrew
  binary. Verify that both providers' receipt hooks round-trip and other
  settings are preserved.
- [ ] [Rehearse the release](docs/release.md#rehearse-without-publishing).
  Verify the artifact plan and release version, and preview the release notes.
- [ ] After release approval, [publish v0.0.2](docs/release.md#prepare-and-publish-later-releases).
  Verify the tag, notes, archives, and checksums, then smoke-test the installed
  CLI, server, and Worker through the archive, the published Homebrew tap,
  and mise.

See the [release verification record](docs/release/v0-0-2.md#release-verification)
for the completed single-host and database CI checks. Direct TLS acceptance
passed [with SQLite in both placements](docs/release/v0-0-2.md#second-machine-acceptance-status)
and [with PostgreSQL 19 in the first placement](docs/experiments/formation/direct-tls-worker-acceptance.md#postgresql-19-live-delivery).

See the [v0.0.3 roadmap](docs/roadmap/v0-0-3.md) for deferred work, including
[repository shipping settings](docs/roadmap/v0-0-3.md#repository-shipping-policy)
and [passcode pairing](docs/roadmap/v0-0-3.md#private-network-pairing).
