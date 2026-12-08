## Context

[ADR 0004](../../../../docs/adr/0004-delivery-and-state.md#phase-1-ledger-data)
defines the envelope. The Formation domain already applies ordered lifecycle
events, including Assignment handover, acknowledgment, and closure.

## Decisions

- SQLite assigns one sequence across all Runs. Per-Run reads preserve that
  order and may contain gaps. An event identifier identifies one immutable
  record. A command result stores the first and last event sequences from
  the same SQLite write transaction as the validated event batch. Matching
  retries replay through the saved last sequence to return the original state.
  SQLite serializes writers before the lookup so concurrent retries share
  the committed result.
- Store typed lifecycle facts as versioned JSON and the envelope as columns.
  Use Unix milliseconds for both clocks. Absent actor or source fields remain
  absent. Reuse the domain replay function for Run and Assignment state.
- Replay a legacy command when its ID appears on exactly one event.
  Multiple older events with the same ID lack a recorded batch boundary,
  so the adapter returns a command conflict and preserves the original rows.
- PostgreSQL returns a typed unsupported error for append and read. The
  SQLite fixture proves the envelope and replay contract before adding a
  second persistence implementation.
- The command result migration is additive and preserves the compatible
  generation. On an existing ledger, building the command lookup index may
  exceed the startup budget, so apply it with the explicit migration command.

- Check caller-supplied text in the envelope and in the codec's encoded
  payload through the same write path for every event. Decode JSON string
  values for inspection so escaping does not change detection or the stored
  bytes. Rejection lets callers fix the request and preserves the meaning of
  Assignment text and Formation defaults. The error uses a fixed message.
  The detector checks entropy in labeled values containing an ASCII digit
  and recognizes bearer credentials, JWTs, and PEM private key headers.
  Pattern matching provides limited coverage. Reads and replay use the
  original event format and skip the write check.

## Scope

The first reader is the Run replay path. Content bodies, retention, redaction for retained content,
recall, and additional Phase 1 event families remain future work.
