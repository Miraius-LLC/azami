## 1. Establish server-local administration and Windows Client storage

- [x] 1.1 Implement the deployment-bound Unix administration endpoint.
  Verify same-UID access on Linux and macOS, different-UID refusal,
  wrong deployment on the same host, socket replacement, and startup
  failure before Ready. Verify container exec with the release image
  service UID and no published management port. Verify the stage 1
  split between the legacy static API credential and local authority.
- [x] 1.2 Exercise the authority matrix for Preview, Decide,
  ApprovalStatus, and CancelByOperator with Worker-only, Client-only,
  and combined attempts. Include cross-origin and revoked approvers,
  Worker/Member denial, bootstrap API denial, and local administrative
  revocation of another Client. Verify self-revocation through the
  authenticated Client record in the writer. Reject another ID, a
  different origin, a different credential mapped to the same Operator,
  and a caller revoked before the write. Drop the self-revocation
  response after commit and verify the origin and non-secret Client ID
  reach the operator in text and JSON. With no usable Operator bearer,
  use the protected local Client status lookup and confirm revoked,
  active, and unknown-ID results, cross-origin refusal, and no writes.
  Exercise first Operator enrollment and full credential loss recovery.
  On SQLite and PostgreSQL, run consecutive backup resets that retire
  A and then B, reject both as later replacements, and verify the
  retired identifiers survive reopen. Drop a successful reset reply;
  a matching retry in the completed-reset state must confirm success
  without mutating registrations or retirement history a second time.
- [x] 1.3 Extend Windows Credential Manager and protected pending storage
  to Client-only and combined enrollment. Verify exact-origin CA,
  refusal before Complete when storage cannot be confirmed, interrupted
  promotion, selection after restart, and ordinary authenticated
  requests. Keep Unix coverage. Complete this stage before retirement.

### Stage 1 Windows verification

On native x86-64 Windows MSVC with Rust 1.100.1, the interactive
standard-user run at `2dc63e84` passed the Credential Manager test and
all six protected-state tests. The native test exercises Client-only
and combined enrollment in separate save and resume processes, confirms
selection at the saved origins, checks that a concurrent config change
is refused, and checks exact-origin private CA loading and rejection
of a corrupted matching CA. It verifies that the test credentials are
removed. The Unix private-TLS test covers the ordinary authenticated
Operator read, and the refused-selection test verifies that a failed
preflight does not dispatch Complete.

## 2. Move routine commands and verification to enrolled credentials

- [x] 2.1 Exercise the shared credential resolver through ordinary CLI,
  `config show`, setup, picker, and revoke. Verify explicit Operator
  selection with redirected stdin and JSON, Member isolation, missing
  saved credentials, exact-origin CA refusal, and no fallback from an
  invalid stored credential. Verify setup and picker enter approved
  registration, cancellation leaves state unchanged, and noninteractive
  setup does not enroll. Exercise same-origin Worker revoke, refusal
  for a different origin, administrator-only revocation of another
  Client, and self-revocation. Keep local forget separate from revocation.
- [x] 2.2 Verify the localhost HTTPS SQLite tutorial and upgrade
  instructions. Use independent HTTPS origins and isolate effective
  configuration, saved origin, and pending state. If sharing an
  origin, verify actual Keychain or Credential Manager isolation on
  each affected platform by enrolling in the candidate and selecting
  and using the old credentials again on the preserved deployment.
  Restore the prior settings, credentials and pending state, services,
  software, and Ledger together. Update English docs, English/Japanese
  help and diagnostics, completions, and applicable role guides.
The completed check below records the enrollment commands and approval steps used at the time.

- [x] 2.3 Replace the static-token success fixture in `server-image-check`
  with the actual release Server image on disposable PostgreSQL 19.
  Import the private CA for the HTTPS origin, start Client enrollment,
  preview and explicitly approve via the local socket using the
  requester's displayed phrase, complete and save, restart the Server
  and verify a normal noninteractive read in a fresh CLI process.
  Start Worker-only enrollment, verify the phrase and approve as the
  stored Operator, complete, connect, revoke, and verify reconnect
  denial. Retain fresh SQLite coverage and focused fixtures. Use no
  production credential injection or test bypass.

### Stage 2 verification

The workspace checks at `bb60f60d` passed 1,359 ordinary tests on macOS,
1,321 on Linux, and 65 PostgreSQL 19 tests on macOS. The private-TLS
fixture separately verified Member isolation and exact-origin trust with
a saved Operator on macOS and Linux. Native Windows MSVC at `f9635446`
verified Client and combined Credential Manager selection, including
`config show` in a separate process.

The SQLite rehearsal registered two independent HTTPS profiles and
returned to the first deployment using its original settings, Client,
Worker, and Ledger. The Linux checkout trial enrolled through the same
public prompts, started the Worker, and listed its Herdr pane using the
stored Client credential.

