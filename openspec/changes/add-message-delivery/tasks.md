# Tasks

## 1. Reusable packages

- [x] 1.0 Verify the base includes the `azami-plugin` rename and
  `azami-config` and `azami-client`. Confirm interfaces against
  host services, Worker connection and observations, Run lifecycle,
  localization, picker, and Formation CLI.
- [x] 1.1 Add the public `azami-message` text handoff and evidence
  interface, with tests that use caller-provided identifiers and targets.
- [x] 1.2 Consume the runtime IDs and route candidates from the
  AgentDefinition change and test adapter selection for both built-ins.
- [x] 1.3 Add the narrow Worker edges to `azami-message` and
  `azami-agent-runtime` in the existing workspace check. Verify the
  Worker edges to `azami-config` and `azami-client` and record the
  reusable boundaries in ADR 0002. Test that the
  delivery and runtime packages cannot reach Formation, Herdr,
  localization, `azami-config`, or `azami-client`, and that the
  bundled plugin boundary stays intact.

## 2. Worker handoff and reconciliation

- [x] 2.1 Bind the offered Delivery to a verified destination at the
  Worker and connect the approved native adapters. In v0.0.2, leave the
  Herdr text adapter unwired at route selection. Verify native capability
  at runtime. Compose configuration
  through `azami-config` and server calls through `azami-client`.
  Evaluate `native_routes` in order and pass the resolved deadline
  and expected session to the host service. Test that the policy
  default disables Herdr and that an earlier observation cannot
  substitute for the submission guard.
  Require the stored Bind acknowledgment and one-time input permit. Use the
  Codex queue for a verified thread and the Claude Code session socket when
  the local provider and peer establish its ownership. Treat a completed
  transport write as unconfirmed until a matching hook reports evidence.
  Store the provider-verified native session ID in the Bind separately
  from the opaque destination binding. Keep older Bind events readable
  without using them to approve new input or hook receipts.
- [ ] 2.2 Use the [shared single-host acceptance](../../../docs/roadmap/v0-0-2.md#v002-live-session-checks) for live evidence.
  In delivery fixtures, cover native unavailability, pre-input rejection,
  stale or busy sessions, and ambiguous timeouts. Repeat `HAND_OFF` after
  a crash with no proof of non-submission and verify that it neither
  resubmits nor fabricates a Receipt. Preserve the live acceptance
  check for visible deferral with no verified native route.
- [x] 2.3 Submit evidenced Receipts and reconcile earlier offers without
  sending input. Test lost responses, repeated Receipt command IDs, and
  unrelated or missing evidence. Verify that only a bound agent hook
  can establish `turn_started`, and that `received` requires independent
  Worker evidence of pane handoff. Add an idempotent Worker binding
  request and optional session ID and token digest evidence to the
  Receipt request. Preserve existing Receipt field numbers and test
  existing `received` requests and missing `turn_started` evidence.

- [x] 2.4.1 Install Claude Code and Codex hooks with
  `azami install hooks`. Preserve unrelated configuration and forward
  only framed correlation metadata over the local socket. The Worker
  checks peer UID and submits with its Worker credential. Verify durable
  pre-input binding, matching native session and digest, refusal of
  mismatched evidence, and idempotent Receipt replay in fixtures.
- [ ] 2.4.2 Exercise both installed hooks in the
  [shared single-host acceptance](../../../docs/roadmap/v0-0-2.md#v002-live-session-checks).
  Capture durable binding before real input, the correlated hook Receipt,
  and recovery after a restart or disconnect without duplicate input.
  Retain the adversarial envelope check for body text resembling a token.
  Record observable evidence rather than inferring acceptance from a
  transport write.

Native dispatch and native session binding are recorded by the Worker
and server. The [Worker Receipt integration fixtures](../../../apps/azami/tests/worker_receipts.rs)
and [CLI smoke fixtures](../../../apps/azami/tests/cli_smoke.rs) cover
binding, hook transport, Receipt replay, and explicit abandonment.
They do not supply the live acceptance evidence in tasks 2.2, 2.4.2,
and 4.3.

## 3. Client consistency

- [ ] 3.1 Verify that CLI send intents preserve command identity,
  the original Message body, and the recorded Delivery outcome.
  Use Member credentials from `connect-workers-to-server`.
- [ ] 3.2 Check picker and localization boundaries. Preserve canonical
  runtime names, locale-independent API facts, and caller-owned rendering.
  Cover two users with different display languages in the same
  repository, verbatim agent text, and Azami-authored guidance using
  the Run-start communication tag even after repository settings
  change. Verify that replay exposes the original guidance key and
  named arguments from the Delivery record. Start any new Delivery
  event type at `schema_version: 1`. Verify the text envelope order
  with the renderer from `add-localized-messages`. Test a typed
  deferral with zero submitted input when guidance rendering fails.
- [ ] 3.3 Run the workspace check and document the evidence each route
  can produce, including how to diagnose an unknown capability.

## 4. Delivery latency and evidence

- [ ] 4.1 Measure offer-to-result on the Worker and dispatch-to-Receipt
  intervals on the server, separating route, session state, and Receipt
  stage. Include counts for timeouts and unconfirmed results.
  Compare controlled measurements to the provisional route budgets
  in the design. Run deterministic behavioral tests in CI and keep
  real-session timing advisory.
- [ ] 4.2 Record conditions, fixtures, sample counts, percentiles, and
  limitations under `docs/experiments/messaging/`. Link the evidence
  from the decision record.
- [ ] 4.3 Use the [shared single-host acceptance](../../../docs/roadmap/v0-0-2.md#v002-live-session-checks) evidence for both native routes.

## Deferred after v0.0.2

- [ ] 2.1b (v0.0.3, Codex) Queue input through the intended local Codex
  App Server connection. Keep the Message body and correlation token
  out of process arguments. Preserve the verified session binding
  and hook receipt correlation, and test both properties.
- [ ] 3.1a (MCP) Verify MCP uses the same send intent, command identity,
  original Message body, and recorded Delivery outcome as the CLI.

Guarded Herdr handoff (former 2.1a, 2.2a, and the upstream part of 2.2)
moved to [deliver-guarded-herdr-text](../deliver-guarded-herdr-text/tasks.md).
Session-bound quota notices (former 2.5) moved to
[record-runtime-quota-notices](../record-runtime-quota-notices/tasks.md).
