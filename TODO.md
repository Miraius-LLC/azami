# TODO

Each item is one goal. Remove it when its close condition is met and keep
evidence in the linked change, review, or experiment.

## Rebuild from the end-to-end baseline

- [ ] Continue rebuilding against the [end-to-end baseline](docs/independent-e2e.md#read-the-results).
  Finish recognition for windows that open before the Worker and keep seat
  selection tied to the current conversation. Finish the remaining
  [Picker command wiring](openspec/changes/isolate-terminal-host-boundary/tasks.md#4-move-bundled-integration-behavior-behind-public-contracts).
  Then consolidate seat authority, seating changes, and conversation recovery
  before consolidating Task delivery and cancellation and settling Message
  and Report outcomes. Close each stage when its
  failing scenarios pass, preceding successes still hold, and the replaced
  decision logic is removed.
  [ADR 0019](docs/adr/0019-build-on-a-proven-foundation.md#decide-each-fact-in-one-place)

## Talk without effort

This comes before every release item.

- [ ] Deliver Messages, Tasks, and Reports with their whole body and notify the sender when handoff fails. Close when the [delivery cases](openspec/changes/deliver-directly/tasks.md) pass on installed builds, including queued Codex Report pickup, receipt verification after a lost acknowledgement, and withdrawal of undelivered failure notices. Resolve unknown Claude Code outcomes only when the original delivery has conclusive evidence. A full working day across repositories and machines must need no resends, polls, or manual checks.
- [ ] Keep a seat usable through supported agent restarts and conversation changes. Close when the [continuation cases](openspec/changes/own-member-sessions/tasks.md) pass on installed builds, including recovery when the same verified conversation is reopened in another window and seat transfer to the new Member after `member move --fresh`. For a reopened conversation, verify the seat and pending work in the new window and that the old window can no longer act for that seat.
- [ ] Verify Team creation through the first Task from one [Picker review](docs/architecture/agent-and-shell-integration.md#create-a-team-from-picker). Close when an installed-build run verifies the coordinator's roster and each newly seated Member's Role and first Task, including an already-open dedicated Codex window when the Worker starts.
- [ ] Start the first Task automatically for a verified Codex seat in an ordinary Windows terminal. Close when the Member receives its first Task and returns a Result without Herdr or manual Task pickup. [Windows acceptance](openspec/changes/support-native-windows-worker/tasks.md)
- [ ] Tell the coordinator when a verified Member turn ends without a Report for its Task. Close when the [turn completion cases](openspec/changes/notify-member-turn-ended/tasks.md) confirm that the coordinator receives one notice without polling.

## Respond at once

- [ ] Keep everyday commands responsive. Close when the warm median and p95 of the [baseline commands](docs/experiments/cli/startup/command-latency-baseline.md) are below 0.5 seconds in representative successful runs, and entries with p95 at or above 0.1 seconds have a measured cause and a decision.

- [ ] Bound the Ledger reads for conversation recovery on Worker heartbeats. Close when each recovery scan returns rows proportional to the placements needing recovery.

## Keep contracts checked

Checks for peer capabilities and installed skills.

- [ ] After v0.0.3, verify supported updates from the previous stable release.
  Close when the release checks compare protocol descriptors with that
  release, allow only listed retirements, and carry a Message, a Task, and a
  Result between the current Server and the previous CLI and Worker. A
  missing baseline must fail the check. v0.0.3 itself starts on a fresh
  Ledger with matching builds. [ADR 0003](docs/adr/0003-protocol-transport-and-auth.md#rpc-and-request-retirement)
- [ ] A version mismatch names the side that is out of date. Close when a
  failed handshake reports the missing capability and the peer build it
  received, an undeclared build or unknown update path returns a lookup
  step instead of a guess, and the received build grants nothing.
- [ ] Updating Azami updates the agent skills without reinstalling them.
  Close when installed skills are short entry points to `azami skills read`,
  an update between two builds changes the body without a reinstall, hand
  edits survive the one-time migration, and the text an agent reads per seat
  does not grow.

## Install and stay current

- [ ] Install and update from the supported channel on macOS, Linux, and Windows. Close when a new user can register to a remote Server, upgrade, and uninstall, with matching hooks and skills and no manual recovery. [Local updates](openspec/changes/converge-local-installations/tasks.md) · [Windows](openspec/changes/support-native-windows-worker/tasks.md)
- [ ] Replace the Server and Worker separately during work. Close when the [operational replacement checks](docs/experiments/server/operational-replacement-acceptance.md#passing-a-cycle) pass with TLS, a verified fallback, and uninterrupted effects and Receipts.

## Release

- [ ] Publish v0.0.3. On hold, with no date. Close when the [release criteria](docs/roadmap/v0-0-3.md), including the cross-machine workflows and full-day trial, pass on the release build.
