# Proposal

## Why

A Delivery deferred before input remains stranded after its cause disappears, so a coordinator must notice it and manually arrange continuation. A reported seven-Task burst left two Deliveries at `worker_at_capacity` until someone inspected the panes; Azami should recover proven non-submission without replacing the Task or asking agents to choose a retry command.

## What Changes

- Automatically schedule a successor Delivery for the original Task and Message when durable evidence proves non-submission and the cause is potentially recoverable.
- Preserve each previous Delivery outcome, correlate attempts, and serialize successor creation and input admission across the entire original handoff intent.
- Recover capacity, connection, observation and temporarily unavailable native-route failures; stop for oversized payloads, changed conversations, invalid identifiers, and unsupported routes.
- Preserve the separate post-admission proof boundary. Missing Receipts, elapsed time, disconnects and abandonment never authorize another input attempt.
- Show current recovery state and attempt history through existing status/inbox surfaces, in English, Japanese and JSON. Add no user command or manual retry decision.
- Reuse Message/Delivery, native Codex queue and Claude Code socket routes, offer fencing and storage transactions. This change adds no Herdr text fallback.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `message-delivery`: automatic recovery of proven non-submission, serialized attempt identity and observable recovery state. This capability currently lives in the pending `add-message-delivery` change, not the consolidated inventory; this delta depends on that change and must archive after its base specification.

## Impact

Formation domain transitions; application recovery policy; storage transactions, replay and gated Event versions; server recovery scheduling; Worker typed route diagnostics; additive protocol/read projections and generated bindings; CLI status/inbox localization and operational documentation. No new dependency or database pool is planned. ADR 0004's recovery policy must be amended during implementation: its exclusion still applies to reoffering an old deferred Delivery, while this proposal introduces a separately authorized successor. The planned guarded Herdr route remains owned by `deliver-guarded-herdr-text` and cannot bypass these input rules.

This change contains design artifacts only. The incident is user-reported, not a reproduced frequency or latency measurement.
