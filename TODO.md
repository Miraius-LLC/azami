# TODO

Each item is one goal. Remove it when its close condition is met and keep
evidence in the linked change, review, or experiment.

## Talk without effort

This comes before every release item.

- [ ] Deliver Messages, Tasks, and Reports with their whole body and notify the sender when handoff fails. Close when the [delivery cases](openspec/changes/deliver-directly/tasks.md) pass on installed builds, including receipt verification after a lost acknowledgement and withdrawal of undelivered failure notices. A full working day across repositories and machines must need no resends, polls, or manual checks.
- [ ] Keep a seat usable through supported agent restarts and conversation changes. Close when the [continuation cases](openspec/changes/own-member-sessions/tasks.md) pass without having to bind a seat again.
- [ ] Verify the one-review start from Team creation through the first Task. The [native Codex round trip](apps/azami/tests/owned_codex_terminal_round_trip.rs) covers a named Team and first-Task pickup. Close when an installed-build run also verifies the coordinator's roster and each newly seated Member's role and first Task from the same [Picker review](docs/architecture/agent-and-shell-integration.md#create-a-team-from-picker).
- [ ] Seat Codex from an ordinary Windows terminal and start its first Task automatically. Close when a verified Windows Member can receive its first Task and return a Result without Herdr or manual Task pickup. [Windows acceptance](openspec/changes/support-native-windows-worker/tasks.md)
- [ ] Tell the coordinator when a Member stops without a Report. Close when the coordinator receives the notice without polling.

## Respond at once

- [ ] Keep everyday commands responsive. Close when the median of each [baseline command](docs/experiments/cli/startup/command-latency-baseline.md) is about 0.1 seconds in everyday use or the record accounts for the remaining floor.

- [ ] Bound the Ledger reads for conversation recovery on Worker heartbeats. Close when the returned rows scale with placements needing recovery. Today each eligible heartbeat reads every distinct pane, window and session placement on that Node that has a window ID.

## Keep contracts checked

Compatibility and test discipline that today rely on reviewers.

- [ ] Removing an RPC or field that the previous build still uses fails the
  workspace check. Close when a descriptor comparison against an explicitly
  pinned everyday build, and after v0.0.3 against the previous stable
  release, fails on the removal behind the 70-second incident in
  [ADR 0003](docs/adr/0003-protocol-transport-and-auth.md#rpc-and-request-retirement),
  allows only listed intended retirements, and fails when the baseline
  cannot be read.
- [ ] CI runs the current Server with the previous build's CLI and Worker.
  Close when the existing real-binary tests carry a Message, a Task, and a
  Result with its body across that mix on Linux with SQLite, and a missing
  or mismatched previous build fails once a compatible release exists.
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
