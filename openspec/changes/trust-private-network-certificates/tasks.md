# Tasks

## 1. Pairing interaction and trust design

- [ ] 1.1 Choose a reviewed short-code construction that binds the
  observed certificate, origin, requested scope, and fresh attempt.
- [ ] 1.2 Share the pairing flow between `azami login <server>` and
  `azami worker join <server>`. Implement server-owned approval from
  Web UI or authenticated `azami approve <code>`, with Operator
  approval of Worker scope, a separate device secret, expiry, and bounded
  polling. Enforce Client approval authority and test excessive scope,
  Run ownership alone, and Worker or Member approval attempts.
- [ ] 1.2a Bootstrap only the first Operator using a one-time code in restricted
  startup output. Verify expiry, restart invalidation, single use, refusal after
  enrollment, and secret handling at the trusted approval surface.
- [ ] 1.3 Use platform trust by default. Persist an origin-scoped pin after
  verified private pairing and only on successful enrollment. Keep TLS
  identity and validity checks. Report typed failures for mismatch,
  denial, and expiry with the applicable login, join, or configuration
  diagnostics as the next action.
- [ ] 1.4 After `add-server-client` and `connect-workers-to-server` are
  archived and before implementing this change, convert the shared client
  enrollment delta to `MODIFIED` for the existing
  [enrollment requirement](../add-server-client/specs/server-client/spec.md#requirement-enroll-clients-and-workers-through-the-shared-client).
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

## 2. Verify the UX and trust boundaries

- [ ] 2.1 Test the same command, code entry and approval, and completion on a
  public CA endpoint, Tailscale, and a LAN IP. Include an IP SAN and a
  private DNS SAN. Verify private pairing needs no CA file.
- [ ] 2.2 Exercise mismatch, denial, expiry, replay, rate limits, wrong
  scope, changed certificate, and a substituted origin. Confirm failed
  attempts preserve existing trust and send no operational credential.
  Verify that certificate replacement requires explicit re-pairing and
  that only successfully approved enrollment replaces the stored pin.
- [ ] 2.3 Test setup address candidates with LAN and overlay addresses,
  manual selection, and no available private interface.
- [ ] 2.4 Verify pairing and a Run with three Nodes over a
  Tailscale path and an HTTPS LAN IP path. Record the trust used and
  outcomes. Measure handshake and pairing intervals separately on
  fixed fixtures and record results under `docs/experiments/`.

## Later work

- [ ] Show public certificate information in the Web UI and consider
  export for deployments that need manual trust provisioning.
