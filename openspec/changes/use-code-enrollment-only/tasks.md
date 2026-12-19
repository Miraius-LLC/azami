## 1. Establish server-local administration and Windows Client storage

- [ ] 1.1 Implement the deployment-bound Unix administration endpoint.
  Verify same-UID access on Linux and macOS, different-UID refusal,
  wrong deployment on the same host, socket replacement, and startup
  failure before Ready. Verify container exec with the release image
  service UID and no published management port. Verify the stage 1
  split between the legacy static API credential and local authority.
- [ ] 1.2 Exercise the authority matrix for Preview, Decide,
  ApprovalStatus, and CancelByOperator with Worker-only, Client-only,
  and combined attempts. Include cross-origin and revoked approvers,
  Worker/Member denial, bootstrap API denial, and local administrative
  revocation of another Client. Verify self-revocation through the
  authenticated Client record in the writer. Reject another ID, a
  different origin, a different credential mapped to the same Operator,
  and a caller revoked before the write. Drop the self-revocation
  response and verify unknown-outcome guidance to the administrator.
  Exercise first Operator enrollment, full credential loss recovery,
  and the separate backup reset including its lost-response retry.
- [ ] 1.3 Extend Windows Credential Manager and protected pending storage
  to Client-only and combined enrollment. Verify exact-origin CA,
  refusal before Complete when storage cannot be confirmed, interrupted
  promotion, selection after restart, and ordinary authenticated
  requests. Keep Unix coverage. Complete this stage before retirement.

## 2. Move routine commands and verification to enrolled credentials

- [ ] 2.1 Exercise the shared credential resolver through ordinary CLI,
  `config explain`, setup, picker, and revoke. Verify explicit Operator
  selection with redirected stdin and JSON, Member isolation, missing
  saved credentials, exact-origin CA refusal, and no fallback from an
  invalid stored credential. Verify setup and picker enter approved
  registration, cancellation leaves state unchanged, and noninteractive
  setup does not enroll. Exercise same-origin Worker revoke, refusal
  for a different origin, administrator-only revocation of another
  Client, and self-revocation. Keep local forget separate from revocation.
- [ ] 2.2 Verify the localhost HTTPS SQLite tutorial and upgrade
  instructions. Use independent HTTPS origins and isolate effective
  configuration, saved origin, and pending state. If sharing an
  origin, verify actual Keychain or Credential Manager isolation on
  each affected platform by enrolling in the candidate and selecting
  and using the old credentials again on the preserved deployment.
  Restore the prior settings, credentials and pending state, services,
  software, and Ledger together. Update English docs, English/Japanese
  help and diagnostics, completions, and applicable role guides.
- [ ] 2.3 Replace the static-token success fixture in `server-image-check`
  with the actual release Server image on disposable PostgreSQL 19.
  Import the private CA for the HTTPS origin, start Client enrollment,
  preview and explicitly approve via the local socket using the
  requester's displayed phrase, complete and save, restart the Server
  and verify a normal noninteractive read in a fresh CLI process.
  Start Worker-only enrollment, verify the phrase and approve as the
  stored Operator, complete, connect, revoke, and verify reconnect
  denial. Retain fresh SQLite coverage and focused fixtures. Use no
  production credential injection or test bypass.

## 3. Retire legacy interfaces with the new Ledger baseline

- [ ] 3.1 Agree with `establish-v003-ledger-baseline` on the schema
  comparison before freezing SQLite 0020 or PostgreSQL 0016. Allow the
  baseline's existing metadata exclusion plus the exact legacy pairing
  and static-auth structures listed in design. Compare all retained
  schema and seeds. Verify new registrations and their recovery after
  reopen and confirm no old registration, attempt, or result is copied.
  Integrate both changes in the same candidate after stages 1 and 2.
- [ ] 3.2 Remove pairing issuance and redemption, its capability and
  TTL, static Worker authentication, manual token save/input, the
  environment credential source, both legacy rebind formats and result
  reconstruction, and legacy ordinary API use. Add the typed retired
  environment diagnostic. Regenerate bindings and verify anonymous
  enrollment discovery and foreground Worker negotiation.
- [ ] 3.3 Gate removal on the stage 2 positive paths plus negative checks
  on the matching fresh SQLite deployment and PostgreSQL 19 release
  image. Reject old pairing issuance/redemption and static Client/Worker
  bearers on the former Server entry points, and reject old settings
  before Ready. Reject old save, credential stdin, and rebind inputs
  without changes to registrations, seats, or command outcomes.
  Verify current short-reference rebind and recorded-result lookup.
  For nonempty, empty, and unset `AZAMI_TOKEN`, exercise help, version,
  skills, explicit Operator selection, `config explain`, and Worker-only
  join. Verify matching text and JSON classification and exit 78 with
  `retry_safe: false` for set values, no input/RPC/state changes,
  no secret output, and normal behavior when unset. Rehearse rollback
  with the original deployment set and reconcile superseded specs before
  archiving.
