## 1. Correct actionable diagnostics

- [x] 1.1 Before editing production code, demonstrate the HTTP enrollment, different-origin join, and malformed revocation Node ID diagnostics through their normal entry points. Keep the tests isolated from the live deployment and credentials.
- [x] 1.2 Correct the English and Japanese text and next commands. Remove the unused pairing-only prompts, failure variants and keys after checking product and Fluent references. Retain the tests for refusal before reading piped secrets or contacting a Server.

## 2. Consolidate the parser and current call sites

Follow the approved naming table and coordinate service, enrollment, and
seat changes with their owners. The approvals dated 2026-12-23 include
`worker stop`, `server node list`, `server stop`, and `server restart`.
Obtain explicit approval for any further new command or subcommand.
Use Node terminology for enrollment, status, withdrawal, and the pane
filter in the parser and user-facing guidance. Keep Worker terminology
for the process and its login service.
Move protected Node enrollment administration under `server node` with
a read-only inventory of pending and registered Nodes. Retire standalone
migration and verify that startup, recovery guidance, and the deployment
runbook use the existing startup migration path. Verify that bulk Node
deletion rejects normal mode and closes pending approvals in recovery
mode. Coordinate one-step seat moves and coordinator recovery with the
enrollment change that owns the writer. Verify that a live or unconfirmed
original conversation blocks the move, a verified destination can be
selected explicitly or inferred from the calling pane, and an uncertain
outcome can be resolved with the original Command ID without a second move.
Verify removal of the preview, confirmation code, Operator mode, and
`--reconcile` option. Revisit `--fresh` when automatic seating in the same
pane covers its workflow.
Move plugin installation and removal to the top-level `plugin` object.
Verify that `config` exposes only `show` and refuses the old plugin routes.
Verify that `config show` presents hook status and its source with the
effective settings and that the parser refuses `hooks show`.

- [ ] 2.1 Write a table-driven clap test in every applicable platform build that rejects each removed flag and alias, including the composed aliases, plural help topics, `target list`, the retired Team seating verb and explicit acting-Member flag, Worker code mode, and ignored Worker config options. Pair each changed intent with a current accepted command. Preserve default selection, Member batch behavior, and the distinct acting Team and Operator flag behavior.
- [ ] 2.2 Move the eligible unseated discovery route to Pane list, with test cases for verified own launch, stale or unrelated panes, and seated inventory. Move Message sending to one positional grammar with tests for an ID colliding with a Role, an exact ID that is absent, an explicit announcement versus a Team with the same name, sent listing by default, and read-only reconciliation.
- [ ] 2.3 Replace live examples and generated next commands in English and Japanese, bundled skills, documentation, and Herdr integration callers outside the picker. Verify rendered help and completion against the parser. Update the authoritative command table and reconcile superseded OpenSpec source requirements in the same implementation commit.
- [ ] 2.4 Move the existing origin recovery regression to `node add SERVER`. Verify the original Node and zero new enrollment attempts with a missing or different saved origin, loopback verification, and JSON or noninteractive use. Cover fresh HTTPS enrollment, resumption of an existing attempt, confirmed refusal with consent or decline, noninteractive refusal, and an indeterminate verification failure. Reject the retired recovery spelling and plugin disable mode.

## 3. Remove old-peer paths and verify the matching build

- [x] 3.1 Trace the Unix shared wait construction and renewal from matching-peer Prepare replies. Prove that no valid path opens a standalone reader, including missing, unimplemented, or incompatible replies. Verify the non-Unix independent reader keeps its same-version behavior before deleting the Unix fallback.
- [x] 3.2 Remove old-peer Handshake and old-text inference on unsupported shared entry routes. Check typed refusal, zero Handshake or standalone dispatch, and unchanged successful matching-peer entry. Retain the tests for reader recovery, scope, deadlines, and continuation.
- [ ] 3.3 Run relevant focused tests and OpenSpec validation. Run `mise run check` once at default parallelism and record the exit and counts. Verify the committed parser, help, completion, documentation, and skills agree.

## 4. Settle unknown input after the lease and grace period

- [x] 4.1 Review the Server-authored v2 Event proposal before implementation and keep v1 replay.
  The proposal was approved before implementation. The SQLite and PostgreSQL
  automatic-expiry tests exercise both Event versions. The Task and Message
  notice paths are explicit in the expiry writer; coverage for a Report
  notification through that writer remains unverified.
- [ ] 4.2 On SQLite and PostgreSQL, prove settlement without a caller or connected Worker, both expiry boundaries including Server restart, a Receipt or confirmed non-submission that commits first, and settlement winning before a late Receipt. Verify one record and notice to the original sender under competing writers and repeated wakeups, including a changed coordinator. Verify zero new input and no synthetic Receipt or Task cancellation.
- [x] 4.3 Remove the manual command and dispatch, update guidance to show the known status and that settlement is automatic, and check parser refusal before dispatch.

### Verification notes

- Local Server lifecycle is exercised by
  `local_server_restarts_then_stops_through_its_deployment_socket`. It checks
  the rejected deployment, a replacement ready instance, and successful exit.
- The canonical-command parser and rendered-help tests cover the retired
  verbs and aliases. The Worker group still accepts the global config option
  for stop and restart, which use the saved service definition. Shell
  completion is deferred as described in the
  [agent and shell guide](../../../docs/architecture/agent-and-shell-integration.md#shell-startup-and-completion).
- The owned-terminal fixture covers unseated and seated pane inventory.
  The recipient fixture covers a missing exact ID, role routing, and read-only
  recovery. The Operator announcement was retired separately, so the proposed
  broadcast spelling does not have a current acceptance case.
- Node enrollment fixtures cover recovery of a missing origin, registration
  with an already valid credential, a rejected credential with noninteractive
  use or interactive refusal, and approval after consent. The separate
  different-origin recovery and indeterminate-verification cases remain
  unverified as end-to-end tests.
- The expiry fixture covers competing sweeps, restart timing and early and late
  evidence. It does not change the coordinator between admission and expiry.
- The workspace check for the follow-up ran at default parallelism on
  `78cf0a167`. Nextest reported 1,813 passed, six failed, and 164 skipped
  (exit 1). The lifecycle, Node enrollment, unregistered RPC, SQLite auto
  expiry, and generated bindings tests passed. The six Worker connection
  smoke tests passed in the previous run with the same product code. The
  previous run failed the original unregistered RPC assertion.
