# Proposal

## Why

A coordinator needs to reuse a Member's terminal for fresh work after the
person using it has exited Claude Code. The window can stay open, but the
new conversation needs a new verified placement before it receives work.

## What Changes

- Add an opt-in Azami parent for interactive Claude Code. It waits for
  the child to exit, starts a fresh child in the same terminal when
  requested, and verifies the startup report against the chosen session ID.
- Add `azami member restart MEMBER --fresh` for the verified coordinator
  of the selected Team. Start only after the user exits the existing child.
  Place the verified replacement in the same Role through the existing
  seating rules.
- Resolve managed Members, native Delivery, and Receipts through their
  enrolled Worker using the same launch proof with or without a Herdr
  observation. Herdr can open a split or tab and show the parent's status.
- Defer remote stop of a live child, automatic restart or adoption,
  Codex, and compact. Verify interactive behavior per terminal host
  before advertising support.

## Capabilities

### New Capabilities

- `managed-agent-sessions`: Owned Claude Code launch, after-exit fresh
  restart, explicit seat replacement, and recovery at lifecycle boundaries.

### Modified Capabilities

- `member-identity`: Resolve managed instances and give context-specific
  diagnostics without silently switching authority or providers.

## Impact

The Azami launcher and enrolled Worker own local process evidence and control.
The Server uses existing seat authority, placement and Delivery protections.
The Herdr plugin remains a terminal-host adapter. Document any necessary
protocol changes alongside generated bindings. The proposal keeps the existing
Team, Role, Task and Delivery records and reuses the Role transfer Event.
