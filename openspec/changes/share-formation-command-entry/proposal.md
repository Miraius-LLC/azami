# Proposal

## Why

Seated CLI commands repeat discovery, Worker authentication, Member
credential exchange, and Team history reads before reaching their
operation. A shared entry gives new commands the same verified authority
and reduces routine PostgreSQL exchanges without moving command policy
into SQL.

## What Changes

- Add a versioned, two-step Member command entry that prepares a scoped
  challenge, then verifies fresh local evidence and admits the operation.
  Carry the verified actor forward to the existing command handlers.
- Give commands shared entry modes for a single acting seat, scoped own
  contexts, an initialized report reader, and explicit Operator authority.
  Preserve target selection, permissions, errors, and output.
- Share named storage operations under the existing writer fence. Keep
  command authorization, retry matching, and delivery order at their
  existing decision points.
- Roll out through capability negotiation with the existing protocol as
  the compatibility path. Keep the current Ledger schema and Event
  formats. Count representative command paths on disposable PostgreSQL
  before making latency claims.

## Capabilities

### New Capabilities

- `formation-command-entry`: verified preparation and admission of a
  Formation command, with scoped replay and mixed-version behavior.

### Modified Capabilities

None.

## Impact

The CLI, client, Worker-side evidence collection, Server dispatch, and
storage adapter share the new entry. The Formation domain still owns
command, seating, and delivery policy. ADR 0012 records the trust,
lifetime, revocation and deployment boundaries. A general read
projection, a reusable cross-invocation ticket, and driver pipelining
are separate decisions.
