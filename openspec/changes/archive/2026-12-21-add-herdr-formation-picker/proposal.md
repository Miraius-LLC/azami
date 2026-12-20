# Proposal

## Why

Creating a Team in Herdr means assigning Formation Roles to agent windows.
The existing picker can show a draft. Users need to choose vacant windows,
confirm the mapping, and see the result without leaving the popup.

## What Changes

- Add creation to the existing Picker tab. Use one Formation TOML, a Team
  name, and the selected coordinator and initial seats.
- Show the complete Role-to-window mapping before one explicit confirmation.
- Submit through the same enrolled Worker path as `azami team create`.
  Use its existing authority, vacancy, binding, and atomic write checks.
- Show the created name and Team ID or explain what failed and how to
  proceed. Use the shared result lookup while the popup remains open.
- Request a fixed coordinator guide through the existing Message notice
  delivery path when the Worker generation supports it.

## Dependencies

Build on the read-only popup at `0a120f3e`, named Teams, and Server and CLI
creation through an enrolled Worker. The first coordinator notice depends
on Team Message delivery. A Team purpose field, durable popup recovery,
and Settings edits are deferred.

## Capabilities

- `herdr-formation-picker` creates a named Team with initial seating and
  keeps the existing Teams and Settings views available for inspection.


The seated Picker can extend an existing Team through the same add-only
command as the CLI. Initial seating and additions send the coordinator
one Message derived from the committed roster or batch.

The seated Coordinator can also review and close their Team from the Picker.
Closing from the Picker or CLI announces the pending closure to the current
seats and keeps the agent windows and conversations open.
