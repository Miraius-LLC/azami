# TODO

## v0.0.2

v0.0.2 is published. See the
[release notes](docs/release/v0-0-2.md#post-release-verification) for post-release verification.

## v0.0.3

See the [v0.0.3 roadmap](docs/roadmap/v0-0-3.md) for deferred work, including
[repository shipping settings](docs/roadmap/v0-0-3.md#repository-shipping-policy),
[passcode pairing](docs/roadmap/v0-0-3.md#private-network-pairing), and
[Codex native delivery](docs/roadmap/v0-0-3.md#codex-native-delivery).

- [ ] Make pairing output and input self-explanatory. Close when
  `azami worker pairing` labels the Node ID and the pairing input,
  `azami worker join` prompts for hidden input on a terminal, and piped
  input still works. Coordinate with the planned
  [private-network pairing](docs/roadmap/v0-0-3.md#private-network-pairing).
- [ ] Let a first-time user seat a newly started Codex pane without
  guessing. Close when `azami run panes` shows which panes cannot be
  seated yet and the next step for each one.
- [ ] Let a seated agent find its own Run and Member. Close when an agent
  in a verified pane can get its Run ID and Member ID without an Operator
  token, and an Operator command rejected in that pane points to the
  Member form of the command.
- [ ] Show that a foreground Worker is running. Close when `azami worker`
  reports on a terminal that it is connected and must stay open, reports
  a lost and restored connection, and keeps its diagnostic log events
  unchanged.
- [ ] Start the Worker automatically on Linux and macOS. Close when a user
  can install, check, and remove a per-user systemd unit or launchd agent
  with Azami, the Worker reconnects after a login or restart without
  manual environment variables, and the
  [getting-started guide](docs/getting-started.md#enroll-and-start-a-worker)
  leads first-time users through this setup.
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
