# Tasks

## 0. First delivery: Provisioned private CA and existing Worker enrollment

- [ ] 0.1 Before implementing the first delivery, give it a separate
  design and spec deltas against the current shared client, configuration,
  and Worker enrollment specs. Preserve the current pairing-input and
  reconnect requirements. Move the existing short-code design and spec
  deltas into the follow-up and revise their release wording to reflect
  that scope.
- [ ] 0.2 Provide a CLI-guided trust export and import. Export the configured
  public CA certificate and exact HTTPS origin from the server side.
  Document trusted transfer and show the origin during import. Store the
  imported CA through azami so users can complete join without searching
  for certificate files or editing a system trust store. Exclude private
  keys and enrollment secrets from the trust package.
- [ ] 0.3 Resolve imported trust for the exact HTTPS origin on Worker join
  and reconnect. Keep certificate chain, server identity, and validity
  checks. Verify wrong CA, hostname or IP, port, and expiry, including
  that a failed TLS verification sends no pairing input or credential.
  Preserve public-root and loopback behavior for other endpoints.
- [ ] 0.4 Verify direct HTTPS from a separate Worker host without SSH
  forwarding. Use the existing Operator token to issue a single-use
  pairing input, join with Worker scope, confirm observations, and
  restart the Worker to confirm the same Node and new connection
  generation. Verify that expired or reused inputs are rejected, and
  that revocation still removes Worker access.

## 1. Follow-up: Pairing interaction and trust design

- [ ] 1.1 Choose a reviewed short-code construction that binds the
  observed certificate, origin, requested scope, and fresh attempt.
  Obtain security review before enabling pairing from untrusted TLS.
- [ ] 1.2 Share the pairing flow between `azami login <server>` and
  `azami worker join <server>`. Implement server-owned approval from
  Web UI or authenticated `azami approve <code>`, with Operator
  approval of Worker scope, a separate device secret, expiry, and bounded
  polling. Enforce Client approval authority and test excessive scope,
  Run ownership alone, and Worker or Member approval attempts.
  This task carries the Client-scoped enrollment portion of
  [shared client task 1.3](../add-server-client/tasks.md#1-implement-the-shared-client).
  Issue and redeem a Client-scoped credential through the shared client.
  Keep pairing inputs secret, validate expiry, revocation, and scope, and
  return the server-confirmed origin and scope with the credential for
  protected storage. Verify that rejected enrollment leaves any existing
  credential intact and does not expose the pairing input.
- [ ] 1.2a For new deployments, emit only the bootstrap instruction in
  startup logs. Implement server-local `azami server first-code` and
  verify retrieval through Compose, filesystem access, expiry, restart
  invalidation, and single use.
- [ ] 1.3 Use platform trust by default. Persist an origin-scoped pin after
  verified private pairing and only on successful enrollment. Keep TLS
  identity and validity checks. Report typed failures for mismatch,
  denial, and expiry with the applicable login, join, or configuration
  diagnostics as the next action.
- [ ] 1.4 Before implementing the short-code follow-up, and after
  `add-server-client` and `connect-workers-to-server` are archived, convert
  the follow-up's shared client enrollment delta to `MODIFIED` for the
  existing
  [enrollment requirement](../add-server-client/specs/server-client/spec.md#requirement-enroll-workers-through-the-shared-client).
  Update the Worker
  [enrollment and reconnect requirement](../connect-workers-to-server/specs/worker-connection/spec.md#requirement-enroll-and-reconnect-a-worker-to-one-node)
  to reference shared enrollment. Replace the pairing input scenarios
  with the server approval scenarios while preserving revocation,
  protected storage, and Worker reconnect behavior. Fold the pairing-only
  exception into
  [protected connection and rejection](../add-server-client/specs/server-client/spec.md#requirement-connect-with-protected-configuration).
  Keep `client_tls_failed` and credential withholding for failed
  verification on ordinary connections. Reconcile the storage delta
  with the existing
  [enrollment store](../add-shared-config/specs/shared-config/spec.md#requirement-store-enrolled-credentials-separately)
  once that change is archived.
- [ ] 1.5 Exercise an upgrade using existing static Client and Worker
  tokens. Verify unchanged permissions, the existing Operator's approval
  of an extra Client device, unchanged Run ownership, and no bootstrap.
- [ ] 1.6 Update ADR 0003 and the CLI conventions when the short-code
  follow-up ships. Describe setup, login, Worker join, and the recovery
  commands for authentication and certificate failures.

## 2. Follow-up: Verify the UX and trust boundaries

- [ ] 2.1 Test the same command, code entry and approval, and completion on a
  public CA endpoint, Tailscale, and a LAN IP. Include an IP SAN and a
  private DNS SAN. Verify private pairing needs no CA file.
- [ ] 2.2 Exercise mismatch, denial, expiry, replay, rate limits, wrong
  scope, changed certificate, and a substituted origin. Confirm failed
  attempts preserve existing trust and send no operational credential.
  Verify that certificate replacement requires explicit re-pairing and
  that only successfully approved enrollment replaces the pin and
  device credential, revokes the old device credential, and preserves
  the Worker's Node identity.
- [ ] 2.3 Test setup address candidates with LAN and overlay addresses,
  manual selection, and no available private interface.
- [ ] 2.4 Verify pairing and a Run with three Nodes over a
  Tailscale path and an HTTPS LAN IP path. Record the trust used and
  outcomes. Measure handshake and pairing intervals separately on
  fixed fixtures and record results under `docs/experiments/`.

## Later work

- [ ] Show public certificate information in the Web UI and consider
  adding a Web UI export for deployments that provision trust manually.
