## Why

A coordinator can move to a verified window on another Node. If a Task has
a reserved offer and input admission has never started, the move currently
fails when its successor Delivery records two different destination Nodes.

## What Changes

- Make the pending Task discoverable at the new Node after the authorized
  move commits.
- Preserve the original Delivery history and the existing checks for
  moving work that may have received input.

## Capabilities

### Modified Capabilities

- `coordinator-seat-recovery`: Preserve eligible Task delivery during a
  coordinator move across Nodes.

## Impact

This changes the destination recorded for a newly written rebound
Delivery. It uses the existing event schema, authorization, and recovery
flow.
