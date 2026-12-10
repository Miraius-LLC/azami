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
  resubmits nor fabricates a Receipt. Propose the expected-session
  precondition to Herdr upstream.
- [x] 2.3 Submit evidenced Receipts and reconcile earlier offers without
  sending input. Test lost responses, repeated Receipt command IDs, and
  unrelated or missing evidence. Verify that only a bound agent hook
  can establish `turn_started`, and that `received` requires independent
  Worker evidence of pane handoff. Add an idempotent Worker binding
  request and optional session ID and token digest evidence to the
  Receipt request. Preserve existing Receipt field numbers and test
  existing `received` requests and missing `turn_started` evidence.

- [ ] 2.4 Install Claude Code and Codex hooks via `azami install hooks`.
  Test authorized and mismatched hook reports, duplicate installation
  without overwriting unrelated hooks, and trailing token framing when
  the submitted body contains a token lookalike. Verify the Worker
  waits for the durable binding before native input, the server can match
  the stored digest after restart, and a different token for the same
  session is rejected. CLI smoke tests cover installation and forwarding
  from the hook to the Worker's local socket. The hook uses no Member
  credential. The Worker checks the peer UID and submits the receipt
  using its Worker credential. The server checks the durable session and
  token digest. Pre-input binding through a native adapter and live
  receipt recovery remain pending. Resolve the hook and reconnect
  question in ADR 0004 after fulfilling the contract.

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

- [ ] 2.1a (Herdr text) Connect the Herdr text adapter under the deployment
  policy and the expected-session submission guard.
- [ ] 2.2a (Herdr text) Exercise a successful guarded text submission
  on a supporting host.
- [ ] 2.5 Report quota notices from explicit runtime rejections scoped to
  the current session. Test silence, high account usage, and stale
  session binding. Check the Member's quota block and resume-time
  fields, with and without a resolvable timestamp. Verify that notices
  carry no credentials and do not change Receipt stages or switch
  accounts.
- [ ] 3.1a (MCP) Verify MCP uses the same send intent, command identity,
  original Message body, and recorded Delivery outcome as the CLI.
