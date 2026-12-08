# Tasks

## 1. Pairing interaction and trust design

- [ ] 1.1 Choose a reviewed short-code construction that binds the
  observed certificate, origin, requested scope, and fresh attempt.
- [ ] 1.2 Share the pairing flow between `azami login <server>` and
  `azami worker join <server>`. Implement server-owned approval from
  Web UI or authenticated `azami approve <code>`, with Operator-only
  Worker approval, a separate device secret, expiry, and bounded polling.
- [ ] 1.2a Bootstrap only the first Operator using a one-time startup log
  code. Verify consumption, refusal after that enrollment, and no
  disclosure in routine diagnostics.
- [ ] 1.3 Use platform trust by default. Persist an origin-scoped pin after
  verified private pairing and only on successful enrollment. Keep TLS
  identity and validity checks and type mismatches and expired attempts.

## 2. Verify the UX and trust boundaries

- [ ] 2.1 Test the same command, code entry and approval, and completion on a
  public CA endpoint, Tailscale, and a LAN IP. Include an IP SAN and a
  private DNS SAN. Verify private pairing needs no CA file.
- [ ] 2.2 Exercise mismatch, denial, expiry, replay, rate limits, wrong
  scope, changed certificate, and a substituted origin. Confirm failed
  attempts preserve existing trust and send no operational credential.
- [ ] 2.3 Test setup address candidates with LAN and overlay addresses,
  manual selection, and no available private interface.
- [ ] 2.4 Run the Phase 1 lifecycle checks with three Nodes over a
  Tailscale path and an HTTPS LAN IP path. Record the trust used and
  outcomes. Measure handshake and pairing intervals separately on
  fixed fixtures and record results under `docs/experiments/`.

## Later work

- [ ] Show public certificate information in the Web UI and consider
  export for deployments that need manual trust provisioning.
