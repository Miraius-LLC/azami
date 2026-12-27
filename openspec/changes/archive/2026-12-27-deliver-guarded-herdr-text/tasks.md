Remove `skip_specs` from `.openspec.yaml` when adding the spec delta.

## 1. Add and verify guarded host submission

- [ ] 1.1 Propose and confirm an upstream host API that takes the expected
  live session and guards text and submit together. Use the existing
  plugin host-service boundary, with no direct host I/O from the Worker.
  The Herdr 0.9.5 schema inspection in the original delivery design found
  no such precondition on prompt or pane input operations. Recheck host
  support before wiring the route. Source: delivery task 2.2 upstream work
  and **Bind Herdr submission to the intended session**.
- [ ] 1.2 Select guarded Herdr before admission only for an agent without
  a supported direct route and when the same live conversation can be
  verified through submission. Defer if a supported direct route is
  temporarily unavailable. Keep the original Delivery
  and use its single admission. Never fall back after a possible native
  submission or after admission on another route. Reject a replaced
  session without typing or sending submit keys. Defer visibly with no
  input if the precondition is unavailable, and retain uncertain outcomes
  for reconciliation without another submission. Observations alone
  never authorize input or establish a Receipt. Sources: delivery task
  2.1a and **Select a verified handoff route**.
- [ ] 1.3 Exercise guarded success, mismatched session, unsupported host,
  and lost or ambiguous response. Verify Worker-proven pane handoff
  yields `received`, while `turn_started` requires a matching agent hook.
  Status and inbox retain the same evidence and deferral meanings.
  Source: delivery task 2.2a and the **Observe Herdr handoff** scenario.
- [ ] 1.4 When timing the supported route, use the original advisory
  p95 targets of 750 ms from Worker offer to adapter result,
  2 s from dispatch to `received`, and 3 s to evidenced `turn_started`
  where the hook is available. Keep behavioral checks deterministic.

The safety boundary is covered by the
[Message Delivery route contract](../2026-12-27-add-message-delivery/specs/message-delivery/spec.md#requirement-select-a-verified-handoff-route)
and [Worker delivery fixtures](../../../../apps/worker/src/delivery.rs).
