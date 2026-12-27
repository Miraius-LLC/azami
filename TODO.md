# TODO

Each item is one goal. Remove it when its close condition is met and keep
evidence in the linked change, review, or experiment.

## Talk without effort

This comes before every release item.

- [ ] Deliver Messages, Tasks, and Reports with their whole body. Close when [delivery checks](openspec/changes/deliver-directly/tasks.md#direct-delivery) confirm delivery after Claude Code resumes in another Herdr window, and continued delivery with correct waiting status on installed builds.
- [ ] Qualify cross-window seat recovery on installed builds. Close when the [continuation cases](openspec/changes/rebind-member-session/tasks.md) confirm that a verified resumed conversation retains its Member, Messages, and Tasks in ordinary terminals and Herdr, and the old window loses seat authority.
- [ ] Tell the coordinator when a verified Member turn ends without a Report for its Task. Close when the [turn completion cases](openspec/changes/notify-member-turn-ended/tasks.md) confirm that the coordinator receives one notice without polling.

## Respond at once

- [ ] Keep everyday commands responsive. Close when the warm median and p95 of the [baseline commands](docs/experiments/cli/startup/command-latency-baseline.md) that do not wait for a Delivery or Result are below 0.5 seconds in representative successful runs, and entries with p95 at or above 0.1 seconds have a measured cause and a decision.

## Keep contracts checked

- [ ] After v0.0.3, verify supported updates from the previous stable release.
  Close when the release checks compare protocol descriptors with that
  release, allow only listed retirements, and carry a Message, a Task, and a
  Result between the current Server and the previous CLI and Worker. A
  missing baseline must fail the check. v0.0.3 itself starts on a fresh
  Ledger with matching builds. [ADR 0003](docs/adr/0003-protocol-transport-and-auth.md#rpc-and-request-retirement)

## Install and stay current

- [ ] Qualify installation and use on one candidate in clean OS logins. Exercise install, registration, update, and uninstall through Homebrew and the Windows package. Verify login startup, matching hooks and skills, public-root TLS, and the [Windows Task-to-Result walkthrough](docs/architecture/agent-and-shell-integration.md#try-the-installed-windows-worker). On Linux, repeat the verified mise global-link walkthrough with the same candidate's archive. [Local updates](openspec/changes/converge-local-installations/tasks.md) · [Windows](openspec/changes/support-native-windows-worker/tasks.md)
- [ ] Replace the Server and Worker separately during work. Close when the [operational replacement checks](docs/experiments/server/operational-replacement-acceptance.md#passing-a-cycle) pass with TLS, a verified fallback, and uninterrupted effects and Receipts.

## Release

- [ ] Publish v0.0.3. On hold, with no date. Close when the [release criteria](docs/roadmap/v0-0-3.md), including the cross-machine workflows and full-day trial, pass on the release build.

Track deferred checks in the [next-release verification list](docs/roadmap/v0-0-3.md#next-release-verification).