The release Dockerfile smoke passed with PostgreSQL 19 in an arm64
container. The amd64 image built at `c93e18de` returned HTTP/2 401 on
the anonymous probe. Its exported root filesystem also passed the
registration, restart, saved Client read, Worker connection, revocation,
and reconnect refusal on native amd64 with the image service UID. The
native run used the same CLI prompts and a disposable PostgreSQL 19
database.

## 3. Retire legacy interfaces with the new Ledger baseline

- [x] 3.1 Fold the approved authentication removals into baseline 0001
  for both SQLite and PostgreSQL. Compare retained schema and seeds
  and verify credential reopen and reset behavior on both backends.
  Verify startup refuses a Ledger with an earlier migration history
  without modifying it. Fresh initialization copies no prior registration,
  attempt, or result.
- [x] 3.2 Remove pairing issuance and redemption, its capability and
  TTL, static Client and Worker authentication, manual token save/input, the
  environment credential source, both legacy rebind formats and result
  reconstruction, and legacy ordinary API use. Add the typed retired
  environment diagnostic. Move Member exchange's rejection probe off
  `auth.enrollment` while preserving remote authentication rejection
  versus incompatible peer. Regenerate bindings and verify anonymous
  code discovery and foreground Worker negotiation.
- [x] 3.3 Gate removal on the stage 2 positive paths plus negative checks
  on the matching fresh SQLite deployment and PostgreSQL 19 release
  image. After Ready, approve and complete the first Client code and
  confirm saved credential selection before the first authenticated
  Operator read. Test Member exchange with a valid current Worker,
  a revoked and an otherwise rejected Worker on a current peer, and a
  peer missing code discovery or the requested exchange capability.
  Require success, remote authentication rejection, and protocol
  incompatibility respectively, without the legacy capability or
  opening a Worker generation to classify rejection.
  Reject old pairing issuance/redemption and static Client/Worker
  bearers on the former Server entry points, and reject old settings
  before Ready. Reject old save, credential stdin, and rebind inputs
  without changes to registrations, seats, or command outcomes.
  Verify current short-reference rebind and recorded-result lookup.
  For nonempty, empty, and unset `AZAMI_TOKEN`, exercise help, version,
  skills, explicit Operator selection, `config show`, and Worker-only
  join. Verify matching text and JSON classification and exit 78 with
  `retry_safe: false` for set values, no input/RPC/state changes,
  no secret output, and normal behavior when unset. Keep the original
  deployment available to its Ledger and reconcile superseded specs before
  archiving.

### Stage 3 verification

Before removing the pairing RPC, the current-enrollment H1 router fixture
exercised native capability refusal and late Receipts on SQLite and
PostgreSQL 19. The protocol check confirmed the committed bindings after
removing the legacy service. The Client and Server tests exercised Member
exchange on current, rejecting, and incompatible peers and kept the
short-reference rebind and result lookup cases.

On Linux, `cargo xtask check --postgres` passed 1,299 ordinary tests,
one preflight, and 68 integration tests against disposable PostgreSQL
19.0 with the `c0b39afa` code.
The two backup-restore rehearsals passed on that code. They reopened
the SQLite and PostgreSQL backups with their matching builds, including
the migration history before the new baseline. The archived pre-baseline
build was `2e4b3f58`. The current PostgreSQL Ledger reopened after
`pg_dump` and `pg_restore`, which compact the physical positions of
dropped columns. The migration checks covered explicit upgrade from
SQLite 0020 and PostgreSQL 0016 and retention of the registered Worker
and retired-bootstrap records. macOS passed 1,337 tests with
`cargo xtask check` at `f2233b0b`.

The Linux arm64 release image built at `b8a136c2` ran with PostgreSQL
19.0 and the image's service UID. It refused retired Server settings
before Ready and rejected requests to both former pairing endpoints.
The smoke used private CA trust and public terminal prompts to enroll
the first Client, restarted the Server, verified saved credential
selection and an ordinary Operator read, then enrolled, connected,
revoked, and refused reconnect for a Worker.

Native x86-64 Windows MSVC at `b80679e3` recorded Cargo exit 0 with
907 tests passed and 51 skipped. The tests covered legacy input refusal,
native enrollment resume, and stale-configuration refusal. The run used an
interactive standard-user session and ran the resulting `azami.exe`.
The wrapper exited 1 after detecting a difference in the Credential Manager
inventory. A separate interactive task captured the inventory again and
found zero differences from the pre-run snapshot. The cause of the initial
difference remains unknown.

- [ ] Repeat the native Windows enrollment check in an interactive standard-user session, verify the Credential Manager inventory before and after, and account for the earlier wrapper discrepancy.

## Consolidated acceptance

- [ ] Qualify an installed, enrolled Worker on current matching builds through disconnect, reconnect, and restart in the intended macOS login context. Verify the same authenticated Node, scoped Member authority, a fresh sequence and snapshot, refusal of stale observations, and continuity of live work and Receipts.
