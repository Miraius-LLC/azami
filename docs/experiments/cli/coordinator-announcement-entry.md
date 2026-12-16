+++
date = "2026-12-16"
topic = "cli"
trial_kind = "diagnosis"
title = "Count the Formation entry calls for a coordinator announcement"
status = "In progress"
reason = "The announcement adds a destination to the shared Message entry."
revisit_when = "Run the same traced sends for both authorities on isolated ledgers and check for one connection and two RPCs per send."
+++

## Preregistration

The primary measure is connections and application RPCs for the actual
`azami message write --all` invocation. The base `6e8eb417` has no
announcement destination. There is no comparable baseline send. This is
a request-count qualification and makes no timing claim.

Use the traced loopback CLI fixture in
`apps/azami/tests/shared_entry_compat.rs`. Start one Server and one
synthetic Worker, seat the source coordinator and a second Team's
coordinator, and use the same fixed text for both sends. Run the
coordinator first, then the Operator. Reset the trace after setup and
before each command. Count only the send before inspecting recipients.
Require the ordered Prepare and Execute RPCs on one connection for both
authorities, with the complete authorized recipient list recorded.

Use the candidate debug test binary on disposable SQLite and PostgreSQL
ledgers and record the two samples per backend. Use the shared queue.
Stop a backend's qualification if a command, result, or trace assertion
fails and retain its output. SQL statements, writer hold time and wire
bytes are separate design targets. No samples for those metrics are
preregistered by this request-count trial.

## Conditions

Pending qualification.

## Results

Not measured.

## Decision

In progress.

## Revisit conditions

Repeat the same traced sends if a new Message entry or authentication path
changes the transport.
