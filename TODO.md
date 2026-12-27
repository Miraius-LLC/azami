# TODO

Each item is one goal. Remove it when its close condition is met and keep
evidence in the linked change, review, or experiment.

## Finish the Picker boundary

- [ ] Finish moving the remaining [Picker screen and settings presentation](openspec/changes/isolate-terminal-host-boundary/tasks.md#4-move-bundled-integration-behavior-behind-public-contracts) into the Herdr plugin. Close when Picker works through the public contracts, the core builds and passes its checks without the plugin, and the replaced wiring is removed.

## Talk without effort

This comes before every release item.

- [ ] Deliver Messages, Tasks, and Reports with their whole body and notify the sender when handoff fails. Close when the [delivery cases](openspec/changes/deliver-directly/tasks.md) pass on installed builds, including pickup in long Codex turns and after compaction, receipt verification after a lost acknowledgement, and withdrawal of undelivered failure notices. Resolve unknown Claude Code outcomes only when the original delivery has conclusive evidence. Decide the outcome of each delivery in [one place](docs/adr/0019-build-on-a-proven-foundation.md#decide-each-fact-in-one-place).
- [ ] Qualify cross-window seat recovery on installed builds and finish explicit fresh-seat transfers. Close when the [continuation cases](openspec/changes/rebind-member-session/tasks.md) cover ordinary terminals and Herdr, confirm that a resumed conversation keeps its Member, Messages, and Tasks, confirm the old window loses seat authority, and verify that `member move --fresh` transfers the seat to the new Member.
- [ ] Start the first Task automatically for a verified Codex seat in an ordinary Windows terminal. Close when the Member receives its first Task and returns a Result without Herdr or manual Task pickup. [Windows acceptance](openspec/changes/support-native-windows-worker/tasks.md)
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

- [ ] Verify install, registration, manual update, and uninstall with artifacts from one candidate in clean OS logins. Close when Homebrew on macOS and mise on Linux pass with working login startup, matching hooks and skills, and when the Windows WinGet candidate passes with public-root TLS, login startup, matching skills, and the manual Task and Result workflow, all without manual recovery. [Local updates](openspec/changes/converge-local-installations/tasks.md) · [Windows](openspec/changes/support-native-windows-worker/tasks.md)
- [ ] Replace the Server and Worker separately during work. Close when the [operational replacement checks](docs/experiments/server/operational-replacement-acceptance.md#passing-a-cycle) pass with TLS, a verified fallback, and uninterrupted effects and Receipts.

## Release

- [ ] Publish v0.0.3. On hold, with no date. Close when the [release criteria](docs/roadmap/v0-0-3.md), including the cross-machine workflows and full-day trial, pass on the release build.
