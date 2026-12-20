# Design

## Context

SQLite uses an immediate transaction and PostgreSQL uses a transaction advisory lock. Several independent paths share those writers, so an elapsed request time does not identify the transaction blocking it.

## Goals / Non-Goals

**Goals**

- Measure acquisition separately from hold and log each interval at or above one second.
- Identify operation names using code metadata and distinguish confirmed and unconfirmed ends.
- Keep delivery of observations outside the transaction's execution path.

**Non-Goals**

- Changing lock scope, request deadlines, retry behavior or database configuration.
- Including command details, Team information or connection details in logs.

## Decisions

- Start the acquisition interval at SQLite BEGIN IMMEDIATE or the PostgreSQL advisory lock call. Start the hold interval on database acknowledgement. Finish it on commit or rollback acknowledgement. Capture the boundary wall time when the observation is made for correlation even when output is delayed.
- Use one storage observer and derive the entry name at the acquisition call expression from compiler-provided function metadata. Use the same observer for migration transactions.
- Enqueue a fixed-size structured record to a bounded queue without waiting. A background thread writes to the existing Server tracing sink. An unavailable logger or a full queue discards the diagnostic.
- On cancellation, report observed hold time as a lower bound and leave the transaction outcome unconfirmed. A completion error likewise cannot establish the database outcome.

## Risks / Trade-offs

Best-effort records can be lost when logging is saturated or the process exits. Application-observed intervals include acknowledgement latency. The log does not prove when the database finished a canceled transaction.
