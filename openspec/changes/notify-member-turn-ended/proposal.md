# Notify the coordinator when a Member's turn ends without a Report

## Why

A coordinator can wait indefinitely when a Member ends a turn with an open
Task and leaves no Azami Report. The coordinator needs a small signal
without opening the Member's terminal or checking it periodically.

## What Changes

- Use verified provider turn hooks and committed Task and Report history
  to send one direct Message to the Team's coordinator.
- Report who ended a turn, the Task, and the observed time. Suppress the
  notice when structured evidence shows a wait. Leave the reason for
  stopping unspecified when the provider cannot establish it.
- Keep the Task and its seat as they were. Use the existing Message
  record, Command ID, and direct delivery route across terminal providers.

## Capabilities

### New Capabilities

- `member-turn-end-notice`: One observation-based coordinator notice when
  a Member's turn ends with an open Task and no new Report.

## Impact

Affects hook installation and intake, Worker-to-Server turn evidence, and
the existing Message writer. Requires verified native attachment and direct
input for the supported Claude Code and Codex configurations. No Ledger
migration.
