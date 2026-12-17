## Context

The prepared wait returns the first matching Report in Ledger sequence for
the selected coordinator. The current all-open cursor contains Team, Member,
filter, and sequence but no proof of the Ledger that produced it.

## Goals / Non-Goals

Replace the coordinator's repeated Task ID list and cursor file with the
existing command. Preserve explicit continuation, body limits, authorization,
and one-result-per-invocation output. Leave latest Report and unread Message
behavior unchanged in this change.

## Decisions

- Enable remembered positions only for all-open waits without `--after`.
  Store one small local position per configured Server origin, immutable
  Team ID, Member ID, placement event, and Report filter. Read it only after
  Prepare verifies the actor. Use the same prepared wait for polling and
  reconnects, with the existing deadline and authorization.
- Send the saved position in a new optional request field, leaving the
  legacy sequence at zero. An older Server can ignore the field and safely
  replay. The Server compares a versioned digest of the authorized Team's
  immutable event prefix through the saved Report, including ordered event
  identities and timestamps, the current placement event, and the Report filter. Missing, changed, or unverifiable history
  restarts at zero. A Server replacement with the same history can continue.
  A restored prefix that lacks the saved event cannot skip later Reports.
  Compare and select using the existing authorized snapshot. The Server
  returns a proof of the prefix through the matching Report.
- Save only after complete output has been written and flushed. For large
  Reports, the body-read command is part of that output. A pipe consumer's
  later processing is outside the contract. Use atomic local
  replacement and avoid overwriting a checkpoint changed by another wait.
  Verify directory ownership and write permissions along the path, reject
  symbolic links, and require private, user-owned regular files for the
  position and its lock. All returned continuation commands carry an
  explicit cursor so they work even if saving fails. There is no server-side reader state.
- Keep `--after` for deterministic explicit traversal, including a cursor
  at zero for replay. Never feed a local position into the explicit cursor
  field. A Report printed by wait stays open until explicitly closed.

## Follow-up Designs

- Latest Report: resolve the existing unique held open Task, then order
  Reports within that Task by Ledger sequence. First expose an explicit
  latest mode while preserving paged history, authorization and JSON
  contracts. Never use recency to pick among Tasks.
- Unread Message: keep the exact read and paged inbox. A separate newest
  unread mode can track recipient-side successful body output, independently
  of Delivery Receipts. Reading a recent Message cannot mark older ones
  read, and expired bodies need an explicit state. Start with a local scope
  and determine whether cross-machine read synchronization is necessary
  before introducing server-side state.

## Risks / Trade-offs

A proof whose event representation has changed may cause repeats.
A missing checkpoint or concurrent wait may likewise repeat a Report.
That is safer than skipping a Report. Independent consumers can keep using
explicit cursors. The proof is a continuity check for the selected Team
history, not another credential or a global database identifier.
