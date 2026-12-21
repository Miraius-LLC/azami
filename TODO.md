# TODO

Each item is one goal with its close condition. Remove an item when it
closes and keep evidence in the linked change, review, or experiment.
Work that already has an open [OpenSpec change](openspec/changes/) is
tracked there.

## Talk without effort

This comes before every release item.

- [ ] Coordinators and Members receive Messages, Tasks, and Reports with
  their whole body, at once, without looking for them. Close when a full
  working day passes across repositories and machines with no resend, poll,
  or manual check. [Direct delivery](openspec/changes/deliver-directly/tasks.md)
- [ ] Start the first turn in a freshly seated Codex pane through a native
  route. Close when the first Delivery starts that turn without pane input.
  [Codex fresh seats](docs/research/codex-fresh-seat.md)
- [ ] A sender learns about non-delivery without asking. Close when every
  failure case in the [direct delivery spec](openspec/changes/deliver-directly/specs/direct-delivery/spec.md)
  passes in an installed environment, including verifying receipt after a lost
  acknowledgement and withdrawing an undelivered failure notice.
- [ ] A seat keeps working after its agent restarts or its conversation
  changes. Close when nobody has to bind a seat again in those cases.
- [ ] Seating several windows at once gives the coordinator the whole
  formation and each Member its role and first Task. Close when nobody
  writes a role description by hand and windows that are not ready receive
  theirs when they are.
- [ ] A coordinator learns when a Member stops without a Report. Close when
  this arrives without polling.

## Respond at once

- [ ] Everyday commands finish in about 0.1 seconds against the central
  Server. Close when the median of each command in the
  [read-command baseline](docs/experiments/server/everyday-writer-history-reuse.md#read-commands)
  meets that target in everyday use, or the record explains the remaining
  floor.

## Install and stay current

- [ ] A person sets up a new macOS, Linux, or Windows machine and keeps it
  current without manual recovery. Close when setup, registration against a
  Server on another machine, an upgrade between two packaged builds, and
  uninstall pass on each system, and the hooks and skills match the
  installed build afterward.
  [Local updates](openspec/changes/converge-local-installations/tasks.md) ·
  [Windows](openspec/changes/support-native-windows-worker/tasks.md) ·
  [Credential storage](openspec/changes/use-keyring-4/tasks.md) ·
  [Autostart](openspec/changes/autostart-services/tasks.md)

## Release

- [ ] Publish v0.0.3. On hold, with no date. Close when the
  [release criteria](docs/roadmap/v0-0-3.md) pass on the published build.
