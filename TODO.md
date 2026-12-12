# TODO

## v0.0.2

v0.0.2 is published. The [release notes](docs/release/v0-0-2.md#post-release-verification)
record the post-release verification of the archives, the official
Homebrew formula, the published server image, and a rollback from a
restored backup.

- [ ] Record a fresh installation from the official Homebrew tap. Close
  when an isolated Homebrew setup without GitHub credentials installs
  0.0.2, `brew list --versions azami` and `azami --version` report 0.0.2,
  and the [local server and Worker smoke checks](docs/getting-started.md#start-a-local-server)
  pass with the installed executable on Linux and macOS.

## v0.0.3

See the [v0.0.3 roadmap](docs/roadmap/v0-0-3.md) for deferred work, including
[repository shipping settings](docs/roadmap/v0-0-3.md#repository-shipping-policy),
[passcode pairing](docs/roadmap/v0-0-3.md#private-network-pairing), and
[Codex native delivery](docs/roadmap/v0-0-3.md#codex-native-delivery).

- [ ] Replace the `HOMEBREW_TAP_TOKEN` used by the
  [Homebrew update workflow](.github/workflows/homebrew-bump.yml) with a
  GitHub App or a deploy key. Close before the current token expires on
  2027-12-13, when a release updates the tap with the new credential.
- [ ] Measure each stage of Codex Delivery. Close when the
  [deferred measurement](docs/experiments/decisions/defer-codex-delivery-stage-measurement.md)
  meets its revisit conditions and its decision is updated with the
  stage results.
- [ ] Complete the [Phase 1 acceptance Run](docs/adr/0007-phase-1-scope-and-central-server.md#phase-1-acceptance)
  across three Nodes and two clients. Close when the
  [remaining acceptance task](openspec/changes/establish-formation-run-lifecycle/tasks.md#5-phase-1-acceptance)
  is checked.
- [ ] When v0.0.3 is released, remove the link to the
  [v0.0.3 release preview](docs/release/v0-0-3.md) from the
  [v0.0.2 release notes](docs/release/v0-0-2.md#known-limitations).
