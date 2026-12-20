## 1. Implement the shared client

- [x] 1.1 Add `azami-client` with generated Connect bindings, resolved
  configuration, transport validation, and handshake. Update ADR 0002 and
  enforce the workspace dependency edges in `xtask`.
- [ ] 1.2 Add finite call deadlines, safe same-ID retries, and typed failure
  mapping. Extend the CLI failure table with codes, exit statuses, retry
  rules, and next actions. Wire the CLI and Worker. Keep Herdr behind the host contract.
  - [x] Dispatch the v0.0.2 CLI and Worker operations through the server
    RPCs with resolved credentials, finite deadlines, and classified failures.
  - [ ] Preserve typed Ledger conflict details.
- [x] 1.3 Enroll Workers through the shared client using a protected pairing
  input. Return the confirmed origin, Worker scope, and protected
  credential. The calling surface persists and retrieves the credential
  through the existing `azami-config` credential store. The Operator uses
  a configured Client token. The Client-scoped portion moved to
  [private-network enrollment design](../trust-private-network-certificates/design.md#12-share-the-approval-flow-and-preserve-credential-scope).
- [x] 1.5 Use the resolved endpoint and unary budget registered by
  `add-shared-config` for the v0.0.2 Operator, Worker, and Member entry
  points. A loopback test verifies the configured timeout on the shared
  client's Member status RPC after a Member credential is supplied.

## 2. Verify the contract

- [x] 2.1 Exercise authenticated connection setup, TLS rejection, redaction,
  reconnect, and an incompatible handshake. Assert the failure code,
  retry safety, next command, and CLI status for endpoint, TLS,
  authentication, compatibility, and unknown server failures.
  Client tests cover the connection and redaction behavior. CLI mapping tests
  cover typed connection failures independently of command dispatch.
- [ ] 2.2 Exercise lost responses after commit, unsafe retries and conflicts,
  and deadline exhaustion through the shared client and CLI. Verify that an
  uncertain mutation without resend safety has no retry or retry command.
  Assert the distinct CLI exit status for each client failure. The conflict
  regression covers a non-retryable Connect response. Preserving typed Ledger
  conflict details remains part of task 1.2. The MCP parity portion moved to
  [MCP tools task 2.2](../define-mcp-tools/tasks.md#2-serve-the-phase-1-tools).
- [x] 2.3 Exercise successful enrollment and rejection for invalid,
  revoked, expired, and wrong-scope pairing inputs at the shared client
  boundary with a loopback Connect peer.
- [x] 2.4 Compare cold, warm, and recovery latency with the direct-stub
  baseline. Record results and any adoption decision under `docs/experiments/`.
  See the [loopback latency experiment](../../../docs/experiments/client/connect-latency.md).
- [x] 2.6 Verify that a resolved unary budget bounds the call and its retry.
- [x] 2.7 Exercise operator and coordinator credentials on Run control calls.
  Verify the recorded actor and that a changed pane-to-session binding
  prevents Member token issuance without falling back to another credential.
  Check that a rejected Member token directs the caller to the Worker,
  with no enrollment fallback or automatic command replay.

The popup wiring and refresh checks from tasks 1.4 and 2.5 moved to
[Herdr picker tasks 1.2 and 1.2.2](../archive/2026-12-21-add-herdr-formation-picker/specs/herdr-formation-picker/spec.md#requirement-review-and-create-a-named-team).

The MCP client wiring from task 1.2a moved to
[MCP tools task 1.2](../define-mcp-tools/tasks.md#1-compose-the-command-contracts).
