# TODO

Each item is one goal. Remove it when its close condition is met and keep
evidence in the linked change, review, or experiment.

## Talk without effort

This comes before every release item.

- [ ] Deliver Messages, Tasks, and Reports with their whole body and notify the sender when handoff fails. Close when the [delivery cases](openspec/changes/deliver-directly/tasks.md) pass on installed builds, including receipt verification after a lost acknowledgement and withdrawal of undelivered failure notices. A full working day across repositories and machines must need no resends, polls, or manual checks.
- [ ] Keep a seat usable through supported agent restarts and conversation changes. Close when the [continuation cases](openspec/changes/own-member-sessions/tasks.md) pass without having to bind a seat again.
- [ ] Start a Team and put newly seated Members to work from one review. Close when a verified coordinator can create the Team without a separate Operator token, receives the roster, and each Member receives its role and first Task when ready, including on a fresh Codex prompt. [Picker](docs/architecture/agent-and-shell-integration.md#create-a-team-from-picker) · [Native first turn](docs/research/codex-fresh-seat.md)
- [ ] Tell the coordinator when a Member stops without a Report. Close when the coordinator receives the notice without polling.

## Respond at once

- [ ] Keep everyday commands responsive. Close when the median of each [baseline command](docs/experiments/server/everyday-writer-history-reuse.md#read-commands) is about 0.1 seconds in everyday use or the record accounts for the remaining floor.

- [ ] Bound the Ledger reads for conversation recovery on Worker heartbeats. Close when the returned rows scale with placements needing recovery. Today each eligible heartbeat reads every distinct pane, window and session placement on that Node that has a window ID.

## Install and stay current

- [ ] Install and update from the supported channel on macOS, Linux, and Windows. Close when a new user can register to a remote Server, upgrade, and uninstall, with matching hooks and skills and no manual recovery. [Local updates](openspec/changes/converge-local-installations/tasks.md) · [Windows](openspec/changes/support-native-windows-worker/tasks.md)
- [ ] Replace the Server and Worker separately during work. Close when the [operational replacement checks](docs/experiments/server/operational-replacement-acceptance.md#passing-a-cycle) pass with TLS, a verified fallback, and uninterrupted effects and Receipts.

## Release

- [ ] Publish v0.0.3. On hold, with no date. Close when the [release criteria](docs/roadmap/v0-0-3.md), including the cross-machine workflows and full-day trial, pass on the release build.
