# CLI conventions

Run `azami --help` and the relevant subcommand's help for the commands
and options available in the installed executable.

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
[canonical CLI specification](../../openspec/specs/canonical-cli-surface/spec.md)
defines the current command and argument contract. For the coordinated cutover, follow the
[v0.0.3 upgrade procedure](../operations/upgrade-v0-0-3.md).

Users install one executable, `azami`. See [Getting started](../getting-started.md)
for Server and Worker setup.

Provide a JSON output mode. Keep secrets out of argv. Register a Node with
`azami node add SERVER`. Member commands obtain their Member credentials
through the local Worker. See
[Setup and remote access](#setup-and-remote-access) for Worker enrollment.

Run `azami team create NAME` from a verified, unseated agent window on an
enrolled Node. Azami seats that window as `lead`. Use `--formation FILE`
to supply a custom definition. If its coordinator has no explicit
`--seat`, use the invoking window. Reserve `--seat ROLE=MEMBER@LABEL` for
creation with a Formation file. Add Roles and seats later using
`azami member add --new-role ROLE@LABEL`. If the outcome of a creation with explicit
windows is unknown, use the suggested `azami team show` or
`azami team list` command to check the recorded Team. If the change is
absent, verify the selected windows before submitting a new operation.
For creation without explicit windows, repeat the original intent with
the reported `--command-id`.

### Human-readable output

Start with a short summary of the current outcome and the next action, when
there is one. State whether the command succeeded or failed. Show history
and listings only when requested through an explicit option. The existing
`--json` output contract applies independently of these display rules.

To read Task reports before accepting a result, run
`azami task read TASK --history`.
The command uses the Member identity verified by the local Worker.
Reports appear in ledger order. In JSON, a missing report body is
`null`. Use the returned `next_page_token` as `--page-token` to read
the next page at the server's default size.

### CLI presentation language

Place `--lang` immediately after `azami`, as in
`azami --lang ja server --help`. The `--lang=ja` form also works.
A missing value, repeated flag, or a flag elsewhere before the argument
terminator is a usage error. For these language-option errors, the
CLI points to `azami --help`.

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
returns its success value under `result` on standard output, except
`message list`, which returns top-level `messages` and `remaining`. A failure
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
`azami team close --help`. Supply a Team name, eight-digit reference, or immutable ID even when one own seat exists. Text is localized; JSON diagnostic prose remains English.
The exact missing-argument list follows clap's positional/flag contract rather
than a separately maintained example transcript.

The optional `diagnostic` object contains a required `reason`, an optional
`observation_stage`, and at most one of nonempty canonical `arguments` or a
positive `input_position`.
Inapplicable fields are omitted. Reasons are `missing_argument`,
`missing_subcommand`, `unknown_argument`, `unknown_command`, `invalid_value`,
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

Register the machine with `azami node add SERVER`. Use `azami node show`
to inspect enrollment and `azami member show` to inspect the verified seat.
Do not paste credentials into an agent conversation.

Unknown Teams, mismatched Members, and unrecognized remote verification reasons
share the opaque binding rejection, Worker recovery help and exit 15. Verified
stages include missing pane context, unavailable observation, a changed binding,
and an elapsed deadline or expired preparation. They retain the connection
failure code and exit, omit binding and credential values, and point to
`azami member show` or `azami node show`. A missing verified window context for a read
points to that command's help. Use a seated pane to inspect your own seat.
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
| `invalid_port` | 78 | No | Set a port from 1 to 65535 in the named setting, then run the supplied `azami server show config` command. |
| `port_conflict` | 78 | No | Give the API and health checks different ports, then run the supplied `azami server show config` command. |
| `listener_address_in_use` | 1 | No | The message names the occupied API or health check port. Stop the program that uses it, or choose another port, then start the Server again. If another Server is already running, check it with the supplied `azami server show` command. |
| `ledger_migration_required` | 1 | No | Back up the Ledger, then follow the suggested Server startup command with the original settings. See the [startup migration procedure](../operations/server.md#startup-migrations). |
| `ledger_migration_timeout` | 1 | When the original command is supplied | For `startup_deadline_exceeded`, check availability and wait for competing Ledger operations. For `startup_budget_insufficient`, the plan's upper time bound exceeded the remaining startup time. Repeat the original command with the same server settings. |
| `ledger_generation_incompatible`, `ledger_migration_policy_missing` | 1 | No | Use a release compatible with the Ledger or a release that declares a policy for every migration. |
| `ledger_reader_incompatible` | 1 | No | A newer Server has used this Ledger. Compare the running version with `azami --version`, then update the Server to that version or later. |
| `ledger_metadata_invalid`, `ledger_history_invalid`, `ledger_schema_incomplete`, `ledger_migration_failed` | 1 | No | Follow the recovery guidance in the diagnostic and the [server deployment guide](../operations/server.md#startup-migrations). |
| `ledger_unavailable` | 1 | Depends on `cause` | Check the Ledger settings or retry the supplied server command according to the cause. JSON diagnostics and server logs include the cause without exposing the URL or driver message. |
| `team_target_id_required` | 2 | No | Inspect the Team by immutable ID. Recover an earlier command using only that attempt's original Team ID and Command ID. |
| `team_name_conflict` | 5 | No | Choose a name available among this Operator's active Teams. See create or rename help. |
| `team_name_not_found` | 5 | No | Inspect verified own seats with `azami member show` or the Team directory with `azami team list`. |
| `team_name_ambiguous` | 5 | No | Replace the existing Team selector with one of the authorized candidate IDs. |
| `invalid_arguments` | 2 | No | See the help command supplied with the diagnostic. Team help is available through `azami pane list --help`, `azami team create --help`, `azami member add --help`, and `azami team close --help`. Status uses `azami team show --help`. General and Server startup help are available through `azami --help` and `azami server start --help`. |
| `task_id_prefix_required` | 2 | No | Use the complete Task ID returned by the current deployment, such as `task:example`. See the supplied Task command help. |
| `source_formation_mismatch` | 5 | No | Inspect the source Team with the supplied `azami team show` command. Supply a Formation file with the source Team's Formation ID. |
| `ledger_contains_secret` | 2 | No | Remove recognized credential text from the original input. The diagnostic omits the submitted text. |
| `reserved_member_id` | 2 | No | Choose a different ID for a new Member. See `azami team create --help` or the membership command's help. Existing seats and Role names keep their IDs. |
| `readiness_check_failed` | 4 | Yes | See `azami server --help` and check the listener and server settings before probing again. |
| `server_configuration_invalid` | 78 | No | Correct the reported file, line, or settings. Values are never printed. Then run `azami server show config` with the candidate executable and the same startup settings. |
| `readiness_starting` | 16 | Yes | Wait for `Server listening`, then repeat `azami server show` with the same server settings. |
| `hook_install_failed`, `hook_uninstall_failed` | 1 | No | Check the indicated provider settings and follow `azami hooks install --help` or `azami hooks uninstall --help`. |
| `hook_settings_conflict` | 1 | No | Wait for a held settings lock or review settings changed during the edit. Use the supplied hook command help. A diagnostic may report that the other provider was already updated. |
| `worker_input_cancelled` | 130 | Yes | Hidden input was cancelled before sending a request. Follow the help for that command. |
| `worker_input_failed` | 74 | Yes | Check the terminal before retrying. No request was sent. Follow the help for that command. |
| `local_protected_state_unsupported` | 69 | No | Run the operation on Linux or macOS. See the supplied command help. |
| `output_failed` | 74 | No | When a Task write or Team creation was recorded, use the supplied read-only command to inspect the record. For other output failures, check the output destination and the command's effects. |
| `invalid_configuration` | 78 | No | Use `azami config show` and correct the source named in the diagnostic. |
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

For registration recovery or replacing a credential with
`azami node add SERVER --replace`, see [Worker registration and recovery](#worker-registration-and-recovery).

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
| `client_deadline_exceeded`, `client_unavailable` | 7, 8 respectively | Only when the CLI can repeat the original operation | Use the supplied retry command when `retry_safe` is true. For a start or seating write with no confirmed result, `retry_safe` is false and the CLI supplies `azami team show` with the affected Team ID. For a connection or picker read failure, follow the command-specific help or configuration guidance supplied with the diagnostic. |
| `client_ledger_reader_deadline_exceeded`, `client_ledger_reader_unavailable` | 7, 8 respectively | Yes | The Server refused the request before processing because it could not confirm Ledger read access. Use the supplied retry command. |
| `client_outcome_unknown` | 9 | No | Follow the supplied command-specific guidance before submitting another write. See [Report recovery](#report-recovery) or [Worker pairing, enrollment and revocation](#setup-and-remote-access) when applicable. |
| `client_endpoint_rejected`, `client_tls_failed` | 10, 11 respectively | No | Use `azami config show` to inspect the resolved origin and settings. |
| `client_authentication_failed` | 12 | No | For Operator and Team command diagnostics, use `azami config show`. For Member connection enrollment guidance, see `azami setup --help`. |
| `client_protocol_incompatible`, `client_server_error_unknown` | 13, 14 respectively | No | Check the installed client with `azami --version`. If Role addition is unavailable, ask the Server administrator to update the server before sending the request again. |
| `client_member_credential_rejected` | 15 | No | Restore the intended Member's Worker binding without changing actors. Member connection diagnostics point to `azami worker --help`. Team command diagnostics point to `azami config show`. |
| `team_actor_required` | 6 | No | Check the configured server with `azami config show` and use an actor authorized for the Team. |
| `team_not_found` | 5 | No | Verify the Team ID and check the resolved origin with `azami config show`. |
| `ledger_event_kind_unavailable` | 5 | No | Check server readiness with `azami server show` and verify that the Ledger supports the required event. |
| `ledger_command_conflict` | 5 | No | Use the supplied `azami team show` command to inspect the requested Team before deciding what to do next. |
| `delivery_input_unresolved` | 5 | No | Add `--json` to the supplied `azami team show` to find a matching Receipt. If the outcome remains unknown after the input lease and grace period, the Server records it. Check Task status with `azami task list` or `azami team show`. For Message input, the Server notifies the original sender. |
| `delivery_input_lease_active` | 5 | Yes, after expiry | Wait for the lease and grace period to expire, then repeat the same command. |
| `team_ended`, `team_has_open_tasks` | 5 | No | Inspect the recorded state or outstanding work before choosing a new action. Follow the help command supplied with the diagnostic. |

The Server settles unknown Delivery input on its existing maintenance pass.
Use the supplied `azami team show` command to check the recorded outcome.
An active lease diagnostic supplies the same status command. When the server
supplies the deadline, the terminal shows the approximate remaining wait in
seconds and JSON reports the deadline as `abandon_after_unix_ms`.

`azami task close` requires a Result from the current assignment. From a
coordinator seat in one selected Team, omit the Task ID if exactly one open
Task has such a Result. With several, the CLI lists Task IDs, summaries,
and assignees. Progress alone does not qualify. Retry uncertain closure with
the selected immutable Team and Task IDs in the supplied command. When the
Result is recorded and the input lease and grace period have expired, close
records any unresolved Delivery input as unknown and closes the Task in one
write. An active lease advises retrying the same close after expiry. Without a
current Result, the existing `delivery_input_unresolved` guidance identifies
the blocking Delivery when available and explains automatic settlement.

The current coordinator can cancel an open Task without a Result Report
using `azami task cancel <TASK> --team <TEAM> [--reason <REASON>] --command-id <COMMAND>`
from the verified coordinator pane. Cancellation records any reason given, preserves
existing Reports and Delivery evidence, and rejects later Reports. If the
command returns `delivery_input_unresolved`, check the Delivery ID in Team
status with `--json`. The coordinator can cancel after the Server settles the input.

Cancellation also atomically registers one Message and Delivery for the current
assignee. The command returns their identities without waiting for attention.
The Worker sends a cancellation-specific notice through the verified native
route; it does not request a Report on closed work. `cancellation_notices` in
`azami team show --json` and `azami task list --all` associates each notice with its own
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
`azami team show` highlights undelivered cancellation notices. Its JSON
includes the latest visible cancellation and the visible count. Use
`azami team close TEAM` once all Tasks are terminal and all admitted
Delivery inputs are resolved.

With an observed Herdr session, a Worker can use the Codex session queue
or, on Linux and macOS, the Claude Code session socket. The Worker defers
an offer when it has no eligible native route.

Task list shows open work in sequence order in text and JSON. A Result leaves
the Task open until the coordinator closes it. Use `--all` to include closed
and canceled work, and `--json` to read scope and acceptance criteria.

Team show and Task list with `--all` display the Receipts available to the authenticated
actor. Admitted input shows `confirming_input` while it awaits confirmation.
If the reservation expires without confirmation, the result becomes unknown. For a
native Delivery, the Worker can report `turn_started` from `agent_hook`
after the agent hook evidence matches the bound native session and
Delivery correlation token. The JSON fields `stage_code` and `source_code` give stable English
codes alongside the corresponding protocol numbers. `source_at` is
the observation time and `occurred_at` is the server recording time.
Each is either `null` or an object with `seconds` and `nanos`. Use
`event_id` to correlate the Receipt with the ledger. The
`after_run_end` flag marks Receipts recorded after Team end.

Delivery notices include a stable English `reason_code` in JSON. Pending
handoff uses `awaiting_handoff`. Admitted input uses
`awaiting_input_confirmation` until confirmed or expired. A deferral can include
`non_submission` with `route_code` and `reason_code`. A recorded
abandonment uses `coordinator_reported_unknown_outcome` or
`operator_reported_unknown_outcome` for an explicit command. The author's
original explanation appears separately as `detail`. The existing Operator
and Member read permissions determine which notices appear.

When the native capability is unclear, read `azami team show <team> --json`
and find the affected Delivery. For `no_eligible_native_route`, check
whether the target appears in `azami pane list --json`. On the Worker host,
verify that the target still runs the expected agent session and that its native route is
available. For a Claude Code session socket on Linux or macOS, the
Worker must be able to verify socket ownership for the intended session.
If `non_submission` is present, its route and reason distinguish an expired
deadline, a session mismatch, an unavailable adapter, and a refusal before
input. For `input_outcome_unknown`, inspect Receipts for the same Delivery
before taking another write action. Under Claude Code's default inbound
policy, each Azami Delivery to a `bypassPermissions` pane needs its own
approval in Claude Code. If the target pane shows a held peer message for
the Task, approve the original message once. Team show and Task list show
this conditional guidance in English or Japanese, and as English `guidance`
in the JSON pending notice. A missing Receipt leaves the outcome unknown.
See [Claude Code native Delivery approval](../architecture/agent-and-shell-integration.md#claude-code-native-delivery-approval).

### Expand an active Team

Use `azami member add --new-role helper@work-pane` to add a
Role and its first seat together. Repeat `--new-role ROLE@LABEL` for each pair
in the same batch. Use `azami pane list` to find eligible windows. An eligible
Codex window can take a seat before its conversation starts.
Use the positional `ROLE@LABEL` form for existing vacant Roles in a separate
batch. If you omit the window, Azami counts eligible windows with or without
a conversation. A verified coordinator can use `--new-role ROLE` or `member add ROLE` when
only one eligible window is free in that Team. Use `azami member add` when
the Team also has exactly one vacant Role. If several windows qualify,
the CLI lists Node, pane, and label. If windows share a label, use the Node
and pane to identify the intended window, give it a unique label, then use
`ROLE@LABEL`. Window IDs select only windows on the caller's Node. For a
window on another Node, use its unique label. The same rule applies to
`--seat ROLE=MEMBER@LABEL` on Team creation.
The Team's existing Tasks and Deliveries keep their identities.

If an addition with an explicit window has an unknown outcome, use the
suggested `azami team show` command to check the Team and its seats. If the
change is absent, verify the selected windows before submitting a new
operation. When the addition did not specify a window, repeat the supplied
command with the same Command ID, Team, ordered inputs and original actor
to look up the original addition. `azami team show` labels added Roles
separately. The original Formation snapshot stays intact, and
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
with `--team` or a positional Task ID. Use `--history` for ascending
Report history. A page token also selects history.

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

The [shared configuration requirements](../../openspec/specs/shared-config/spec.md)
define setting sources, precedence, and diagnostics.
`azami config show` reports each effective public value and its source
for the local invocation. Use `--json` for stable keys and source
identifiers under `result.settings`. The default display language source identifies
`os_locale` or `english_fallback`. If a configuration source is invalid
or unreadable, the command reports `invalid_configuration` on standard
error and exits with status 78. Correct the source in the diagnostic and
rerun `azami config show`.
See [explicit server deployment files](../../openspec/changes/archive/2026-12-30-add-shared-config/design.md#select-the-server-deployment-file-explicitly)
for deployment files and listener overrides.

## Setup and remote access

Follow the [Server enrollment procedure](../operations/server.md#connect-a-worker-on-another-machine)
for TLS configuration, private CA trust, and code approval. For
interactive enrollment on an HTTPS Server, use `azami node add SERVER`
to register the Node.
Code enrollment and private CA trust use the exact HTTPS origin, including
any nondefault port. If the CA changes, update the operating system trust
store and restart the Worker to use the existing credential and Node ID.

### Worker registration and recovery

Follow [approval-code registration and recovery](../getting-started.md#register-with-a-live-approval-code).
To repair a saved origin, run `azami node add SERVER` with the original
registration origin. The saved credential stays in place until enrollment
succeeds. Keep local pending state when the completion result is unknown.

A Server administrator revokes a Node locally with
`azami server node delete NODE --config server.toml`.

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
`--agent agy` selects the Antigravity CLI settings and receipt hooks.
Setup reports the outcome for each component and displays `azami node add SERVER`
when registration is needed. Registration configures the Worker login service.
A component whose status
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
for hook installation and removal and the
[role skill guide](../architecture/agent-and-shell-integration.md#bundled-role-skills)
for skill management.

For v0.0.3 use matching server, Worker, and CLI builds. On a protocol
incompatibility, check `azami --version` and the running server and
Worker build identities. See
[identify a running build](../operations/server.md#identify-a-running-server-or-worker).

## Shell integration

`azami setup` leaves shell startup files untouched. v0.0.3 does not
provide a shell completion command or install completion scripts. Use
`azami --help` or the relevant command's `--help`, for example
`azami task list --help`.

## Proposed xtask checks

- Model representative workflows and assert that each intent completes in one invocation.
- Reject clap inputs for observable revision, session, and pane values and any generic `-c key=value` override.
- Compare localized help with the clap definitions and exercise the parser for listed commands and flags.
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

## Command surface

Start with `azami --help` for everyday commands on your platform. Run
an object's or verb's `--help` for its arguments and defaults. For example, `azami help team` and
`azami team --help` both show Team help, and `azami task create --help`
shows Task creation syntax. Compare the commit shown by `azami --version`
when matching development builds.

When input remains unconfirmed after the delivery lease and grace period,
the Server records an unknown outcome. Check expired Task input with
`azami task list` or `azami team show`. For sent Messages, use
`azami message list`. A late Receipt can supply evidence for the original input.
`azami help setup` lists server, Worker, hooks, configuration and skill
maintenance. Bare objects perform no action and return usage errors. Removed
commands have no compatibility redirect or special migration hint.

### Selectors and authority

Use positional Member and Task targets. The `--team` and `--node`
options select Team scope and filter by Node ID. Team names are supported,
and immutable Team IDs retain the `run:` prefix.

Member authority is the default. The Worker verifies the acting pane;
A positional Member is the target. The verified caller supplies the authority. Writes require exactly one
verified seat; use `--team` to disambiguate. Read-only own-context operations
can return multiple explicitly scoped results; `member show` with no selectors
returns all verified own seats, including an empty list. The Node’s
registration also supports scoped reads and initial Team creation.

Task create accepts a Member ID or Role ID and can infer the recipient when
exactly one other Member is seated. Member show also accepts a visible Role.
An exact Member ID takes precedence in both commands. Task write/read may infer exactly
one open Task held by the actor; write requires `--kind progress` or `result`.
Task wait without IDs watches all readable open Tasks from the current coordinator seat.
Task cancel requires an explicit Task ID. Task close can infer the only
open Task with a current Result. With a Command ID and no Task ID, Task
close only looks up the recorded operation. Team close requires an
explicit Team. Member delete requires each Member's ID, Role ID, or eight-digit
reference. Targets never choose the actor.
If Team close returns an unknown outcome, use the suggested Team show command.
For a manual repeat, keep the original Team, authority and Command ID from
`retry_same_command`. The same authorized request replays a recorded close.
Pass primary targets positionally, as shown in each command's help. Retired
target flags such as `--task` and `--member` fail as unknown arguments.

`team list` and `pane list` reject `--team`. The `--node` filter uses an
immutable Node ID. Team list shows authorized active Teams. Pane list spans
Nodes from a verified seat. Before seating, the view is limited to the
caller's Node. Its `targets` carry opaque `target_id` values. Member list is
same-Team only. `member show coordinator` reads the current seat.
From a seated pane, `member list TEAM` lists each Message recipient's
Member ID, Role ID, and current window label when available. The JSON retains
`message_recipient_ids` and adds `message_recipients` with `member_id`,
`role_id` and `window_label`.

Authorized seat details show any configured Worker display name beside the
Node ID. In JSON, `seat.node_id` stays the same and `seat.node_display_name`
appears when a name is available. Duplicate names are allowed, and
`--node` still takes a Node ID. See [Worker display name configuration](../configuration.md#set-a-worker-display-name).

A coordinator can use `azami team list` from their verified seat to record
another Team's immutable ID. The listed coordinator Node ID identifies a
machine. For future communication, a Team ID is an unambiguous destination,
including for Teams named `coordinator` or `member`. A private Message to
that Team resolves its current coordinator.

Add takes `ROLE[@LABEL]` entries and delete takes Member IDs,
Role IDs, or eight-digit Member references. For Role changes, move takes Member IDs and one `--role ROLE` per Member, paired in
the same order. Each batch applies atomically within one verb. Open Tasks
and unresolved Delivery inputs can block membership changes. See
[membership operations](../seated-run-commands.md).

Task create accepts repeated `--acceptance` criteria. Omit it to leave
the criteria empty. Task cancel accepts an optional `--reason`.

After a confirmed Task write, `task create` succeeds even if Delivery is
deferred or unconfirmed. Check the supplied `azami team show` command for
current evidence. The same Command ID and inputs identify the same Task and
can reoffer eligible Delivery. JSON retains `task_id` and `command_id`
and adds `delivery` and `next_commands` to the result.

For `azami task create`, pass the original `--command-id` with no recipient,
summary, acceptance criteria, or editable paths for a read-only lookup. Use
`--team` only to select the Team. With the full creation inputs, the same
Command ID and verified actor identify the same write whether the Team is
selected explicitly or from the current seat.

### Targets already established by a seat

Omit `--team` in routine commands from a single verified seat. Add it when the
window has more than one eligible Team. `task create --summary TEXT` uses the
only other seated Member. Specify your own Role to assign a Task to yourself.
Without an explicit Role, `member add` requires one
vacant Role and one eligible window. `team rename --name NAME` uses the current
coordinator's Team. `message write -c ID` checks a recorded send in the current
seat without writing a Message. After saving a new Message, the Server
waits up to 250 ms for direct dispatch. A recorded reply can show delivery
still waiting while dispatch continues.

When providing a Command ID to write a Report, also specify its Task.
Use the original full Team and Command IDs for an uncertain write. A cross-Team
reply retains its explicit original destination. Keep explicit options for
nondefault behavior, such as paging or replaying a wait.

### Short references

Decided on 2026-12-24: do not add safeguards against two IDs sharing the same
eight-digit reference. Two generated IDs match with a probability of about
1 in 4.3 billion (`1 / 2^32`), so extra code, longer output, and extra tests
cost more than they protect.

- Resolve short references through the shared lookup. It refuses a reference
  that does not select exactly one record. Do not add candidate lists, error
  messages, or tests for a collision.
- Show eight digits or a name in text for people and agents. Do not keep a
  full ID in that text only because its short form might collide.
- `--json` output, stored records, and the reconciliation of an uncertain write
  keep full IDs. A reply to another Team keeps its explicit destination.

### Team Messages

An authorized read reports `message_body_missing` with exit 1 when the ledger
contains a live Message but has lost its body. Ask the Server administrator to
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

Use `azami message read` for the latest received Message, `azami message read --history`
for received Messages by page, or `azami message read MESSAGE_ID` for an exact read. Repeating a history
page can show the same Messages again. Use the returned page token to reach
older Messages. Expired Messages show their metadata. Reading can place the
body in your terminal or agent transcript. Exact text reads and history show
the Member sender, for example `From 1a2b3c4d / lead`. A window notice includes
the same eight digits of a generated Team ID in its existing heading. Use
`--json` to read the full Team and Member IDs.
If two Teams share a reference, use the full Team ID when addressing a reply.

A successful Member command can end with a waiting-Message hint on standard
error in human-readable mode. It counts readable Messages still awaiting
input in the indicated Team. Open the inbox with the suggested
`azami message read --history` command. If a Message with the same short
number enters the conversation later, it is the same Message. History marks
the row `Window delivery unconfirmed` while it is still waiting for window
input. Reading history leaves delivery pending.

For example, use `azami message write member lead` when the coordinator's
Role is `lead`. A current exact Member ID takes precedence over a matching
Role ID. A vacant or ambiguous Role cannot receive a Message. Use the
recipient list to find the intended Member ID. Use
`azami message write member id=MEMBER_ID` for an exact Member ID.
Reply commands use this form so a reply fails if its original sender no
longer has a seat on the Team.

Use `azami message list` to see the latest 20 recipients of Messages
sent from your current Member seat. A historical announcement has one row per
recipient. Use `message read` with a Message ID to inspect an individual Message.
Pass a retired announcement Command ID to `azami message write -c COMMAND_ID`
to see `message_not_found`.
Each row shows when the delivery last changed and whether it is waiting,
awaiting confirmation, handed off to the window, started, not delivered, or unknown.
If a seat is removed before a Message is offered, the sent list shows
`not_delivered`. An offered Message reaches the same status when the Worker
confirms that it never entered the original conversation. A lookup of the
original write with `azami message write -c COMMAND_ID` from the sender's seat
also shows the Message as not delivered. While the Worker checks the offer,
the list and lookup show `awaiting_confirmation`.

When a recorded Message is still pending and the current Worker observation
shows that the recipient's seated window is missing, the write explains that
the Message remains pending. If window delivery is still unconfirmed, the
write shows `Window delivery is unconfirmed.` and includes the lookup command.
You can leave the original Message pending while it awaits confirmation. Waiting
Messages can still reach their existing seat after a temporary window
absence. If the Worker disconnects and its connection lease lapses, the next
maintenance sweep can mark the outcome unknown and notify the sender.
An older delivery may be unconfirmed
in this list when its input was permitted but the list finds no receipt. The
body preview is limited to its first 240 bytes and is omitted once the body
expires.

`azami message list --undelivered` looks across unfinished deliveries,
including older ones, and shows how many matching recipients follow the first
20. It lists recipients with a recorded delivery or notice.
`azami message list --json` includes the same stages, delivery timestamps
in Unix milliseconds, and reasons when available. Use `--team TEAM` to choose
the acting seat when several Teams match.

Use an explicit Team name or ID to contact another Team's coordinator.
The receipt reports the recorded count and each
recipient's notice state. Include a reply address in the body if needed.

If a write's outcome is uncertain, run the supplied lookup command with the
original source Team and Command ID. A lookup reports the recorded or pending
outcome without resubmitting the body. From a POSIX shell, redirect standard
input from `/dev/null`. In PowerShell, use an empty pipeline.

```sh
azami message write --team=TEAM -c COMMAND </dev/null
```

```powershell
@() | azami message write --team=TEAM -c COMMAND
```

After a recorded send, terminal output shows an eight-digit lookup when
available. Use it from the sending seat. When the send selected a Team,
the lookup includes that source Team. JSON keeps the full lookup command.
The lookup returns the full Command ID.
