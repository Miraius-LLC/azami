# Proposal

## Why

A coordinator needs to reuse a Member's terminal for fresh work after the
person has exited Claude Code. The terminal remains open and the new
conversation takes the same Role through ordinary seating.

## What Changes

- Add an opt-in Azami parent for interactive Claude Code. It observes
  exit of its own child and starts one fresh child after an explicit
  request. Verify the new process and chosen Claude session ID together.
- Add `azami member restart MEMBER --fresh` for the current coordinator.
  Use the existing Transfer with a new Member, an empty Task handover,
  and the existing checks for open Tasks and unresolved input.
- Require current seating and route evidence from a normal Worker
  provider before giving the new child a seat. Herdr can open the
  terminal and show its status. A host without equivalent current
  observations supports only the local launcher.
- Keep ordinary Member Execute, Delivery and Receipt behavior. Retire
  the old placement and keep its input history separate from the new
  Member's Delivery. Inspect uncertain outcomes by the original
  Command ID and existing Receipt evidence.

## Capabilities

### New Capabilities

- `managed-agent-sessions`: Owned Claude Code launch, after-exit fresh
  restart, ordinary seat replacement, and recovery at lifecycle boundaries.

### Modified Capabilities

None.

## Impact

The launcher owns local process evidence and control. The Server reuses
Role Transfer and the current authority and Delivery paths. The opt-in
launcher requires no separate provider, service, or terminal input proxy.
The dedicated managed authority that would strictly order live clear
or resume with enqueue and Execute remains disabled on Claude Code
2.1.348. Remote stop, automatic restart, transcript resume automation,
Codex management, and compact are deferred.
