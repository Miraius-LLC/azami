## 1. Establish server-local administration and Windows Client storage

- [ ] 1.1 Add protected server-local administration for code approval,
  individual revocation, and backup recovery. Exercise the authority
  matrix for each Preview, Decide, ApprovalStatus, and CancelByOperator
  operation. Include both kinds of request containing Client scope,
  cross-origin and revoked approvers, Worker/Member denial, and ordinary
  API denial with bootstrap authority.
- [ ] 1.2 Verify initial Operator enrollment on an empty Ledger and
  recovery after removing all usable Client credentials without changing
  unrelated registrations. Verify that backup reset remains a separate
  recovery-mode operation, including a retry after a lost response.
- [ ] 1.3 Extend the existing Windows Credential Manager and protected
  pending store to Client-only and combined enrollment. Verify exact-origin
  CA, storage refusal before Complete, interrupted promotion, selection
  after restart, and ordinary authenticated requests. Keep Unix coverage.
  Complete this stage before retiring any explicit credential path.

## 2. Move routine commands and verification to enrolled credentials

- [ ] 2.1 Move the CLI, JSON and redirected invocations, config explanation,
  setup, picker, and revoke to origin-scoped stored credentials. Preserve
  explicit Operator selection, Member isolation, local forget, and
  same-origin Worker replacement and recovery.
- [ ] 2.2 Draft and verify a short localhost HTTPS SQLite tutorial and
  the upgrade instructions, including the separate profile or origin
  needed for fresh enrollment, credential recovery, and rollback.
  Update the English docs, English/Japanese help and diagnostics,
  completions, and applicable role guides.
- [ ] 2.3 Move current CI and fixtures from static credentials and pairing
  to enrollment. Keep at least one HTTPS test from real approval through
  an ordinary authenticated action. Cover both database backends, preserve
  the existing focused coverage, and keep fixture injection out of the
  production CLI.

## 3. Retire legacy interfaces with the new Ledger baseline

- [ ] 3.1 Coordinate the enrollment schema and replay contracts with the
  Ledger baseline change before its migration set is fixed. After stages 1
  and 2, combine both changes in the same candidate. Preserve the current
  short rebind references, result matching, and supported recovery state.
- [ ] 3.2 Remove old pairing issuance and redemption, its capability and
  TTL, static Worker authentication, manual token save/input, the
  environment credential source, legacy rebind decoding and result
  reconstruction, and ordinary API use of bootstrap. Add the
  `AZAMI_TOKEN` migration diagnostic. Regenerate bindings and verify that
  remaining capabilities, including anonymous code discovery and foreground
  Worker negotiation, agree with the new wire contract.
- [ ] 3.3 Qualify the matching candidate on an empty SQLite and PostgreSQL
  Ledger. Verify that old commands, settings, and requests are refused
  without effects and the current enrollment, approval, rebind and replay
  paths work. Verify the archived prior deployment as the rollback set.
  Reconcile superseded OpenSpec requirements before archiving.
