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
- [ ] A sender learns about non-delivery without asking. Close when every
  failure case in the [direct delivery spec](openspec/changes/deliver-directly/specs/direct-delivery/spec.md)
  passes in an installed environment.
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

## Keep contracts checked

Compatibility and test discipline that today rely on reviewers.

- [ ] Tests that failed in shared runs wait on a readiness signal with an
  absolute deadline instead of sleeping or polling a socket path. Close when
  each recorded case has its signal, a negative case without the signal or
  with an early arrival fails, and the affected tests repeat green at the
  default parallelism with `retries = 0`. Share a helper only where the same
  wait repeats.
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
  Close when installed skills are short entry points to `azami skills show`,
  an update between two builds changes the body without a reinstall, hand
  edits survive the one-time migration, and the text an agent reads per seat
  does not grow.
- [ ] PostgreSQL tests take one administrative URL and create an isolated
  database each. Close when the per-test environment variables leave CI and
  each test still gets its own empty database and permission checks.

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
