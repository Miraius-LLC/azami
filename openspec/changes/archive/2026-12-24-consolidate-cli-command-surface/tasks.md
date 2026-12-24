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

- [x] 2.1 Write a table-driven clap test in every applicable platform build that rejects each removed flag and alias, including the composed aliases, plural help topics, `target list`, the retired Team seating verb and explicit acting-Member flag, Worker code mode, and ignored Worker config options. Pair each changed intent with a current accepted command. Preserve default selection, Member batch behavior, and the distinct acting Team and Operator flag behavior.
- [x] 2.2 Move the eligible unseated discovery route to Pane list, with test cases for verified own launch, stale or unrelated panes, and seated inventory. Move Message sending to one positional grammar with tests for an ID colliding with a Role, an exact ID that is absent, a Team name that resembles the retired announcement mode, sent listing by default, and read-only reconciliation.
- [x] 2.3 Replace live examples and generated next commands in English and Japanese, bundled skills, documentation, and Herdr integration callers outside the picker. Verify rendered help against the parser. Update the authoritative command table and reconcile superseded OpenSpec source requirements in the same implementation commit.
- [x] 2.4 Move the existing origin recovery regression to `node add SERVER`. Verify the original Node and zero new enrollment attempts with a missing or different saved origin, loopback verification, and JSON or noninteractive use. Cover fresh HTTPS enrollment, resumption of an existing attempt, confirmed refusal with consent or decline, noninteractive refusal, and an indeterminate verification failure. Reject the retired recovery spelling and plugin disable mode.

## 3. Remove old-peer paths and verify the matching build

- [x] 3.1 Trace the Unix shared wait construction and renewal from matching-peer Prepare replies. Prove that no valid path opens a standalone reader, including missing, unimplemented, or incompatible replies. Verify the non-Unix independent reader keeps its same-version behavior before deleting the Unix fallback.
- [x] 3.2 Remove old-peer Handshake and old-text inference on unsupported shared entry routes. Check typed refusal, zero Handshake or standalone dispatch, and unchanged successful matching-peer entry. Retain the tests for reader recovery, scope, deadlines, and continuation.
- [x] 3.3 Run relevant focused tests and OpenSpec validation. Run `mise run check` once at default parallelism and record the exit and counts. Verify the committed parser, help, documentation, and skills agree.

## 4. Settle unknown input after the lease and grace period

- [x] 4.1 Review the Server-authored v2 Event proposal before implementation and keep v1 replay.
  The proposal was approved before implementation. The SQLite and PostgreSQL
  automatic-expiry tests exercise both Event versions. The Task and Message
  notice paths are explicit in the expiry writer; coverage for a Report
  notification through that writer remains unverified.
- [x] 4.2 On SQLite and PostgreSQL, prove settlement without a caller or connected Worker, both expiry boundaries including Server restart, a Receipt or confirmed non-submission that commits first, and settlement winning before a late Receipt. Verify one record and notice to the original sender under competing writers and repeated wakeups, including a changed coordinator. Verify zero new input and no synthetic Receipt or Task cancellation.
- [x] 4.3 Remove the manual command and dispatch, update guidance to show the known status and that settlement is automatic, and check parser refusal before dispatch.

### Verification notes

- `retired_cli_forms_refuse_before_dispatch_and_offer_current_help` checks
  rejected spellings, reachable help, and current invocations in both
  languages. `worker_deployment_option_is_only_in_start_help` checks the
  executable's help. Managed Worker actions use the saved service definition.
- `owned_codex_terminal_round_trip`,
  `dedicated_codex_terminal_receives_the_first_task`, and
  `target_inventory_filters_ineligible_operator_and_member_panes` cover
  verified, unrelated, and stale pane discovery. The Message checks are
  `exact_member_id_takes_precedence_and_role_selection_pins_the_placement`,
  `message_recipient_roles_stay_within_the_acting_team`, and
  `explicit_coordinator_messages_use_shared_entry`. The last checks named-Team
  delivery and read-only lookup using a name that resembles a retired broadcast.
- The command-surface and rendered-help checks cover current guidance. Shell
  completion remains deferred, as described in the
  [agent and shell guide](../../../../docs/architecture/agent-and-shell-integration.md#shell-startup-and-completion).
- `worker_recovers_origin_with_a_registered_credential` covers recovery of a
  missing origin. `repeated_setup_registration_reuses_the_same_node_credential_without_a_client`
  covers a different saved origin, TLS verification failure, and reuse of
  the same Node identity without opening an enrollment. The pending-attempt
  and stale-credential fixtures cover resumption, refusal, decline and approval.
- Both `automatic_input_expiry_replays_both_event_versions_once` backend
  fixtures rotate the coordinator after input admission. They verify the
  notice still names the original sender, and preserve restart timing,
  competing settlement, and early and late evidence checks.
- `local_server_restarts_then_stops_through_its_deployment_socket` checks
  the rejected deployment, a replacement ready instance, and successful exit.
- The default workspace check on `f96c10dbf` passed with 1,825 Nextest cases
  and 165 skips. The mixed and standalone owned-terminal tests passed
  separately, and the coordinator-rotation expiry test passed with a
  disposable PostgreSQL 19 cluster as well as SQLite.
