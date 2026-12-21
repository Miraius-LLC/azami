# CLI conventions

Run `azami --help` and the relevant subcommand's help for the commands
and options available in the installed executable. Planned operations
are marked below. Model Context Protocol (MCP) tools are planned after v0.0.2.

## Agent-first interface

1. Express one user intent in one invocation.
2. Derive observable values such as revision, session, and pane from the system.
   Keep them out of the command inputs.
3. Use the clap command definitions as the source of truth for the CLI.
   Generate help and completion from those definitions and verify them against
   the behavior of the executable.
4. On every failure, return an enum code, whether retrying is safe, and the
   next command or commands to run. Use distinct exit codes for different
   kinds of failure. See the [CLI failure contract](../../openspec/specs/cli-failures/spec.md)
   for stable codes and exit statuses.
5. Add commands for distinct useful operations, not to meet a command-count target.
   Use the defined configuration layers
   and command-specific flags. Do not add a generic `-c key=value` override.

Follow [ADR 0009](../adr/0009-object-first-cli.md) for command structure,
help grouping and verified-context reads. The
[Stage 1 command table](../../openspec/changes/rename-run-to-team/design.md#stage-1-authoritative-command-table)
is the authoritative command/argument contract. For the coordinated cutover, follow the
[v0.0.3 upgrade procedure](../operations/upgrade-v0-0-3.md).

Users install one executable, `azami`. Run the central server with
`azami server start` and the Worker with `azami worker start`. The central server
will also serve the planned web UI.

Provide a JSON output mode. Keep secrets out of argv. Operator Team commands
use the explicitly supplied `AZAMI_TOKEN` or, with terminal standard input,
the saved Client token for the configured origin. `azami operator save` reads the token from standard input,
and `azami operator forget` removes it from local storage. Member commands use
a Member token obtained through the local Worker. Worker enrollment and
administration use the standard-input forms described under
[Setup and remote access](#setup-and-remote-access).

A verified unseated agent pane on an enrolled machine can run
`azami team create NAME --formation FILE --seat 'lead=lead-member@Lead pane'`
without an Operator token. Seat the coordinator Role from the Formation file in
the invoking pane. The CLI can use the Worker origin recorded at enrollment.

### Human-readable output

Start with a short summary of the current outcome and the next action, when
there is one. State whether the command succeeded or failed. Show history
and listings only when requested through an explicit option. The existing
`--json` output contract applies independently of these display rules.

To read Task reports before accepting a result, run
`azami task read TASK --team TEAM --history`.
The command uses the Member identity verified by the local Worker.
Reports appear in ledger order. In JSON, a missing report body is
`null`. Use the returned `next_page_token` as `--page-token` to read
the next page. Omit `--page-size` to use the server default.

### CLI presentation language

Place `--lang` immediately after `azami`, as in
`azami --lang ja server --help`. The `--lang=ja` form also works.
A missing value, repeated flag, or a flag elsewhere before the argument
terminator is a usage error.

Help and terminal diagnostics use the first nonblank preference from `--lang`, `AZAMI_LANG`,
and the user configuration's `lang`. With no explicit preference, it
uses the OS locale and falls back to English. Unsupported explicit
languages and an unavailable user configuration also fall back to
English when those sources determine the preference. The supported display
languages are English and Japanese. Command names and option spellings
are the same in both languages.

### JSON output

Use `--json` before or after a command, up to the argument terminator `--`.
If you specify `--lang`, place it immediately after `azami`. A command
returns its success value under `result` on standard output. A failure
writes a JSON diagnostic to standard error with the same code, retry
safety, next commands, and exit status as the terminal diagnostic.
JSON diagnostic text stays in English. Help and version remain display
output. Server operational logs stay on standard output, followed by
the success record when the command completes successfully.

### Repairing invocation and credential mistakes

Parser failures keep `invalid_arguments`, exit 2 and `retry_safe: false`.
They identify known options by their canonical spelling and unknown inputs by
one-based position after the executable. Submitted values and unknown spellings
are never repeated. Suggested spellings come from clap, and the nearest command's
help precedes generic help without duplicates. Command names come from the same
clap metadata as parsing, rather than copies in translated messages.

For example, `azami team close` without a Team is a usage error and points to
`azami team close --help`. The explicit target requirement applies even when
one own seat exists. Text is localized; JSON diagnostic prose remains English.
The exact missing-argument list follows clap's positional/flag contract rather
than a separately maintained example transcript.

The optional `diagnostic` object contains only a required `reason` and either
nonempty canonical `arguments` or a positive `input_position`, never both.
Inapplicable fields are omitted. Reasons are `missing_argument`,
`unknown_argument`, `unknown_command`, `invalid_value`, `missing_local_credential`,
`remote_credential_rejected`, `member_binding_rejected`, `member_pane_context_missing`,
`member_observation_unavailable`, `member_binding_changed`, `member_caller_session_mismatch`,
`member_preparation_expired`,
`member_preparation_timed_out`, `member_exchange_timed_out`, and `member_verification_timed_out`. Unsupported failures
omit the object. Explanations remain in `message`; actions remain in
`next_commands`. JSON prose is always English.

For a free-text value that starts with a hyphen, attach it with equals syntax,
for example `--acceptance='--example'` (synthetic example). Quoting a separate
hyphen-leading token does not make it a value. The diagnostic offers this as a
possible correction without guessing intent or copying the submitted text.
A following `--touching` or `--help` is never consumed as acceptance text.

A Member seat does not supply Operator credentials. If an Operator command finds
no local credential, ask the Operator to perform it from their configured terminal;
`azami config explain` helps inspect local setup. Do not paste credentials into an
agent conversation. A definitive remote rejection has a separate reason from
local absence. Both retain `client_authentication_failed`, exit 12 and no retry.
An unusable local credential is not labeled as a remote rejection.
For `azami worker pairing`, remote rejection identifies the Operator token
supplied on standard input and points to pairing help. An unresolved 1Password
reference fails local token format validation before the request. Resolve it
before supplying the token value on standard input.

Unknown Teams, mismatched Members, and unrecognized remote verification reasons
share the opaque binding rejection, Worker recovery help and exit 15. Verified
stages include missing pane context, unavailable observation, a changed binding,
and an elapsed deadline or expired preparation. They retain the connection
failure code and exit, omit binding and credential values, and point to
`azami member show` or `azami worker status`. For reads that support
`--operator`, a missing pane context or verified empty seat list instead
offers the explicit Operator form to a terminal configured for that authority.
For `team show` and `member list`, include an explicit `--team`.
For `member show` as Operator, also name a Member other than `self`.
Use a seated pane to inspect your own seat.
Check a manually started Worker's
output directly. A response deadline indicates that the client could not
confirm a reply. When a Report can be retried with its original Command ID,
the diagnostic keeps the verification reason and tells the caller to supply the
original body on standard input. Diagnostic rendering performs no
communication, identity lookup, actor switching, or automatic retry. Uncertain
write outcomes and report page-token recovery retain their existing guidance.

### Failure codes and recovery

Use `code` and `exit_code` to classify a failure. The `retry_safe` field
reports whether the same operation is eligible for retry after that
failure. A command in `next_commands` can provide help, diagnosis, or
manual recovery. An unresolved write can include `retry_same_command`
while keeping `retry_safe: false`. Run that command using the original
actor, Server and inputs, including stdin where required. The same
Command ID prevents duplicate records. A fresh Command ID starts a new
write. During a call, recoverable unary operations back off
on temporary unavailability within the
[configured unary deadline](../configuration.md#set-the-client-unary-deadline).

Ask these three questions in every review of a failure or refusal path:

1. **What happened?** Does the output name the check and the stage that
   stopped, or does it fold several causes into one code?
2. **Why?** Does it say what differed, using only facts the caller is
   allowed to see, and does a known typed reason survive every boundary
   (storage, application, server, client, CLI)?
3. **What next?** Does it give one concrete next command, distinguish
   recorded, refused and unknown outcomes before suggesting a retry, and
   avoid silent success or silent stop?

| CLI code | Exit status | Retry safe | Next action |
| --- | ---: | --- | --- |
| `server_failed` | 1 | No | Check the server log and see `azami server --help`. |
| `ledger_migration_required` | 1 | No | Back up the Ledger and run the suggested explicit migration with the original server settings. |
| `ledger_migration_timeout` | 1 | When the original command is supplied | For `startup_deadline_exceeded`, check availability and wait for competing Ledger operations. For `startup_budget_insufficient`, the plan's upper time bound exceeded the remaining startup time. Repeat the original command with the same server settings. |
| `ledger_generation_incompatible`, `ledger_migration_policy_missing` | 1 | No | Use a release compatible with the Ledger or a release that declares a policy for every migration. |
| `ledger_metadata_invalid`, `ledger_history_invalid`, `ledger_schema_incomplete`, `ledger_migration_failed` | 1 | No | Follow the recovery guidance in the diagnostic and the [server deployment guide](../operations/server.md#startup-migrations). |
| `ledger_unavailable` | 1 | Depends on `cause` | Check the Ledger settings or retry the supplied server command according to the cause. JSON diagnostics and server logs include the cause without exposing the URL or driver message. |
| `team_target_id_required` | 2 | No | Inspect the Team by immutable ID. Recover an earlier command using only that attempt's original Team ID and Command ID. |
| `team_name_conflict` | 5 | No | Choose a name available among this Operator's active Teams. See create or rename help. |
| `team_name_not_found` | 5 | No | Inspect verified own seats with `azami member show` or the Operator directory with `azami team list --operator`. |
| `team_name_ambiguous` | 5 | No | Replace the existing Team selector with one of the authorized candidate IDs. Make simultaneous target forms agree. |
| `invalid_arguments` | 2 | No | See the help command supplied with the diagnostic. Team help is available through `azami pane list --help`, `azami team create --help`, `azami member add --help`, and `azami team close --help`. Status uses `azami team show --help`. General and migration help are available through `azami --help` and `azami server migrate --help`. |
| `task_id_prefix_required` | 2 | No | Use the complete Task ID returned by the current deployment, such as `task:example`. See the supplied Task command help. |
| `source_formation_mismatch` | 5 | No | Inspect the source Team with the supplied `azami team show` command. Supply a Formation file with the source Team's Formation ID. |
| `ledger_contains_secret` | 2 | No | Remove recognized credential text from the original input. The diagnostic omits the submitted text. |
| `reserved_member_id` | 2 | No | Choose a different ID for a new Member. See `azami team create --help` or the membership command's help. Existing seats and Role names keep their IDs. |
| `readiness_check_failed` | 4 | Yes | See `azami server --help` and check the listener and server settings before probing again. |
| `readiness_starting` | 16 | Yes | Wait for `Server listening`, then repeat `azami server check-ready` with the same server settings. |
| `hook_install_failed`, `hook_uninstall_failed` | 1 | No | Check the indicated provider settings and follow `azami hooks install --help` or `azami hooks uninstall --help`. |
| `hook_settings_conflict` | 1 | No | Wait for a held settings lock or review settings changed during the edit. Use the supplied hook command help. A diagnostic may report that the other provider was already updated. |
| `worker_input_empty` | 2 | Yes | Supply the expected input on stdin. The diagnostic links to the corresponding Worker command help. |
| `worker_input_cancelled` | 130 | Yes | Hidden input was cancelled before sending a request. Follow the help for that command. |
| `worker_input_failed` | 74 | Yes | Check the terminal before retrying. No request was sent. Follow the help for that command. |
| `local_protected_state_unsupported` | 69 | No | Run the operation on Linux or macOS. See the supplied command help. |
| `worker_enrollment_interrupted` | 130 | No | Enrollment may have completed remotely. Do not reuse the pairing input. Verify any prior saved credential with `azami worker recover SERVER`. Before joining again, have the Operator revoke the Node from the pairing output and issue fresh input. |
| `worker_pairing_interrupted` | 130 | No | The server may have issued a pairing input. If none was displayed, run `azami worker pairing` again for fresh input. Unseen input expires on the server. |
| `worker_revocation_interrupted` | 130 | No | Revocation may have completed remotely. Verify the original server and Node ID before repeating revocation for that same Node. See `azami worker revoke --help`. |
| `worker_replacement_required` | 78 | No | Inspect the previous enrollment and affected seats. See `azami worker recover --help` to keep the existing identity or `azami worker join --help` to explicitly replace it. |
| `worker_enrollment_busy` | 75 | Yes | Wait for the concurrent local join or recovery to finish, then repeat the original operation. |
| `output_failed` | 74 | No | When a Task write or Team creation was recorded, use the supplied read-only command to inspect the record. For other output failures, check the output destination and the command's effects. |
| `invalid_configuration` | 78 | No | Use `azami config explain` and correct the source named in the diagnostic. |
| `worker_credential_save_failed` | 78 | No | The server enrolled the reported Node and consumed the pairing input. Repair local credential storage, then have the Operator revoke that Node before issuing fresh input. |
| `worker_origin_save_failed` | 78 | No | Fix the Worker configuration directory and run `azami worker recover SERVER` with the original server origin. |
| `ledger_reader_registration_timeout` | 124 | Only when a retry command is supplied | Use the supplied command to retry server startup. Otherwise use `azami server --help` and check the settings. |
| `worker_receipt_socket_path_too_long` | 78 | No | Shorten `XDG_RUNTIME_DIR` or unset it to use the default. The message identifies the socket path. |

For `ledger_unavailable`, `network_unreachable`, `timeout`, and `busy`
permit retrying the original server or migration command. Verify the
endpoint, availability, or lock before retrying. For `name_resolution`,
`tls_failed`, `authentication_rejected`, and `database_missing`, check DNS,
TLS trust, credentials, or the database name in the effective Ledger URL.
Check `database_url` in the selected deployment file and any
`AZAMI_DATABASE_URL` override in the server environment. For `file_inaccessible` and `permission_denied`,
check SQLite file and directory permissions or the PostgreSQL role.
For `invalid_configuration` and `unknown`, inspect the settings and
database service before retrying. Diagnostic messages give the relevant
check and keep connection credentials private.

For `worker_replacement_required`, JSON includes `previous_enrollments`.
Each entry has an `origin`, a `node_id`, and `team_seat_counts` keyed by
Team ID. A null Node ID means the previous Node and its seat counts could
not be verified.

For membership writes, preserve the Team, command ID, ordered entries and verified
actor when following retry guidance. Do not switch authority or silently resolve
a new pane to recover a recorded command. A changed intent under the same ID
conflicts. New syntax does not replay pre-cutover intent versions: resolve those
with the old CLI before upgrading.

The following shared client classifications describe Operator and Member
connection diagnostics, the Team create/show/close and membership commands,
and Member reports.

| Client or Team code | Exit status | Retry safe | Next action |
| --- | ---: | --- | --- |
| `client_deadline_exceeded`, `client_unavailable` | 7, 8 respectively | Only when the CLI can repeat the original operation | Use the supplied retry command when `retry_safe` is true. For a start or seating write with no confirmed result, `retry_safe` is false and the CLI supplies `azami team show --team` with the affected Team ID. For a connection or picker read failure, follow the command-specific help or configuration guidance supplied with the diagnostic. |
| `client_ledger_reader_deadline_exceeded`, `client_ledger_reader_unavailable` | 7, 8 respectively | Yes | The Server refused the request before processing because it could not confirm Ledger read access. Use the supplied retry command. |
| `client_outcome_unknown` | 9 | No | Follow the supplied command-specific guidance before submitting another write. See [Report recovery](#report-recovery) or [Worker pairing, enrollment and revocation](#setup-and-remote-access) when applicable. |
| `client_endpoint_rejected`, `client_tls_failed` | 10, 11 respectively | No | Use `azami config explain` to inspect the resolved origin and settings. |
| `client_authentication_failed` | 12 | No | For Operator and Team command diagnostics, use `azami config explain`. For Member connection enrollment guidance, see `azami worker join --help`. |
| `client_protocol_incompatible`, `client_server_error_unknown` | 13, 14 respectively | No | Check the installed client with `azami --version`. If Role addition is unavailable, ask the Operator to update the server before sending the request again. |
| `client_member_credential_rejected` | 15 | No | Restore the intended Member's Worker binding without changing actors. Member connection diagnostics point to `azami worker --help`. Team command diagnostics point to `azami config explain`. |
| `team_actor_required` | 6 | No | Check the configured server with `azami config explain` and use an actor authorized for the Team. |
| `team_not_found` | 5 | No | Verify the Team ID and check the resolved origin with `azami config explain`. |
| `ledger_event_kind_unavailable` | 5 | No | Check server readiness with `azami server check-ready` and verify that the Ledger supports the required event. |
| `ledger_command_conflict` | 5 | No | Use the supplied `azami team show --team` command to inspect the requested Team before deciding what to do next. |
| `delivery_input_unresolved` | 5 | No | Check the supplied `azami team show` for a matching Receipt. If the outcome remains unknown after the input lease and grace period, the Team coordinator can record it with `azami team abandon-input`. |
| `delivery_input_lease_active` | 5 | Yes, after expiry | Wait for the lease and grace period to expire, then repeat the same command. |
| `team_ended`, `team_has_open_tasks` | 5 | No | Inspect the recorded state or outstanding work before choosing a new action. Follow the help command supplied with the diagnostic. |

From the coordinator's verified seat, use
`azami team abandon-input --team <TEAM-ID> --delivery <DELIVERY> --reason <REASON> --command-id <COMMAND>`
to record an unknown input outcome after the server's admission lease and
grace period expire. The owning Operator can add `--operator`. The reason
belongs to this invocation. Use
`azami team close --operator --team <TEAM> --command-id <COMMAND>` separately when the Team meets its closure
conditions. If the abandonment response is lost, inspect the affected Team
with the supplied `azami team show --team` command before deciding what to do.
An active lease diagnostic supplies the same status command. When the server
supplies the deadline, the terminal shows the approximate remaining wait in
seconds and JSON reports the deadline as `abandon_after_unix_ms`.

`azami task close` requires a Result from the current assignment. When that
Result is recorded and the input lease and grace period have expired, close
records any unresolved Delivery input as unknown and closes the Task in one
write. An active lease advises retrying the same close after expiry. Without a
current Result, the existing `delivery_input_unresolved` guidance identifies
the blocking Delivery when available and explains coordinator recovery.

The Team Operator or current coordinator can cancel an open Task
without a Result Report. The Operator runs
`azami task cancel <TASK> --operator --team <TEAM> --reason <REASON> --command-id <COMMAND>`.
The current coordinator omits `--operator` and uses its verified pane. Cancellation
records the reason, preserves existing Reports and Delivery evidence, and
rejects later Reports. If the command returns `delivery_input_unresolved`, the
coordinator or owning Operator uses the Delivery ID in the diagnostic to record the unknown input
outcome through `azami team abandon-input` after the lease and grace period
expire. Then the Operator or coordinator can cancel the Task.

Cancellation also atomically registers one Message and Delivery for the current
assignee. The command returns their identities without waiting for attention.
The Worker sends a cancellation-specific notice through the verified native
route; it does not request a Report on closed work. `cancellation_notices` in
`azami team show` and `azami task list --all` associates each notice with its own
Delivery evidence. A late Report keeps `task_already_closed` and directs the
Member to `azami task list --all`.

Cancellation, notice handoff, and `turn_started` do not prove that earlier tools
stopped or that effects were rolled back. Actual native consumption while an
agent waits on a question or permission is **unverified**. Those provider trials
are deferred; a failure in a required waiting state still requires design review.
No interrupt keys, permission approval, user-setting changes, or unguarded host
typing are used. A changed/removed seat invalidates an unadmitted notice, and an
unresolved notice admission protects the recipient's seat even with no open
Tasks. Unsupported Workers defer notices rather than receiving ordinary work.
The `worker_cancellation_unsupported` reason means the Worker must be updated for
future notices; `no_eligible_native_route` remains a distinct route failure.
Deferred cancellation notices are not automatically resent after a Worker update
or route repair. They are excluded from ordinary deferred-work recovery. Read
the cancellation through `azami task list --all`.
Historical generic deferrals retain their original reason and are not inferred
to mean unsupported Workers.

The recipient and current coordinator can read the cancellation and its reason
with `azami task list --all`. A standalone cancellation notice starts with its ledger
sequence. To continue, pass the returned cursor to `--after` with an explicit
`--team` and the same view. JSON provides `next_after` for the next page and `cursor` on each
entry. A cursor is valid only for its original Member and seat generation.
Read from the beginning after changing seats or when you only have a ledger
sequence.
`azami team show` shows the latest cancellation visible to the caller, and JSON
includes the visible count. Use `azami team close` once all Tasks are
terminal and all admitted Delivery inputs are resolved. After the Team ends,
the Team Operator can read the latest cancellation and its reason with
`azami team show --operator --team <TEAM>`.

With an observed Herdr session, a Worker can use the Codex session queue
or, on Linux and macOS, the Claude Code session socket. The Worker defers
an offer when it has no eligible native route.

Task list shows open work in sequence order in text and JSON. A Result leaves
the Task open until the coordinator closes it. Use `--all` to include closed
and canceled work, and `--json` to read scope and acceptance criteria.

Team show and Task list with `--all` display the Receipts available to the authenticated
actor. Native submission can leave the input outcome unknown. For a
native Delivery, the Worker can report `turn_started` from `agent_hook`
after the agent hook evidence matches the bound native session and
Delivery correlation token. The JSON fields `stage_code` and `source_code` give stable English
codes alongside the corresponding protocol numbers. `source_at` is
the observation time and `occurred_at` is the server recording time.
Each is either `null` or an object with `seconds` and `nanos`. Use
`event_id` to correlate the Receipt with the ledger. The
`after_team_end` flag marks Receipts recorded after Team end.

Delivery notices include a stable English `reason_code` in JSON. Pending
input uses `handoff_outcome_unknown`. A deferral can include
`non_submission` with `route_code` and `reason_code`. A recorded
abandonment uses `coordinator_reported_unknown_outcome` or
`operator_reported_unknown_outcome` for an explicit command. The author's
original explanation appears separately as `detail`. The existing Operator
and Member read permissions determine which notices appear.

When the native capability is unclear, read `azami team show --team <team> --json`
and find the affected Delivery. For `no_eligible_native_route`, use
`azami pane list --json` to locate the target node and pane and check its
`freshness` and `binding_revision`. On the Worker host, verify that the
target still runs the expected agent session and that its native route is
available. For a Claude Code session socket on Linux or macOS, the
Worker must be able to verify socket ownership for the intended session.
If `non_submission` is present, its route and reason distinguish an expired
deadline, a session mismatch, an unavailable adapter, and a refusal before
input. For `handoff_outcome_unknown`, inspect Receipts for the same Delivery
before taking another write action. Under Claude Code's default inbound
policy, each Azami Delivery to a `bypassPermissions` pane needs its own
approval in Claude Code. If the target pane shows a held peer message for
the Task, approve the original message once. Team show and Task list show
this conditional guidance in English or Japanese, and as English `guidance`
in the JSON pending notice. A missing Receipt leaves the outcome unknown.
See [Claude Code native Delivery approval](../architecture/agent-and-shell-integration.md#claude-code-native-delivery-approval).

### Expand an active Team

Use `azami member add --team TEAM --new-role helper@work-pane` to add a
Role and its first seat together. Repeat `--new-role ROLE@LABEL` for each pair
in the same batch. Check ready pane labels with `azami pane list`. Use the
ordinary positional or `--add ROLE@LABEL` form for existing vacant Roles in a
separate batch. A verified coordinator or the explicit owning Operator can add
Roles. The Team's existing Tasks and Deliveries keep their identities.

After a lost response, the CLI resubmits the resolved seating request within
its unary deadline. If the outcome remains unknown, repeat the supplied
command with the same Command ID, Team, ordered inputs and original actor. `azami team show`
labels added Roles separately. The original Formation snapshot stays intact, and
a follow-on Team only receives Roles in its submitted definition.

Use a server and CLI from the same build. A server can reject new Role
writes while an incompatible Ledger reader holds a lease. Starting a
capable reader can activate the new Event version before any Role is added.
Before replacing a development build, verify that the candidate can open
the retained Ledger. [Cutover policy](../adr/0013-fresh-ledger-release-cutover.md)

A status read shows current Team state. After an uncertain start, a missing
Team can mean the start is still in progress. After an uncertain seating
change, the number of seated Roles alone cannot distinguish plans that
leave that count unchanged.

The shared client also recognizes the following seating and handover
rejections with exit status 5 and retry safety false:
`seating_plan_stale`, `seat_binding_changed`, `target_session_ineligible`,
`role_occupant_changed`, `seating_plan_conflict`,
`member_has_open_tasks`, `handover_set_changed`, and
`coordinator_role_required`. Refresh the relevant Team and binding evidence
before confirming new intent. An invalid Team RPC argument uses
`invalid_arguments` and exit status 2.

### Report recovery

A Report is sent with one Command ID and an invocation deadline shared
by preparation, submission, and recovery. If the reply is lost, the CLI
checks for the recorded result under the same Member placement. If that
does not settle the result, it can submit the same command with a fresh
proof before the deadline. A matching recorded Report returns its
original Report ID.

If the outcome remains unknown, use the supplied exact retry command and
pass the original Report body on standard input. The diagnostic leaves
the body private. The inspection command shows the Task's report history.
See the [unary deadline](../configuration.md#set-the-client-unary-deadline)
for the time available for recovery.

### Reading Task Reports

`azami task read` returns the latest Progress or Result by Ledger sequence
within one Task. Omit the Task ID if the verified Member holds exactly one
open Task. If the seat or Task is ambiguous, choose from the listed candidates
with `--team` or `--task`. Use `--history` for ascending Report history.
`--page-size` and `--page-token` also select history.

The Task assignee and Team coordinator can read its Reports from their
verified seats. The same rule applies to reviewer Roles. If `task read`
returns `team_actor_required`, ask the assignee or coordinator to run the
suggested read from their seat and share the Report.

### Report body availability

Authorized users can read the report body for 30 days. When the body
has expired, `azami task read --json` returns
`body: null` for that report. The terminal output marks the body as
unavailable. Report metadata remains visible to authorized readers. See
[report retention](../adr/0004-delivery-and-state.md#phase-1-ledger-data).

### Load and failure classification

[ADR 0014](../adr/0014-keep-checks-and-shipping-outside-core.md) leaves check
execution, scheduling, and failure classification to repository tools. The
existing CLI failure contract still applies to Azami commands.

## Configuration

The [shared configuration requirements](../../openspec/changes/add-shared-config/specs/shared-config/spec.md)
define setting sources, precedence, and diagnostics.
`azami config explain` reports each effective public value and its source
for the local invocation. Use `--json` for stable keys and source
identifiers under `result`. The default display language source identifies
`os_locale` or `english_fallback`. If a configuration source is invalid
or unreadable, the command reports `invalid_configuration` on standard
error and exits with status 78. Correct the source in the diagnostic and
rerun `azami config explain`.
See [explicit server deployment files](../../openspec/changes/add-shared-config/design.md#select-the-server-deployment-file-explicitly)
for deployment files and listener overrides.

## Setup and remote access

Follow the [Server enrollment procedure](../operations/server.md#connect-a-worker-on-another-machine)
for TLS configuration, private CA import, and code approval. For
interactive enrollment on a compatible HTTPS Server, use `azami login SERVER`
for an Operator Client or `azami worker join SERVER --code` for a Worker.
Code enrollment and private CA trust use the exact HTTPS origin, including
any nondefault port. Import an updated trusted CA export and restart the
Worker to apply a CA change with the existing credential and Node ID.

### Legacy Worker pairing

Use legacy pairing for HTTP loopback, older compatible deployments,
scripts that supply a one-time pairing input on standard input, or a
Worker moving to a different origin.
A failed code enrollment or TLS check does not switch to this path.

Run `azami worker pairing SERVER` as a deployment Operator. Keep standard
output attached to a terminal and use the default output mode. The
one-time input appears alone below `Pairing input:` on stdout with the
Node ID shown separately. The join command for the canonical origin
appears on stderr. Supply only the one-time input to
`azami worker join SERVER` (without `--code`). Pairing and revocation read
the deployment Operator token from standard input.

On terminal stdin, pairing, join and revoke hide the input and prompt on
standard error. Wait for the prompt, then enter the Operator token for
pairing or revoke, or the one-time pairing input for join. Pipes and redirected files supply
only the first line without a prompt. If pairing cannot hide terminal
input, use a private token file as redirected stdin and keep standard
output attached to the terminal. With `--json`, join and revoke still hide
terminal input and suppress the prompt. Pairing requires terminal output in the
default output mode.

On an enrolled machine, join shows the previous server and, when it can
verify them, the previous Node and its active Team seats. Settle any Tasks
and arrange for an authorized user to vacate the affected seats first.
Use `azami worker recover SERVER` to keep the existing identity. To
intentionally replace it, confirm at the terminal or pass `--replace`.
JSON and redirected input or diagnostics require the flag. Join stops
before consuming the pairing input without approval, including when
inspection leaves the impact unknown.

After a replacement, stop using the previous Worker. During a
[coordinated cutover](../operations/upgrade-v0-0-3.md#5-start-the-server-then-clients),
defer revoking the old Node until the rollback window closes. For other
replacements, have the Operator revoke the old Node after the replacement.
Run `azami worker revoke SERVER NODE` against the old Server with the
Operator token on standard input. Seat moves require a separate operation.

During hidden input, Ctrl+C, SIGTERM, SIGHUP and SIGQUIT cancel before the
request is sent. Terminal settings and file flags are restored while the
terminal still exists. After Enter, these signals also interrupt the network
wait. If pairing is interrupted or its reply is lost, the server may
have issued an input. If none was displayed, request a new one. Any unseen
input expires on the server. If revocation is interrupted or its reply is
lost, verify the original server and Node ID. Repeating revocation for
that same server and Node is safe.

If join reports `worker_enrollment_interrupted` or `client_outcome_unknown`,
the server may already have enrolled the Node. No new credential was saved.
Do not reuse the pairing input. `azami worker recover SERVER` verifies a
previously saved credential only. Before joining again, ask the Operator to
revoke the Node identified in the original pairing output with
`azami worker revoke SERVER NODE`, then issue fresh pairing input. Do not
expose credentials in arguments.

When the terminal disappears, restoration cannot be guaranteed or verified;
the input error or SIGHUP is handled where possible. SIGKILL cannot be caught
and cannot run restoration. Restore a surviving terminal's settings from its
shell if needed. These limits do not justify falling back to visible input.

If `azami worker join SERVER` reports `worker_credential_save_failed`, the
reported Node was enrolled and the pairing input was consumed. Fix the
local credential store. Have the Operator run the displayed revoke command
with their token on standard input before issuing fresh pairing input.

If join reports `worker_origin_save_failed`, the reported Node’s credential
was saved. Fix the configuration directory and run `azami worker recover SERVER` with the
original origin. Recovery verifies the saved Worker credential before
writing the origin. The current Worker connection generation stays valid.
If a pairing input expired or there is no saved credential, have the
Operator issue a new pairing input.

Automated Tailscale address selection is planned. See the
[private-network pairing proposal](../../openspec/changes/trust-private-network-certificates/proposal.md).

## Installation and updates

Install Azami using the [Getting started guide](../getting-started.md#install-azami).
Run `azami setup` in a terminal to review the checked list of detected
integrations. Use Up and Down to move, Space to toggle a component, and
Enter to review the checked items and changed preferences. Press Enter
again on the review to install and save. Backspace returns to the checklist.
Esc or Ctrl-C cancels before applying any changes.
Tab or either horizontal arrow switches the display language. Submitting
the review saves a changed language preference in the user configuration. An explicit
`--lang` or `--yes` skips language selection.
For automation, use `azami setup --yes` (`-y`). With no terminal, setup
requires that explicit choice before writing. `--agent codex` or
`--agent claude` selects just that agent's skills and receipt hooks.
Setup reports the outcome for each component and offers optional short-code
registration for missing credentials. Choosing a role and confirming the
Server URL starts the same flow as `azami login` or `azami worker join
--code`. When both roles are missing, the combined option uses one
approval. Skipping or interrupting registration preserves installed
components. With `--yes`, setup only shows the standalone commands. A component whose status
cannot be checked stays visible and cannot be selected. A check or
installation failure yields `setup_incomplete` with exit status 5
and `retry_safe: false`. With `--json`, its standard error report includes
`setup.steps` with component outcomes
and the original diagnostics of failed steps. Use the reported next
commands to handle those steps individually. If saving the confirmed
language preference fails, setup reports the file and cause after running
the selected installers. A preference-only failure yields
`setup_language_save` with exit status 78.
Enabling the Herdr
plugin takes an explicit interactive choice or the enablement command shown
in the result. A local link can be enabled offline. A Herdr-managed plugin
uses Herdr's enable operation in a running session.

Update the binary through its original package channel. Run
`azami setup` again to reconcile installed integrations, or update an
individual component with its installer. See the
[Delivery receipt hook guide](../architecture/agent-and-shell-integration.md#delivery-receipt-hooks)
for hook installation and removal. For planned plugin, skill, and MCP
installation behavior, see the
[plugin lifecycle ADR](../adr/0006-plugins.md#installation-and-updates).

For v0.0.3 use matching server, Worker, and CLI builds. On a protocol
incompatibility, check `azami --version` and the running server and
Worker build identities. See
[identify a running build](../operations/server.md#identify-a-running-server-or-worker).

## Shell integration

Leave shell startup files untouched by default. The
[agent and shell integration design](../architecture/agent-and-shell-integration.md#shell-startup-and-completion)
describes planned opt-in shell configuration, static and dynamic completion,
and diagnostics. The `completion` command, `doctor`, and the setup flag
`--modify-shell-rc` are planned.

## Proposed xtask checks

- Model representative workflows and assert that each intent completes in one invocation.
- Reject clap inputs for observable revision, session, and pane values and any generic `-c key=value` override.
- Compare generated help and static completion with the clap definitions, then exercise the parser for listed commands and flags.
- Check that help groups `team`, `member`, `task`, and `pane` as resources,
  puts Task reports under write/read and incoming work under task list,
  and links human preparation through `azami help setup`. Check planned commands only when implemented.
- Check that the distribution supplies one `azami` executable with `server` and `worker` subcommands. Verify the web UI entry point when it ships.
- Exercise each declared failure kind, checking the enum code, retry safety, next commands, and exit code.
- Compare a failing check with timeout and resource exhaustion, and verify retries reuse the candidate and work item.
- Submit heavy work beyond a node's concurrency limit and verify the server queues the excess.
- Parse JSON-mode output for representative success and failure cases.
- Check the clap definitions for secret-bearing argv fields and exercise both stdin and environment token input.
- Verify configuration precedence and origin reporting with fixtures for all registered configuration layers and check the location reported for an unknown TOML key.
- Exercise each install target and verify that ordinary plugin installation preserves the explicit enablement step.
- Check manifest fixtures for required declarations, filter policies, and the bundled plugins' hook contract.
- Test target-specific and untargeted updates with channel fixtures and check direct-install checksum rejection and atomic activation.
- Exercise bundled reconciliation, incompatible external versions, permission increases, and version-check caching, opt-out, and silence.
- Run setup with isolated shell files to check the default No, the explicit non-interactive opt-in, repeat setup, and block removal.
- Simulate a detected Tailscale network (tailnet) address and verify listen-address ordering, TLS requirements, and revoked pairing links.
- Once dynamic completion is available, exercise the cache and confirm silent empty results when the server is unreachable.

## Stage 1 command surface

Use the [authoritative table](../../openspec/changes/rename-run-to-team/design.md#stage-1-authoritative-command-table)
for the full argument matrix. This guide ships with that executable cutover;
older development builds may still report `0.0.3-dev` but accept different syntax.

| Object | Operations |
| --- | --- |
| `team` | create, show, close, list; coordinator or Operator abandon-input |
| `member` | show, list, add, delete, move |
| `task` | list, create, write, read, wait, close, cancel |
| `pane` | list |
| `skills` | show; install, status, uninstall for human maintenance |

`azami help OBJECT` and `azami OBJECT --help` show the same local help.
`azami help setup` lists server, Worker, hooks, configuration and skill
maintenance. Bare objects perform no action and return usage errors. Removed
commands have no compatibility redirect or special migration hint.

### Selectors and authority

The shared selectors are `--team`, `--member`, `--task`, `--machine` and
`--operator`. Team names are available on the v0.0.3 Team surface. Machine names,
Task titles and independent messages have separate changes.
Existing `run:` Team IDs remain unchanged, including newly created Team IDs.

Member authority is the default. The Worker verifies the acting pane;
`--member` is the target, never an actor override. Writes require exactly one
verified seat; use `--team` to disambiguate. Read-only own-context operations
can return multiple explicitly scoped results; `member show` with no selectors
returns all verified own seats, including an empty list. `--operator` explicitly
selects Operator authority only on supported commands; no failure switches
credentials. Operators have no implicit own Team or Member.

Task create requires an explicit recipient and accepts a Member ID or a Role
ID. Member show also accepts a Role when that seat is visible to the caller.
An exact Member ID takes precedence in both commands. Task write/read may infer exactly
one open Task held by the actor; write requires `--kind progress` or `result`.
Task wait without IDs watches all readable open Tasks from the current coordinator seat.
Task close and cancel require explicit Task IDs. Team close requires an explicit
Team. Member delete requires explicit Member IDs. Targets never choose the actor.
The primary target may be positional where the table permits it; matching
positional/flag inputs agree, conflicting ones fail before mutation.

`team list` and `pane list` reject `--team`. Their authorized scope spans Nodes;
`--machine` filters by immutable Node ID. Team list is limited to active Teams
of the same Operator owner and is denied to ordinary Members. Member list is
same-Team only. `member show coordinator` reads the current seat.
From a seated pane, `member list --team TEAM` lists each Message recipient's
Member ID, Role ID, and current window label when available. The JSON retains
`message_recipient_ids` and adds `message_recipients` with `member_id`,
`role_id` and `window_label`.

Authorized seat details show any configured Worker display name beside the
Node ID. In JSON, `seat.node_id` stays the same and `seat.node_display_name`
appears when a name is available. Duplicate names are allowed, and
`--machine` still takes a Node ID. See [Worker display name configuration](../configuration.md#set-a-worker-display-name).

A coordinator can use `azami team list` from their verified seat to record
another Team's immutable ID. The listed coordinator Node ID identifies a
machine. For future communication, a Team ID is an unambiguous destination,
including for Teams named `coordinator` or `member`. A private Message to
that Team resolves its current coordinator.

Membership batches are add (`ROLE@LABEL`), delete (Member IDs), or move
(`ROLE=MEMBER`). They are atomic within one verb; mixing operations or a plan
file is not supported. Open Task holders and unresolved Delivery inputs retain
existing protections. See [membership operations](../seated-run-commands.md).

`team abandon-input` requires an explicit immutable Team ID, a Delivery ID or
registered eight-digit hexadecimal reference via `--delivery`, a reason, and a
Command ID. Task cancel also requires `--reason`.

After a confirmed Task write, `task create` succeeds even if Delivery is
deferred or unconfirmed. Check the supplied `azami team show` command for
current evidence. The same Command ID and inputs identify the same Task and
can reoffer eligible Delivery. JSON retains `task_id` and `command_id`
and adds `delivery` and `next_commands` to the result.

For `azami task create`, supplying `-c` (`--command-id`) without `--team`
only looks up the original command. It creates no Task.

### Team Messages

An authorized read reports `message_body_missing` with exit 1 when the ledger
contains a live Message but has lost its body. Ask the Server operator to
check the ledger and backup before trying again. Expired bodies are displayed
as expired. Unavailable Message IDs use the separate `message_not_found` code.

Use `azami message write coordinator` for the current Team's coordinator,
`azami message write member ROLE` for a Member on the same Team, or
`azami message write TEAM_ID` as coordinator to contact another Team's
coordinator. Write the private body on standard input. Use `--team` to select
your own verified seat when needed. If you are seated as a Member and need to
contact another Team, use `azami message write coordinator` and ask your
coordinator to relay the Message. The cross-Team refusal is
`message_cross_team_coordinator_required` (exit 5, unsafe to retry). It is
based on your source seat and appears regardless of the target's existence
or state. Unavailable destinations otherwise use
`message_destination_unavailable`.
Upgrade the CLI for the relay guidance and exit 5. An older CLI paired with
the updated Server stops at Prepare with `client_server_error_unknown`
and exit 14.

Use `azami message read` for the latest
received Message, `azami message read --history` for the paged inbox,
or `azami message read MESSAGE_ID` for an exact read. Repeating a history
page can show the same Messages again. Use the returned page token to reach
older Messages. Expired Messages show their metadata. Reading can place the
body in your terminal or agent transcript.

For example, use `azami message write member lead` when the coordinator's
Role is `lead`. A current exact Member ID takes precedence over a matching
Role ID. A vacant or ambiguous Role cannot receive a Message. Use the
recipient list to find the intended Member ID. Use
`azami message write member --member-id MEMBER_ID` for an exact Member ID.
Reply commands use this form so a reply fails if its original sender no
longer has a seat on the Team. This form requires an updated Server.

Use `azami message list --sent` to see the latest 20 recipients of Messages
sent from your current Member seat. An announcement has one row per recipient.
Each row shows when the delivery last changed and whether it is waiting, handed
off to the window, started, or unknown. An older delivery may be unconfirmed
in this list when its input was permitted but the list finds no receipt. The
body preview is limited to its first 240 bytes and is omitted once the body
expires.

`azami message list --sent --undelivered` looks across unfinished deliveries,
including older ones, and shows how many matching recipients follow the first
20. It lists recipients with a recorded delivery or notice.
`azami message list --sent --json` includes the same stages, delivery timestamps
in Unix milliseconds, and reasons when available. Use `--team TEAM` to choose
the acting seat when several Teams match.

Use `azami message write --all` to notify the other active coordinators
under the same Operator. The audience excludes all coordinator seats
bound to your current session in the same pane. `--all` is short for
`--all-coordinators`.
With `--operator`, the audience includes all eligible coordinators
owned by that Operator. The receipt reports the recorded count and each
recipient's notice state. Include a reply address in the body if needed.

If a write's outcome is uncertain, run the supplied lookup command with the
original Command ID and standard input redirected from `/dev/null`. A lookup
reports the recorded or pending outcome without resubmitting the body.
For a recorded send, the original sender may also pass the eight-digit
reference with `-c`, keeping the original Team or explicit Operator mode.
The lookup returns the full Command ID.
