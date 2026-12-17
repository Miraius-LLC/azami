## Context

The prepared wait returns the first matching Report in Ledger sequence for
the selected coordinator. The current all-open cursor contains Team, Member,
filter, and sequence but no proof of the Ledger that produced it.

## Goals / Non-Goals

Replace the coordinator's repeated Task ID list and cursor file with the
existing command. Preserve explicit continuation, body limits, authorization,
and one-result-per-invocation output. Resolve the authorized target before
choosing a Report or a Message.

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

## Default reads

- Resolve a unique verified Team seat before inferring a Task. A Task ID is
  optional only when the selected Member holds one open Task. List a bounded
  set of authorized candidates on ambiguity. Use Ledger sequence to select the
  latest Progress or Result within the resolved Task. Explicit history via
  `--history`, `--page-size`, or `--page-token` preserves ascending paging.
- For a single verified recipient, page newest-first through received Message
  metadata and read the first unread item by its exact Message ID. Pin the
  origin, Team, Member and current placement through selection and body read.
  Exact IDs and explicit inbox history remain available.
- Record each successfully displayed received Message, including expired
  metadata, independently in private local storage. Scope the marker by the
  verified origin and recipient and the immutable receipt fields. Reading one
  Message leaves the read status of other Messages untouched. Commit markers
  after stdout flush. An unavailable store can cause repeats. Read markers
  apply on this machine and survive rebinds of the same Member. Delivery
  Receipts and the Ledger remain independent of local read state.

## Risks / Trade-offs

A proof whose event representation has changed may cause repeats.
A missing checkpoint or concurrent wait may likewise repeat a Report.
That is safer than skipping a Report. Independent consumers can keep using
explicit cursors. The proof is a continuity check for the selected Team
history, not another credential or a global database identifier.
