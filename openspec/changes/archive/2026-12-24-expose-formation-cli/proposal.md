# Proposal

## Why

People and agents need a command-line path from Run setup to Assignment
reporting. The CLI needs to use the same authorization and recorded
outcomes as the other Formation interfaces.

## What Changes

- Expose `task create`, `report`, `run status`, and `inbox` for authorized callers.
- Expose Run start, seating, and end under `run`, with distinct Operator
  and Member credentials and recorded actors.
- Use the shared client and application operations. Generate help and
  completion from clap, and provide localized text and stable JSON output.
- Recover recorded work through status and inbox even when a pushed
  notice is delayed or unavailable.

The v0.0.3 follow-up explains which observed panes are not yet ready for
seating and what the Operator can do next. It uses the existing picker
view and adds JSON fields without changing existing fields. Member
self-discovery and authentication recovery are outside this follow-up.

## Capabilities

### New Capabilities

- `formation-cli` covers command intents, credential selection, ledger
  reads, and command-line output for Formation.

### Modified Capabilities

None.

## Impact

The CLI and picker call the server through the shared client. Formation
MCP operations follow after v0.0.2.
`packages/application` owns shared Formation use cases and transaction
orchestration. This change consumes the existing Run and Worker
contracts. Message routing and Integration outcomes are separate changes.

## Closure

The canonical CLI and shared Formation command entry supersede the Run, inbox, report, and Operator entry points in this proposal. Keep the current clap help, completion, and public CLI and Picker acceptance checks.
