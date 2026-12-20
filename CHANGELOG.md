# Changelog

> See the Git history for older details.

## Unreleased

- **Keep the Command ID visible when a write might have succeeded.** The first terminal error line includes the ID needed to check the result before resending.

- **Locate Member observation failures.** The CLI identifies whether the local Herdr read, Server preparation, or Server execution lacked the observation.
- **Identify slow Ledger writers.** The Server logs writer acquisitions and holds lasting at least one second on SQLite and PostgreSQL.
- **Locate native Delivery timeouts before input.** The Worker logs the last stage, admission timings, and remaining input permit for the affected Delivery.

### Theme

- **Upgrade the Server, Workers, and CLI together.** Start v0.0.3 on a fresh SQLite or PostgreSQL Ledger. The Server checks the baseline, migration checksums, and schema before accepting an existing Ledger and refuses pre-baseline Ledgers without changing them. Keep the prior database, build, and configuration together for access or rollback. See the [cutover guide](docs/operations/upgrade-v0-0-3.md).
- **Enroll with live approval codes over HTTPS.** Use [setup or the standalone registration commands](docs/getting-started.md#register-with-a-live-approval-code) for Operator access, Worker access, or both. Requests that include Operator access require a Server administrator. Enrolled Operators can approve Worker-only requests. Ordinary commands use credentials saved for the selected Server. Approval codes replace Worker pairing and static credentials. You no longer enter or save an Operator token by hand. If `AZAMI_TOKEN` is set, even to an empty value, Operator and enrollment commands reject it with `legacy_operator_token_configured`. Unset it in the new profile.
- **Explain when an older Server cannot run a command.** The CLI reports a typed incompatibility error such as `client_protocol_incompatible` when the Server lacks the required command support.
- **Explain why Delivery is waiting for Worker support.** When the Server defers Delivery because a Worker lacks a required capability, it records the reason.

### Progress

- **Deliver Tasks to an owned Codex pane.** On macOS and Linux, a verified, seated Codex conversation can receive its assigned Tasks automatically when idle. Tasks wait while you type, run a turn, or answer an approval. On Windows, list Tasks and submit Results manually.

- **Keep Member Message preparation working through observation refreshes.** When the Worker refreshes evidence for the same session, the CLI retries preparation within the original deadline. A different session still requires checking the seat.

- **Register a Worker on native Windows.** On Windows 11 x64, `azami worker join SERVER --code` registers a Worker with an approval code, keeps its credential in Windows Credential Manager, and resumes an interrupted registration. `azami worker start` runs the Worker in the foreground and keeps the same Node across restarts. See [ADR 0016](docs/adr/0016-native-windows-worker.md).

- **Seat an owned Codex Member on Windows.** A coordinator on Linux or macOS can seat a verified Codex conversation on Windows 11 x64. The Member lists assigned Tasks and submits Results manually. See [Manual Tasks in an owned Codex conversation](docs/architecture/agent-and-shell-integration.md#manual-tasks-in-an-owned-codex-conversation).

- **See Member seats first in `team show`.** The terminal view lists Member seats before Receipt history, so long-running Teams show who sits where without scrolling. JSON output is unchanged.
- **Get the right next step for an untrusted Worker config directory.** The systemd external-ancestor diagnostic tells you to ask an administrator when the unit is already registered, and to choose a trusted `XDG_CONFIG_HOME` before registering.

- **Install on Linux with mise.** The getting-started guide installs the published x86-64 Linux build through mise's GitHub backend with an explicit version. Homebrew remains the macOS channel. See [getting started](docs/getting-started.md).

- **Run workspace checks on native Windows.** The MSVC build runs shared CLI, RPC, and SQLite tests, including real child-process and path handling. See [native Windows verification](docs/development.md#verify-on-native-windows). Release distribution remains on Linux and macOS.

- **See which machine a Member is on.** Set a Worker display name and restart its existing registration. Authorized seat details in `team show` and `member show` show the name beside the Node ID.

- **Set up a machine interactively**: `azami setup` detects Claude Code, Codex, Herdr, and the Worker service, and shows one checklist with everything checked. It writes nothing until you confirm the review screen. Choose the display language on the first screen and save it to your user configuration. Use `--yes` for unattended setup of the local plan and `--agent` to limit setup to one provider. Each failed part reports what it tried, why it failed, and the command to retry it.
- **Review plugins separately during setup.** When a plugin is available, `azami setup` reviews the core components first and the plugins on a second screen. Cancelling on either screen changes nothing.
- **Stop setup when input closes.** `azami setup` stops with `setup_input_closed` (exit 2) if input ends or the terminal disconnects, and keeps the exit status of any earlier setup failure. At the Server URL or role prompt, press Ctrl+D on an empty line to cancel.
- **Continue from setup into registration**: Interactive setup offers registration for the roles that are not yet registered on the chosen Server and shows why a role cannot be registered.
- **Select the Herdr session during setup**: Setup and the Worker honor `HERDR_SESSION` and can use Herdr 0.9.5's named `main` session when the unnamed socket is unavailable.
- **Trust a private CA for one Server**: `azami server trust-export SERVER` writes the public CA certificate and the Server origin. `azami worker trust-import FILE` stores it with the same protection as credentials. Registration, recovery, and ordinary commands use it for that origin only.
- **See the Azami logo**: Interactive setup and the Herdr picker show the thistle mark in the brand colors, falling back to one line in narrow terminals and plain text without color support.
- **Install receipt hooks for one agent**: `azami hooks install --agent claude|codex` installs only the selected agent's hooks.

### Improvements

- **Move terminal-specific behavior into the Herdr plugin.** The plugin owns picker presentation and its skill. Azami verifies agents and authorizes seats and Delivery. See [ADR 0018](docs/adr/0018-keep-azami-independent-of-host-plugins.md).
- **Replay fewer Events when finding a seat.** When no Team is specified, the Ledger reads candidate Team histories for the current Node and target. See the [seat discovery checks](docs/experiments/storage/discovery-candidate-histories.md#follow-up-verification).

- **Confirm Codex ownership during Windows startup.** The Worker makes one bounded recheck when the initial foreground observation still shows only the verified shell.

- **Check pending Tasks before switching Claude Code conversations.** In a stock Claude Code pane, let Member commands finish before `/clear` or `/resume`. Pending input can miss the intended conversation or arrive if you return to the original one. After a switch, `member show` can still display the earlier seat. The display alone cannot confirm which conversation Claude Code has selected. A missing Receipt does not establish that input was never sent. See [the checks for each role and how to reconcile an uncertain Result](docs/seated-run-commands.md#switching-claude-code-conversations).
- **Restart a Worker when a child still holds its Receipt lock descriptor.** The old Worker releases its lock after cleaning up the Receipt socket, so a surviving child does not keep the replacement Worker from starting.
- **Identify overlong Worker receipt socket paths.** Claude Code-only setup and attempts to start, restart, or enable a managed Worker report `worker_receipt_socket_path_too_long` with the path and how to shorten it. `worker status` still shows the service state.
- **Retry after a Delivery input lease refusal**: `delivery_input_lease_active` is retry-safe and reports about how many seconds to wait before running the same command again.
- **Keep Task wait timeouts accurate**: `task wait` reports `task_wait_timeout` only when its own deadline ends, and keeps `client_deadline_exceeded` for earlier preparation or server deadlines.
- **Tell you when Task wait cannot save your place.** `task wait` prints one notice on stderr if it cannot save the Report position, and you can resume with the displayed `--after` cursor.

- **Confirm seat recovery with eight digits**: Rebind previews show a reference valid for five minutes. After a Server replacement, the same reference works once the Worker verifies the same session again.

- **Refresh the Worker PATH on reinstall**: Run `azami worker install` from the intended terminal to save PATH for the next Worker start. Run `azami worker restart` to apply it to a running Worker.
- **Use eight-digit Message and Task references**: From a verified seat, read a private Message or read, wait for, or report on a Task with a unique short ID. Native notices and Task Delivery instructions use short commands when the recipient Team and reference are unambiguous. Full IDs continue to work.
- **Keep native delivery notices short**: Messages arrive in Claude Code and Codex with their whole body, so the recipient can act without reading them from the Server first. Notices abbreviate long generated sender IDs in the notice. Message and Task notices use compact Delivery markers.
- **Keep Task Report reads working through Worker reconnection**: `task read` and `task wait` recover a temporarily missing session observation for the same authorized seat within the original deadline. Task creation, closure, cancellation, and Message submission refused before recording can be retried when the observation returns. A different session still requires checking the seat.
- **Keep the reason a Team command was waiting.** When preparation reaches its original deadline while waiting for the Worker to see your session, the command still reports that observation is unavailable and keeps `retry_safe: true` in JSON.

- **Rebind a Member to its new conversation**: `member rebind MEMBER [TARGET]` keeps the same Member, Role, and Tasks when its agent conversation changed in the same pane. Without a target it lists verified candidates.
- **Reconnect a seat after Claude restarts in the same pane**: `azami member reconnect` lets the new Claude Code conversation restore its own coordinator or Member seat without Operator credentials, on macOS and Linux.
- **Recover a coordinator seat as the owning Operator**: `member rebind --operator` restores a lost coordinator seat and carries pending private Message notices forward once.
- **Clean up verified skill backups**: `skills install` removes backups that exactly match a previously bundled revision and keeps edited, interrupted, or unknown ones.
- **Read the Herdr picker settings in your language**: The picker names the display language, shows the assigned `azami.open` key, explains how to set up Operator access, and still opens when the Herdr settings cannot be read.
- **Refresh bundled agent skills**: The coordinator and Member skills cover announcements, rebinding, coordinator recovery, managed restarts, and agent session cautions.
- **Restart managed Claude Code after exit**: A seated coordinator can start one fresh conversation in the same terminal and seat a new Member in the original Role after the Worker verifies it.
- **Recover Delivery after a brief observation gap**: Keep verified pane observations when a refresh reaches its deadline. A bound Message notice can wait for its destination observation to return within the original admission deadline.
- **Resume Delivery after a Worker retirement pause**: An offered Task or bound Message notice can be delivered after the same Worker generation resumes.

- **Announce to active coordinators**: `message write --all-coordinators` (or `--all`) records one Message for each eligible coordinator in one request. A seated sender excludes all their seats in the current pane and session. `--operator` reaches every eligible coordinator. Coordinators sharing the same window and conversation get one native notice, and their Messages remain readable in each Team. Look up the outcome with the first Command ID. Ask for replies in the body when needed.
- **Wait for every open Task**: `task wait --team TEAM` without Task IDs returns the next Report on any open Task of the Team, including Tasks created during the wait.
- **Fewer server requests for seated commands**: Team and pane lists, Task close and cancel, and Team rename and close use one connection and two requests. See the counts for [lists](docs/experiments/cli/seated-list-entry.md), [Task changes](docs/experiments/cli/seated-task-completion-entry.md), and [Team changes](docs/experiments/cli/seated-team-mutation-entry.md).
- **Name every selected pane awaiting its first turn**: When Team creation or `member add` stops because agent sessions are pending, it lists the affected panes before making any changes. Leave those panes untouched and ask a person to complete the first turn in each one.
- **Separate migration timeouts from required migrations**: `ledger_migration_timeout` reports a Ledger lock wait or an insufficient startup budget and suggests retrying with the same settings.
- **Require PostgreSQL 19**: The PostgreSQL backend supports PostgreSQL 19 only. See the [server guide](docs/operations/server.md).

- **Reduce database work for private Messages**: Seated `message read` and `message write` use the shared command entry and skip redundant credential and seat lookups.
- **Read Team-scoped views from one snapshot**: `team show`, `task list`, and `member show` reuse the Team history when you select a Team explicitly.

- **Recover Message sends during server replacement**: Retry before dispatch and use the original Command ID to confirm an uncertain send.

- **Keep long Task waits open**: Renew the report reader for the same seat and continue from its current position when the reader lifetime ends.
- **Read the matching Report directly from Task wait**: Waits for up to 16 Tasks wake on committed reports and return the selected body when available.

- **Deliver Message bursts sooner**: A Worker can hold three pending private Message notices while it finishes the current delivery.

- **Recover notices after a brief observation gap**: Retry a private Message notice when its seat observation disappears just after reservation. Other Deliveries keep using the same Worker connection when the retry is confirmed.

- **Identify private Message senders**: The notice shows the sending Team ID and Member ID before you open the Message.

- **Clarify private Message notices**: Copy one read command, reply by Message when needed, and find recorded Messages even if their notices expire.

- **Retry notices when the Worker is busy**: Private Message notices that overflow the Worker’s waiting slot can be offered again before their deadline.

- **Keep report pages on the selected Task**: Reject a page token from a different Task and show how to start again.
- **Explain invalid report page tokens**: Restart the same Task read with a command that keeps its Team and page size.
- **Show matching Progress once**: A Progress report that ends a Task wait appears once in the terminal.
- **Clarify Task wait resume**: Help explains that `--after` works with or without `--progress`.
- **Keep the Message page size when continuing**: The next-page command preserves the requested number of Messages.
- **Recover hook receipts without a runtime directory**: Receipt hooks can use the per-user socket when `XDG_RUNTIME_DIR` is unset, including for Claude Code sessions on macOS.
- **Message a teammate directly**: Seated Members can use `member list --team TEAM` to find recipient IDs and `message write member --member MEMBER_ID` to contact another seated Member on the same active Team.

- **Deliver to Claude Code alongside MCP and language servers**: On macOS the Worker selects one verified Claude socket even when other processes share its foreground group. Native deferral logs identify the Delivery, and Message write receipts show how to check notice status.

- **Create a Team from an enrolled pane**: Use the machine's saved Worker enrollment to seat the first Members without Operator credentials or a separate server address.
- **Clarify explicit Operator setup**: When the server address is missing, Team creation with `--operator` shows a command using the address saved for the Worker. Operator credentials are still required.
- **Shorten the first Task walkthrough**: Follow the [getting-started guide](docs/getting-started.md) to register a machine, seat two panes, and read the first Result.
- **Reuse the CLI built by nextest**: Check rendered English and Japanese help without a separate Cargo build.
- **Wait through a brief server replacement**: In-flight Team and Task commands wait for the server to return when it is safe to continue, using the same seat and Command ID where applicable. The outgoing Server finishes admitted commands before disconnecting Workers and keeps readiness probes responsive during the drain. The [isolated TLS run](docs/experiments/server/develop-server-swap-stage-one.md#drain-gaps-tls) passed all 67 operations. Deployment trust and a compatible fallback still need qualification.
- **Retry Member credentials during server replacement**: A temporary refusal before command dispatch restarts credential preparation for the same seat within the existing deadline. A pending Task wait also resumes when the Worker temporarily loses its observations.
- **Send private Messages across Teams**: Use `message write` to contact another Team’s coordinator and `message read` to retrieve the body from the authorized seat. A native notice can announce availability without including the body. An uncertain send can be looked up with its original Command ID.
- **Distinguish sending a Message from looking one up**: If `message write` combines a Command ID with a destination or body, the refusal confirms that nothing was sent and shows how to send or look up the Message.
- **Explain Team creation from an enrolled pane**: Team creation help and installed skills show how to start from an enrolled agent pane, seat the coordinator, and use private Messages across Teams.
- **Explain Team and Worker refusals**: Distinguish Ledger reads, unusable target seats, and Worker retirement stages. Ask the Operator to check readiness where the server runs, inside its container when applicable. Keep Task reconciliation outcomes unknown when the caller’s authority cannot be verified.

- **Name Teams**: Use `team create NAME` and select active Teams by name. The Team list and Herdr popup show names alongside IDs. Use a Team ID to rename, close, or abandon input. A resumed Task wait keeps the original Team ID.

- **Reduce database work for Team and Task commands**: Creating Tasks, writing or reading Reports, and checking Team status or your seat use fewer database exchanges. See the [first-attempt PostgreSQL counts](docs/experiments/storage/shared-command-entry-counts.md#results), including the first Result page of `task wait`. Elapsed time was not measured.
- **Keep pane activity current**: The Worker compares the full Herdr snapshot every five seconds, so working and idle changes appear without another pane event, including after Herdr restarts.
- **Explain Member seat verification failures**: Identify missing pane context, unavailable observation, changed bindings, and an expired preparation or unconfirmed response. Keep safe Report retries tied to the same Command ID and stdin, distinguish managed and manual Worker checks, and keep unknown or foreign seats opaque.
- **Explain why delivery is waiting**: Worker status shows the admission stage during confirmation and reports closed admission during shutdown. Task and Team status distinguish common deferrals, retain base recovery reasons for older clients, and suggest the next step. See the [Ledger rollback conditions](docs/operations/server.md#roll-back-detailed-delivery-deferrals).
- **Separate Task creation from Delivery**: `task create` keeps the recorded Task ID even when Delivery dispatch or retry reservation cannot be confirmed, with Team inspection guidance.
- **Explain local input failures**: Distinguish empty, unreadable, and invalid UTF-8 Report bodies and give specific guidance for malformed Node IDs while preserving error codes, exit statuses, and retry safety.
- **Confirm Worker recovery and hook removal**: Show the verified Worker enrollment and saved server origin, confirm the final state of a revoked registration, and report receipt hook removal, absence, or preservation per provider. JSON output remains compatible.

- **Open managed Worker delivery with any server URL form**: A managed Worker enrolled with a trailing slash in the server URL now opens delivery. Before, the service compared the same server address in two different forms, blocking delivery and intermittently failing seat checks.
- **Respect Codex skill settings**: Read linked Codex settings and skip disabled roles on default installs, including legacy copies, with warnings that identify the setting and line.
- **Avoid empty skill backups**: Fresh and repeated skill installs leave no empty backup entries, and status omits older empty directories.
- **Explain invalid Team and Task targets**: Follow-on Team creation points to the source Team's Formation, and Task commands show the required `task:` ID prefix.
- **Find your seat with a fixed number of database requests**: The number of stored Teams, including ended Teams, no longer adds a query per Team when looking up one matching seat. The [PostgreSQL counts and fixture conditions](https://github.com/Miraius-LLC/azami/blob/a8d65de7441d7e5b311069d276bb854dd8bd377b/CHANGELOG.md#unreleased) cover first attempts with and without `--team`.
- **Confirm setup changes**: Worker join and revoke report the Node and server, hooks install shows each settings file and always includes `warnings` and `settings` in its JSON result, and empty Worker credential input gets an actionable diagnostic.
- **Keep Task list continuation scoped to its seat**: Use the returned cursor with the same Team and Member seat. Invalid or old cursors prompt a fresh read. Breaking for JSON readers: `task list --json` returns `next_after` as a string cursor instead of a number.
- **Show open Tasks by default**: `task list` keeps Tasks with a submitted Result visible until they close. Use `--all` for closed and canceled Tasks and Delivery history, or remove `--after` to restart an empty continuation.
- **Breaking: use Team, Member, and Task commands**: Use `team create/show/list/close`, `member show/list/add/delete/move` and `task create/list/write/read/wait/close/cancel`, with `--team`, `--member`, `--task`, `--machine` and `--operator` as the only selectors and an omitted selector meaning yourself, except for irreversible targets. The former Run, report, inbox and current-Member commands and the Run and acting-Member flags are removed without aliases; hidden `ls` and plural aliases remain. Follow the [upgrade procedure](docs/operations/upgrade-v0-0-3.md).
- **Help grouped by object**: Short `-h` and detailed `--help` in English and Japanese, `azami help OBJECT`, `-v, --version`, a closing section for agents, and human setup behind `azami help setup`. A check fails when removed commands remain in docs, help or skills.
- **Explain the delivered Task workflow**: Each Task tells the Member how to check scope, report actual results or blockers, and ask the coordinator for help when reporting is unavailable.
- **List active Teams**: `team list` shows the same Operator's active Teams across machines and filters by machine ID.
- **Inspect Member work in Team status**: Show each Member's Task, latest report, cancellation and pane observation with receipt age. Use the displayed activity as evidence when investigating a stalled Task.
- **Use coordinator seats for Team operations**: Coordinators create, show and close Teams and fill several vacant Roles atomically with `member add`, without Operator credentials. New Role creation remains planned.
- **Infer and discover Member seats**: `member show` lists verified active seats; omitted selectors resolve only to one verified seat, pinned through execution and recovery.
- **Reserve Member selector names on the server**: Reject new Member IDs `self` and `coordinator` regardless of case. Historical seats and authorized retries of committed commands remain usable.
- **Notify Members of cancelled Tasks**: Cancelling a Task delivers a durable notice to the assigned Member directly to the verified agent session.
- **Diagnose missing Receipts**: Distinguish hook Receipt socket read failures from timeouts, oversized or invalid input, and reply failures in Worker diagnostics. The recovery guide explains how to close a Task with a Result after the Operator records unknown input.
- **Recover deferred Deliveries**: When evidence proves a deferred Delivery was never submitted, azami schedules a successor for the same Task and shows the recovery state in status.
- **Keep delivering for other Teams**: A Worker skips unreadable Team history when scanning for Tasks, cancellations, deferred Deliveries, and Message notices, so the other Teams on its machine can still receive work.
- **Clarify Delivery recovery**: When the current assignee has reported a Result and the input lease and grace period have expired, `task close` records the abandoned input and closes the Task together. Before the deadline, it tells the coordinator when to retry. Team status separates past deferrals from current recovery. Use `azami task list` for details and `recovery_details_in_task_list` in Team status JSON.
- **Explain why agent input is waiting**: Show when verifying the foreground macOS session or connecting to the agent timed out before sending. Resume safely after temporary session changes and check possible partial input before sending again. Existing `binding_changed` records remain blocked because they do not identify the failed observation.
- **Keep serving during brief ledger contention**: Retry temporary reader-lock and connection-pool failures within the confirmed lease. If renewal must stop, the server log gives the reason and what to do next.
- **Update the Worker and hooks by rerunning their installers**: `worker install` reports whether the build changed, stayed the same, could not be confirmed, or was left stopped. `hooks install` updates verified hooks and preserves local settings.
- **Unblock managed Worker replacement**: An unused Delivery reservation for a closed Task no longer blocks switching the Worker build.
- **Worker login services**: Manage a macOS LaunchAgent or Linux user service with verified Herdr selection, retained private logs, preserved installer PATH and Codex route repair guidance.
- **Explain unsafe Worker directory permissions.** When a service directory is writable by other users, Worker state is accessible to others, or a parent of the configuration directory is unsafe, Azami identifies the path and explains how to fix it (`service_directory_writable`, `service_directory_not_private`, or `service_configuration_ancestor_unsafe`).
- **Wait for Task reports**: Add bounded `task wait` with optional progress wake-up and resumable per-Task observation. Continue from the latest fully read page and retain idle backoff when no new reports arrive.
- **Preserve old agent skills**: Updates and uninstall keep whole directories in timestamped backups and protect edited or foreign skills.
- **Guide the first Team setup**: A delegated coordinator uses the configured Operator credential to start a named Team. If the credential is unavailable, the skill gives the Operator one complete command to run.
- **Read waiting Tasks in batches**: `task wait` reads up to eight Tasks per request and rechecks every Task within five seconds while idle. After a Task is rejected, the suggested command resumes the rest without repeating consumed Progress.
- **Explain Delivery outcomes and oversized input**: Distinguish recorded outcomes from input refusals, show where to inspect oversized Codex input, and point to Team records before any resend.
- **Identify recorded Team creation**: When printing the result fails, `team create` keeps the Team ID and shows how to read it instead of suggesting another create. Adding a Role explains when the server must be updated first.
- **Create a Team in the Herdr picker**: Open the popup from a vacant, enrolled window, review the proposed seats, then confirm creation. After confirmation, the picker offers the coordinator guide once to the opening pane and reports Herdr’s acceptance separately from Team creation. The Teams and Settings tabs stay read-only.
- **Protect Worker enrollment**: Show the previous Node and affected seats when available, and require confirmation or `--replace` before replacing an existing registration.
- **Identify development builds**: Use `0.0.3-dev` and show the build commit and source state in `azami --version` and at server and Worker startup.
- **Update major dependencies**: Build with ConnectRPC 0.10, Axum Server 0.9, Base64 0.23, and Nix 0.32, and regenerate the protocol bindings. Development checks use Syn 3.
- **Release safeguards**: Reject development tags and mismatched versions before publishing, allow opt-in numbered release candidates outside latest and Homebrew channels, resume only missing assets, and update the Homebrew tap with a GitHub App token. Candidate publication retries also work with macOS system Bash.

### Verification

- Migrate disposable PostgreSQL Ledgers before testing Worker replacement and Receipt recovery.
- Verify that withdrawing or replacing an owned Codex launch withholds pending Task reads and rolls back Results when withdrawal wins before commit. An already committed Result remains available through the original Command ID.
- Collect remaining PTY output when a test child exits and report the last observed stage when the managed Worker status test times out.

## 2026-12

These December 6–7 development entries describe the
[v0.0.1 baseline](docs/release/v0-0-1.md).

- **Reduce development build work**: Set `debug = 1` for the development profile. Keep the existing Rust cache policy in CI after comparing it with a shared key.

- **Update serde_json for security fixes**: Use serde_json 1.0.157 in builds from the locked dependencies.

- **Define the public plugin hook contract**: Register server-start callbacks using the `azami-plugin` crate.

- **Expose server metrics on loopback**: Scrape readiness and ledger reachability counters from the local health listener.

- **Reject credentials before writing ledger events**: Reject events containing recognized credentials and omit the submitted text from the error.

- **Reduce SQLite ledger replay overhead**: Decode selected columns by position to reduce the work of reading events before replay.

- **Publish release archives and checksums**: Download the Azami executable for x86-64 Linux or Apple silicon macOS and verify its SHA-256 checksum.

- **Validate ledger migrations before startup**: Inspect ledger metadata before writing, apply eligible migrations, and report when a migration needs explicit execution.

- **Freeze the v1 ledger payload**: Store a versioned event payload so the SQLite ledger can read existing lifecycle events as the domain types evolve.

- **Make SQLite command retries idempotent**: Return the original result for a matching command ID and report a conflict when the ID is reused for different work.

- **Check server readiness against the ledger**: Report ready after database initialization and verify ledger reachability on subsequent probes.

- **Keep the API port consistent in Compose**: Use the configured API port inside and outside the container.

- **Report stable CLI failures**: Return distinguishable failure codes and exit statuses for server startup, readiness, and migration.

- **Persist and replay Formation lifecycle events**: Store Run, Member, and Assignment lifecycle events in SQLite and rebuild state in ledger order.

- **Model Assignment handover**: Transfer an open Assignment explicitly and preserve its history as a seat changes hands.

- **Parse versioned Formation files**: Define roles, a coordinator, and assignment defaults in TOML with source diagnostics for invalid input.

- **Add the central server container**: Run the server in the reference Docker Compose deployment with PostgreSQL.

- **Assemble one Azami executable**: Use one command line for server startup, migration, and help.

- **Connect to SQLite and PostgreSQL**: Use one configured database per deployment, including a direct PostgreSQL connection for Supabase.

### 0.0.2 (2026-12-12)

#### Upgrading from v0.0.1

- The server no longer automatically reads `.azami/config.toml` from the
  working directory. Before upgrading a deployment that relied on that
  lookup, move the file to a protected location and select it with
  `--config` or `AZAMI_CONFIG`. Use the same configuration for startup,
  migration, and readiness checks so the server continues to use the
  intended listener and ledger. See [server configuration files](docs/operations/server.md#configuration-files).
- During server replacement, startup applies bounded additive Ledger
  migrations, such as new tables or nullable columns, within its migration
  budget. If the budget expires, the migration rolls back and the server
  stays unready. Schema changes that remove or rewrite existing data belong
  in a separate release. See [database and startup](docs/operations/server.md#database-and-startup).
- Stop the v0.0.1 server and back up the Ledger before starting v0.0.2.
  Once v0.0.2 writes events that v0.0.1 cannot read, switching binaries alone
  cannot roll back the upgrade. To return to v0.0.1, stop the v0.0.2 server
  and restore the pre-upgrade backup. See [upgrade and rollback instructions](docs/operations/server.md#upgrade-from-v001-to-v002).

- On Apple silicon macOS and x86-64 Linux, Homebrew now installs Azami
  from a public release archive and verifies its SHA-256. Installing or
  upgrading with Homebrew no longer requires a Rust toolchain. If your
  tap still uses SSH, follow the [Homebrew upgrade instructions](docs/getting-started.md#use-homebrew)
  to switch it to HTTPS.

#### Server operations

- The server now allows up to 2 seconds to drain in-flight requests during
  shutdown, down from 9 seconds. The
  [paired drain measurements](docs/experiments/server/server-replacement-drain.md#signal-to-replacement-readiness)
  on SQLite and PostgreSQL 19 predate the change that closes Worker
  Delivery subscriptions at the start of shutdown.
- Follow the [container deployment guide](docs/operations/server.md#deploy-a-container)
  to run the server on a Docker host with PostgreSQL 19 and direct TLS,
  and to stage, verify, and roll back a replacement. Both the Compose and
  standalone Docker instructions show how to check database hostname
  resolution from a container with the server's network settings. When
  the container publishes on a specific host address, start it only after
  that address is assigned, then confirm readiness after a host reboot.

#### Formation

- Inspect the Herdr panes reported by enrolled Workers
  with `azami run panes` before starting a Run. Use `azami run start`
  to seat Members from a Formation file, and `azami run seat` to change
  seats or swap two Roles in one operation. Refresh and confirm a stale
  seating plan. If the agent session is still pending, complete one turn
  in that pane, then refresh seating. To recover a recorded seating result,
  repeat the same Run, explicit `--command-id`, and selection. For commands
  recorded with intent tracking, the server checks the original selection
  before resolving current pane labels. A changed selection with the same
  ID is rejected.
- From a Worker-verified pane, the coordinator can give a Member work
  with `azami assign` and accept a result with `azami assign close`.
  Members in verified panes can read notices with `azami inbox` and
  submit reports with `azami report`. Use `azami assign reports` to read
  recorded reports for an Assignment you can access, with pagination
  and JSON output. Report bodies expire 30 days after their recorded Event
  time on both backends. The Ledger retains the Events and command results.
- Allow the Operator or current coordinator to cancel an open Assignment
  with a reason after unresolved Delivery input is resolved.
- Use SQLite or PostgreSQL 19 for the Formation Ledger. Both backends
  support Run, Assignment, Delivery, and report history.
- The server revalidates the Member's seat when the Run advances during
  credential issuance. For ordinary Assignment and Report updates, it
  applies only the newly committed Events, shortening the Ledger write
  lock on SQLite and PostgreSQL. See the
  [Member credential decision](docs/experiments/decisions/member-credential-seat-replay.md).
- Use `azami status --run` to see counts of seated Roles and open
  Assignments and the latest pending, deferred, and abandoned Delivery
  notices. Status JSON also includes Delivery counts. The notices explain
  why input is unresolved or deferred and include the Operator's
  explanation for an abandonment. JSON gives stable reason codes.
- For an unknown Claude Code Delivery outcome, status and inbox explain
  how to approve the original held Message once, check Receipts if the
  dialog may have expired, and recover the same Assignment without
  resending based on silence. See
  [Claude Code native Delivery approval](docs/architecture/agent-and-shell-integration.md#claude-code-native-delivery-approval).
- Native Assignment Delivery includes the Run, recipient Member, and
  Assignment IDs at the start of the prompt, along with a result Report
  command that reads its body from standard input. The header also gives
  the `azami inbox` command for that Run and Member. In the terminal, the
  inbox shows the Assignment's recorded allowed paths and acceptance
  conditions. See [the first Run guide](docs/getting-started.md#start-a-formation-run).
- `azami assign` rejects a new command ID that is blank or contains
  control characters, such as a line break, before saving the Assignment.
  If such an ID was stored earlier, the Worker defers that Delivery with
  a reason and continues with later Deliveries. See
  [undeliverable command IDs](openspec/changes/add-message-delivery/specs/message-delivery/spec.md#scenario-reject-an-assignment-command-id-that-cannot-be-delivered).
- Status and inbox show recorded Receipts within the caller's access.
  Receipt JSON includes the ledger Event ID, stage and source codes, and
  the observation and recording times when available. Receipts recorded
  after a Run ends carry an `after_run_end` flag.
- Workers obtain permission before sending input to the current pane
  session. An unresolved input attempt can block Assignment closure,
  handover, or Run end. Once the lease and grace period expire, the
  Operator can use `azami run abandon-input` with the Delivery ID and a
  reason to record the outcome as unknown. A rejection before the deadline
  can show the earliest time to abandon input. End the Run separately with
  `azami run end` once it meets the closure conditions.

#### Workers and agent hooks

- Workers automatically reconnect and resume their Delivery subscriptions
  after server replacement. The server now closes Delivery subscriptions
  cleanly at the start of shutdown so earlier compatible Workers can
  reconnect without upgrading at the same time.
  See [server replacement](docs/operations/server.md#replace-the-server).
- Worker logs record connection loss, selected reconnect attempts, and
  the elapsed time until the Delivery subscription reopens. See
  [Worker connection diagnostics](docs/operations/server.md#read-worker-logs).
- When the Worker reconnects after server replacement and verifies the
  same destination, the server reoffers eligible Deliveries whose input
  was never admitted. The Operator can leave the original Assignment in
  place. An open subscription rescans for late commits and changed
  reservations. An uncertain input attempt still requires reconciliation.
  See [Delivery recovery](openspec/changes/add-message-delivery/specs/message-delivery/spec.md#scenario-recover-an-offer-after-replacing-the-server).
- The Worker durably saves validated hook Receipts before acknowledging them.
  After a Worker or server restart, it resends a saved Receipt with the
  original Delivery ID and Receipt command ID. The replay leaves the agent's
  input untouched. See [Receipt recovery](openspec/changes/establish-formation-run-lifecycle/specs/formation-run-lifecycle/spec.md#scenario-recover-a-locally-accepted-hook-receipt-after-a-worker-restart).
- Pair a Worker with a server using a one-time input through
  `azami worker pairing` and `azami worker join`. Operators can revoke
  a Worker with `azami worker revoke`. An enrolled Worker reconnects to
  the server and resumes reporting pane observations when Herdr returns.
- Worker startup and Member commands use the server address saved by
  `azami worker join` when no server address is configured. An explicit
  address takes precedence and uses only the Worker credential enrolled
  for that server. If enrollment saved the credential but could not
  save the origin, run `azami worker recover SERVER` to verify the
  saved credential and restore the origin for that server.
- An enrolled Worker can deliver to an eligible Codex session queue
  through Herdr. On Linux and macOS it can also use a Claude Code session socket.
  The Worker defers delivery when it has no eligible route. A completed
  transport write leaves the outcome unconfirmed until matching hook
  evidence is recorded for the verified native session.
- The Worker defers a Codex queue Delivery whose final message would
  exceed 128 KiB before admitting input, instead of reporting a route
  failure. Status and inbox suggest a shorter body or reading the
  original Assignment with `azami inbox`. Claude Code session sockets are
  not affected. See [oversized Codex queue payloads](openspec/changes/add-message-delivery/specs/message-delivery/spec.md#scenario-defer-an-oversized-codex-queue-payload-before-input-admission).
- On macOS, the Worker can deliver to a verified Claude Code session
  when its foreground also includes an Apple-signed `caffeinate` child.
  See [macOS process verification](docs/experiments/decisions/macos-claude-process-identity.md#executable-path).
- After Claude Code restarts in the same pane, the Worker checks the
  session against Claude Code's own process registration before input on
  Linux and macOS. If the seated session no longer matches or cannot be
  confirmed, the Worker defers the Delivery with a reason instead of
  sending input that Claude Code would drop. Registrations written with a
  group-writable mode are accepted inside a private sessions directory.
  See [reused panes](openspec/changes/add-message-delivery/specs/message-delivery/spec.md#scenario-check-the-live-claude-code-identity-in-a-reused-pane).
- When the Worker cannot observe the destination before input admission,
  Delivery notices report `observation_unavailable` and direct you to
  check the Worker and target pane. See
  [unavailable observation](openspec/changes/add-message-delivery/specs/message-delivery/spec.md#scenario-report-unavailable-observation-before-input-admission).
- Inspect the Worker's structured `native_delivery_deferred` log for the
  stage and reason when a native Delivery route is deferred. See
  [Delivery failure codes and recovery](docs/conventions/cli.md#failure-codes-and-recovery).
- Use `azami install hooks` to add delivery receipt hooks to Claude Code
  and Codex while preserving existing hooks. If Claude Code was configured
  and the Codex update fails, the command reports which change took effect.
  Prompt submission continues if a receipt hook fails or times out.
- Use `azami uninstall hooks` to remove Azami delivery receipt hooks from
  Claude Code and Codex while preserving other hooks and settings.
- Hook installation marks Azami's handlers so later install and
  uninstall operations preserve unrelated hooks. Homebrew installs can
  use the stable launcher so Receipts continue across upgrades. Install
  and uninstall verify legacy hook ownership against the executable
  before changing those entries and warn when an unverified hook is
  preserved. See [Delivery receipt hooks](docs/architecture/agent-and-shell-integration.md#delivery-receipt-hooks).
- The installed Codex hook sends Receipts to the Worker socket selected
  at installation, even if the Codex App Server lacks the Worker's
  `XDG_RUNTIME_DIR`. Reinstall and review the hook after moving the
  socket. See [Codex hook setup and diagnostics](docs/architecture/agent-and-shell-integration.md#delivery-receipt-hooks).
- On Unix, the Worker and agent hooks use
  `$XDG_RUNTIME_DIR/azami-hooks/receipt.sock` when the runtime directory is
  absolute, or `/tmp/azami-<UID>-hooks/receipt.sock` otherwise. If the path
  exceeds the Unix socket limit, Worker startup and `azami install hooks`
  report it and suggest a shorter runtime directory or the default.
  Installation checks the path before changing hook settings.
- During a rolling ledger upgrade, the Worker stays connected when an older
  reader prevents a Delivery event from being recorded. The Worker logs the
  refusal and continues handling later deliveries and receipts.

#### CLI and configuration

- Display help and version information without starting the asynchronous
  runtime. Short-lived commands such as `azami config explain` and
  `azami status` start fewer background threads.
- Choose English or Japanese for CLI help and human-readable diagnostics.
  Use `--json` to read supported results and structured errors, including
  an error code, retry guidance, and a suggested next step.
- Run `azami config explain` to see effective settings and their sources
  without contacting the server. Set the server address and display
  language in a versioned user configuration file. The explanation can
  show the credential source and omits token values, storage paths, and
  credential identifiers. It does not report the provider socket used by
  a Worker or Member command. Follow [the Herdr endpoint lookup](docs/configuration.md#share-the-local-herdr-endpoint)
  to trace that socket.
- Configuration and client transport use the same origin rules. Use an
  HTTPS origin or an HTTP origin with a loopback IP literal.
- The release guidance points to the CLI for Run setup and seating
  while the Herdr Formation picker is unavailable. See
  [starting a Formation Run](docs/getting-started.md#start-a-formation-run).
- Formation help shows Member status with `--as-member`, Assignment
  summaries and repeatable acceptance conditions, report lookup, and
  command ID examples for recovering uncertain results.
- Protocol incompatibility diagnostics direct you to compare versions
  and update through the original installation channel. See
  [installation and updates](docs/conventions/cli.md#installation-and-updates).

#### Distribution

- The release workflow publishes GitHub artifact attestations for the
  public Linux and macOS archives. Use `gh attestation verify` to verify an
  archive's build provenance against the release workflow and tag. See
  [release asset verification](docs/release.md#release-assets).

#### Fixes

- Linux and macOS release archives now include third-party license texts
  and notices that were missing from the v0.0.1 archives.
- During server replacement, an eligible `azami report` retry preserves the
  original command ID and report intent. The result can be recovered even
  if the first response was lost. Member preparation, submission, and
  recovery share one client deadline, 30 seconds by default. If the
  diagnostic supplies a manual retry command, pass the original Report
  body on standard input. See [Report recovery](docs/conventions/cli.md#report-recovery)
  and [client deadlines](docs/configuration.md#set-the-client-unary-deadline).
- After an uncertain Run write or a Run command ID conflict, the CLI
  directs you to `azami status --run` before you try another write.
  Formation commands explain how to configure a missing server address,
  and seating diagnostics refer to the seated Member when a Role changes
  hands.
- Member commands identify timeouts while checking the local Herdr
  session, including when checking it again before issuing a Member
  credential. Server calls keep their own deadline and diagnostics.
- Worker enrollment, pairing, and revocation consistently reject
  unsupported server addresses before reading credentials. Worker
  enrollment and startup report invalid connection timing before obtaining
  credentials.
- When the Herdr pane state keeps changing during a snapshot, the Worker
  bounds its refresh attempts and waits before subscribing again.
- Readiness checks distinguish a server that is still starting
  (`readiness_starting`, exit status 16) from a failed probe
  (`readiness_check_failed`, exit status 4). The server library preserves
  typed probe failures for health client setup, transport, and unexpected
  HTTP status. The CLI logs the cause and uses the same error code and retry
  guidance for failed probes. Readiness also requires a current Ledger
  reader lease.
- Server startup and explicit migration report Ledger connection failures
  as `ledger_unavailable` with a typed cause and retry guidance. The
  diagnostic keeps the database URL and credentials private. Migration
  failures use specific codes and recovery steps, and suggested commands
  preserve the deployment file selected by `--config` or `AZAMI_CONFIG`
  and instruct users to restore any original `AZAMI_DATABASE_URL`
  override without printing its value. See
  [failure codes and recovery](docs/conventions/cli.md#failure-codes-and-recovery).
- Startup and explicit migration reject a restored SQLite or PostgreSQL
  Ledger whose Event table is missing despite an applied migration. Use
  a complete backup to recover from `ledger_schema_incomplete`. See
  [restored Ledger validation](openspec/changes/define-central-server-deployment/specs/central-server-deployment/spec.md#scenario-a-restored-ledger-lacks-the-event-table).
- SQLite ledger command conflicts and migration rejections finish rolling
  back before returning the error, releasing the write lock for the next
  operation.

#### Documentation and development

- The [README](README.md#one-formation-across-many-machines) shows how
  Workers on several machines join one Formation through a shared Ledger
  and links the live cross-machine Run and server replacement evidence.
  Contributors can regenerate the figures with
  [`cargo xtask figures`](docs/development.md#regenerate-figures).
- The [agent setup guide](docs/getting-started.md#enroll-and-start-a-worker)
  describes Claude Code inbound choices and links the
  [`crossSessionInbound` policy and Receipt checks](docs/architecture/agent-and-shell-integration.md#claude-code-native-delivery-approval).
- Public documentation uses [Azami as the product name](docs/conventions/naming.md),
  with lowercase spelling for commands, crate names, and paths.
- The repository checks skip generated protocol bindings when checking
  filenames. The [tooling configuration](.config/develop-tools.json) pins
  develop-tools 0.6.32.
- The [PostgreSQL test workflow](docs/development.md#continuous-integration)
  requires explicit opt-in for disposable test databases and validates the
  targets before running PostgreSQL tests.
- The [experiment contract](docs/experiments/README.md#experiment-contract)
  covers performance and latency trials, including related prototypes,
  investigations, and diagnoses. Preregister the trial and its criteria
  before measuring. Record the outcome and evidence, including unsuccessful
  attempts and baseline-only observations, and ship each decision with its
  matching [generated index entry](docs/experiments/improvements/README.md).

#### Known limitations

- Codex native delivery passes the Message body and correlation token
  in process arguments. Other OS users on the same host may see both
  with `ps`. Do not use this route on hosts shared with other OS users.

#### Commits

- **📝 Index both SQLite startup diagnosis trials (2026-12-12)**: `530a77aa34e74a27545bccddebc6f23166dae0d6`
- **📝 Record the SQLite startup deadline diagnosis (2026-12-12)**: `448ac850be3feb3208bb3ce37ca19c02c714844c`
- **🐛 Return SQLite startup timeouts without waiting for cleanup (2026-12-12)**: `00043be9c247d47724959cc83f9550d32ae9b4c5`
- **📝 Clarify release annotation and preview details (2026-12-12)**: `8fde61f163d1a9f7ac16681195f6925d0811444e`
- **📝 Document the configured release notes workflow (2026-12-12)**: `02f0cb85d0fbeb0b679456f12809b4bdf803b6ef`
- **📝 Index the Homebrew archive rehearsal timing baseline (2026-12-12)**: `c89c111c5011a2b421fc2b3a352dbe13eef40527`
- **📝 Record the archive rehearsal and clarify public release gates (2026-12-12)**: `d750b1ac2585360749f3a6d872d47eb7f0852dac`
- **📝 Clarify public release verification and contributor guidance (2026-12-12)**: `29897f6c09fe34cde5a85d82b3a0adb5b5ddd493`
- **📝 Record the v0.0.1 third-party notices asset (2026-12-12)**: `9c8cc075c3316543529c2789ce1689f714b282be`
- **📝 Clarify trial revisit conditions and metadata (2026-12-12)**: `ba197f7b8261fc3458ba8743451614f4f2d337bf`
- **📝 Index individual performance trials in shared records (2026-12-12)**: `ed9790ea18cd0105233d649e61254377b2dce843`
- **📝 Align trial targets and conclusions with measured evidence (2026-12-12)**: `4866bcc8805dce5665e67bfc30bc5691166eeea1`
- **📝 Complete the cross-machine Delivery decision records (2026-12-12)**: `1548089c97501ea774640ff23e5fa1b00573747a`
- **📝 Backfill Formation and Herdr latency trial evidence (2026-12-12)**: `265fba34517e8d00d5c11665b509aec1c8d68d78`
- **📝 Qualify trial conditions and pin historical source references (2026-12-12)**: `b3bb6562212139307b93a3247112d552458ec15e`
- **📝 Backfill the two Storage decision records (2026-12-12)**: `a1940a22281f7e8cdee340d1fe977d97acad1835`
- **📝 Backfill check, distribution, and storage trial records (2026-12-12)**: `3c239733fcdf0cbaddb35892cba553956f90a384`
- **📝 Verify CLI trial summaries against the recorded evidence (2026-12-12)**: `f7a01e6d928018664196837251d2590ba2334207`
- **📝 Complete CLI performance decisions and trial metadata (2026-12-12)**: `bdc419e4969ffb2253aa7477c75b5ffbdb95754b`
- **📝 Backfill CLI, client, and configuration trial records (2026-12-12)**: `1c10c5d7151d3134ac79f1b721c0bb8532464f56`
- **📝 Complete Server and Worker trial evidence (2026-12-12)**: `de0be555196b49173b13781ba80ebf52d22027b3`
- **📝 Index Worker deadline test timings and clarify migration (2026-12-12)**: `a678227c9fa8f34349b3c0ee0108ac33ce4afef7`
- **📝 Address the performance trial index review (2026-12-12)**: `56dddd2177ab58ffda0ca541b68a8e5ea27ca82b`
- **📝 Preserve five performance decisions in the new index (2026-12-12)**: `2a738ec1f695bd280513ae1ae0d39b05d2623b5f`
- **📝 Adopt the performance trial recording rules (2026-12-12)**: `ec5a574cc9836f564d7d0744287fb671bc2c702f`
- **✅ Keep decision index tests after the implementation (2026-12-12)**: `194fc8ee51df353d695854023c0836894bf8454d`
- **📝 Organize experiment records by workspace topic (2026-12-12)**: `a9947166b72d70d91047f681b5a7d3c5e2d22c31`
- **📝 Clarify release test totals and specification archive order (2026-12-12)**: `a1872a15e09a01ca80a2af6cd38277267b4be28e`
- **📝 Clarify published evidence and verification scope (2026-12-12)**: `a523540abb302d7f5643a2c9123228c28e1dc33e`
- **📝 Preserve release decisions and verification limits (2026-12-12)**: `7c84d25609b63f90bdfcefaf3b3c6ee8b357977d`
- **📝 Align experiment guidance with the index update policy (2026-12-12)**: `78dc85ae4192dc901780a33cbe1a977bd0dacea3`
- **📝 Clarify decision outcomes and evidence requirements (2026-12-12)**: `70bfb4292f14eba9d5357dbb3e19b36228919c17`
- **📝 Preserve experiment evidence and release decisions (2026-12-12)**: `6edc97594ec85507e8639ac13f97692685eaaf2c`
- **📝 Distinguish historical changelog markers from public cleanup (2026-12-12)**: `707fbd7e8b597d7a810ed0ef218fef61aa71cba8`
- **📝 Preserve review evidence and clarify changelog history (2026-12-12)**: `b33a541780c4e4de55fa8a8ba86bc24bfec27eed`
- **📝 Prepare design and experiment records for public readers (2026-12-12)**: `7d7db7b4b5aa7131fdc15dd930de90dfbef1c911`
- **📝 Record the Homebrew archive upgrade and cover older publishes (2026-12-12)**: `226a3dfafc954128459c3ed600435632bb078598`
- **📝 Point to the additive migration acceptance contract (2026-12-12)**: `007efbdbe444409c957006853098ae6814d0659f`
- **📝 Clarify public release documentation (2026-12-12)**: `a879cdcf3492354f29df7b134eae096dc4078336`
- **🔧 Declare the Homebrew release OpenSpec schema (2026-12-12)**: `1a618f94558d155168937e3b00a84faf15df94d1`
- **📝 Specify and verify the public Homebrew release contract (2026-12-12)**: `1026796955d5b1e9b7414d39af40104aa01e2e4f`
- **✅ Verify archive formula publication and release guards (2026-12-12)**: `489d6055ce92db03b3b79207951fd2396156740f`
- **📦 Publish the Homebrew formula from public release archives (2026-12-12)**: `22bd969fb47e8c298ab9d2ae4009ff2ce93b5480`
- **📝 Point readers to the Formation design contracts (2026-12-12)**: `95e6c2551ec9894929bf9501289d3750c7ebff13`
- **🐛 Bundle third-party notices and document PostgreSQL TLS (2026-12-12)**: `bfbc7d38a43a10f951f1d47b84899f427ab0aa8f`
- **✅ Verify cancellation access and document ended runs (2026-12-12)**: `139f8cbb8f8038334e945af175b2e6ddcc44b4ea`
- **📝 Record live Report retry across server replacement (2026-12-12)**: `b9c24f2bea1b4a8a7a2de31012b59e607336802a`
- **🐛 Keep the inbox cursor on assignment cancellation notices (2026-12-12)**: `19da985998640fb6933131e9c5ff14070bd01897`
- **📝 Prepare the first-time experience for the public release (2026-12-12)**: `74d132b79fb25d292c7b54d301637dc3175f09a0`
- **🐛 Show assignment cancellations in inbox and status (2026-12-12)**: `e2e47e2bf994aa150111f665728e8837346ce822`
- **📝 Document how release previews become final notes (2026-12-12)**: `3541a4374dcc80c28487fa309a66ca932908ff10`
- **📝 Preview the Azami v0.0.3 release (2026-12-12)**: `58f64b5562761b86b6ffff4c0a85723dc8637c07`
- **📝 Clarify release measurements and verification links (2026-12-12)**: `fd7d028a9360816c8b781955c530446bda69e738`
- **📝 Focus v0.0.2 release notes on user changes (2026-12-12)**: `1cdf215716be3cb556ecfd490edcfb83624786d5`
- **🔒 Abbreviate home paths in repository inspection diagnostics (2026-12-12)**: `19c0920e79a8efebf7db26cbbc6eae1871f9984d`
- **✅ Match the Japanese assignment help in smoke tests (2026-12-12)**: `0e56cc7222b8cc21ef36b4756ec62759f2bb8da5`
- **🐛 Allow reasoned cancellation of open assignments (2026-12-12)**: `db857383a65268fd484d93361207e6ec46ebd19d`
- **🔒 Attest release archives and shorten configuration diagnostics (2026-12-12)**: `b9379608118a44584527f843f5f9982d13a9046e`
- **📝 Specify the rollback rehearsal and separate image approval (2026-12-12)**: `6ae280d683d3e6098d9efd366dbd2155cd1e21ba`
- **📝 Add the public repository cutover gates to the release runbook (2026-12-12)**: `870c31e8600c4b817115a7a858437607411b1c09`
- **📝 Record the v0.0.2 container image publication runbook (2026-12-12)**: `1978efbcbb997283279e4ca9dc8947ad89d2dc66`
- **📝 Point release records at the rewritten develop commits (2026-12-12)**: `0641d26f1ec5d4a625966bb490193942a4b36245`
- **📝 Close the Homebrew Receipt and latency release goals (2026-12-12)**: `5789a8e2bcf13de08d82d791b4a4e3f4232e2e08`
- **Record verification of the retained server artifacts (2026-12-12)**: `6d859b5af4583ff0428f617a667b90a36753cdfe`
- **Record the reported server build digests (2026-12-12)**: `e4ac02ea3549fc5b0a163c16b8d6a4e8b79cf6d5`
- **Record measured Formation roles from retained evidence (2026-12-12)**: `763ba6a5009e996610b01bb89fa122a50fc9655e`
- **Clarify baseline variation and fixture verification limits (2026-12-12)**: `e10f803d85347206d54b0c97bba2ffdb5081099d`
- **Link the receipt timing note to its source (2026-12-12)**: `b72b7d4ab9efa7a0c9e56f1bdba5375b10f07f68`
- **Trace Codex receipt latency through the delivery path (2026-12-12)**: `f1eba70ae0f1c5d0c167e0c217ad7044eae51aa5`
- **Record cross-machine delivery timings and limits (2026-12-12)**: `b6229fcf558dc8b4ea0efc53805926f0d97dc110`
- **Record the cross-machine delivery measurement plan (2026-12-12)**: `4ee7e297af3eb1d3ac1a77bd970f7cf643a86121`
- **✅ Make Claude registry fixtures independent of umask (2026-12-12)**: `0b158c7fc744d20a5a7ecc35a22ac73dca4d4901`
- **📝 Correct the sysinfo comparison for the final dependency graph (2026-12-12)**: `dc52840686f0f378655d79f16c01122f591eb71b`
- **🐛 Accept Claude registrations protected by private directories (2026-12-12)**: `2d03b6dff72675c5a12490f052fa9bbfde818cc0`
- **✅ Assert the typed Claude session mismatch outcome (2026-12-12)**: `7c88c9119128b373e968aa2a96a9e1713204a0ba`
- **🐛 Verify the live Claude session before native delivery (2026-12-12)**: `01a87e246bf3d0ab16b6c7f7f37a8821c5491542`
- **📝 Record live receipts after the Homebrew upgrade (2026-12-12)**: `65591242e05bb83438de7704514212144b5f196c`
- **📝 Close the release rehearsal and refocus the Homebrew checklist item (2026-12-12)**: `ca3164dd7a549e1b265bd3c34b8ecc2b0a6c03f5`
- **✅ Isolate Unix socket fixtures from long temporary paths (2026-12-12)**: `772a8a4bf4d8efa911bf7abffb3b7bbb8ff9e366`
- **📝 Record the Homebrew version upgrade rehearsal (2026-12-12)**: `856b53227f54477dd0d7df3dff6b55d875f1b694`
- **📝 Record the unpublished v0.0.2 release rehearsal (2026-12-12)**: `b20b007ff2aeea8d9afb34af209ec34def984bc5`
- **📝 Catch up v0.0.2 notes and track cross-machine latency (2026-12-12)**: `73093d8a407173088f250103692dc286d91252b9`
- **📝 Regenerate the decision index from release records (2026-12-12)**: `7ad1c9b9ffcc1e12d886ed1f38c0affda5b95748`
- **📝 Defer Worker and migration boundary refactors (2026-12-12)**: `92cda61cf2ab1f844957cf9293f07363da49836d`
- **📝 Defer changes to Member seat comparisons and identifiers (2026-12-12)**: `9b95f14f4ae1945b8e28f3e63d938aa79fea747f`
- **📝 Defer splitting the Member Report CLI fixture (2026-12-12)**: `5de6cb5283dda89850f9e5440248b835b1b0f3f5`
- **📝 Record the server principal naming decision (2026-12-12)**: `a0e8710c65177ad5da7e75b42e24238f55007ced`
- **📝 Record adoption of shared CLI quoting (2026-12-12)**: `5ee83c1c52d2e7645528d088683026546ff7efc0`
- **♻️ Distinguish read principal lookup from write authentication (2026-12-12)**: `ab35a47454a36fe0384a64d3e966e515c030aa98`
- **♻️ Remove unused CLI failure classifications (2026-12-12)**: `6cde56cfe4a4e7a28d56d4c843ccba7fd8f0f7a2`
- **♻️ Share shell quoting across CLI guidance and receipt hooks (2026-12-12)**: `551a23db8010e474b372b14dfb0e5480e9f060de`
- **📝 Refresh the release decision index and figure instructions (2026-12-12)**: `2a1275dc937226cf78eb47f6cb15454bce27d980`
- **🐛 Gate payload size deferrals on the stored event version (2026-12-12)**: `e400f48722e88e0feb0074d1cb3197af92a967d3`
- **🩹 Express the queue byte limit as an exclusive bound (2026-12-12)**: `2baf1e4c6bdf0f84c2f0da3f4fa9f3ee93e1d9fd`
- **🐛 Defer oversized Codex queue deliveries before input (2026-12-12)**: `64f30348153702454bd512802f70ffc0662b165a`
- **📝 Document waiting for the container bind address (2026-12-12)**: `d1457f72767aec1a15a7cfbf8b41d39b21b86fdf`
- **📝 Link the v0.0.1 upgrade and rollback procedure (2026-12-12)**: `bc6e965264ce05716eaf30e0fb49ad25a5228928`
- **📝 Document the Ledger rollback limit when upgrading from v0.0.1 (2026-12-12)**: `fde57d599999efafd913d1922ff573ff8aa3c9cc`
- **📝 Clarify the VM deployment topology (2026-12-12)**: `9b485f32512a81f76ffa8285922dedb1f0bb4d49`
- **📝 Refresh the Azami v0.0.2 release record (2026-12-12)**: `da4e2eaa87cd585083a2cfaacb2f713a2056349f`
- **📝 Consolidate the pending Run lifecycle specification (2026-12-12)**: `5bc0cbe51f4cbc4df481b653e27c33aed5c102a6`
- **💾 Freeze delivery outcomes in the v1 ledger codec (2026-12-12)**: `1bcdf53a06bf482ed189f573a061b1fde21698c9`
- **🐛 Close the server upgrade and recovery audit findings (2026-12-12)**: `55d8501e0594f625b6339d062a9b3ddd140af5f8`
- **📝 Explain how to trace Worker and Member provider sockets (2026-12-12)**: `99fb556e4ef72bc0a25161d06364daf80b2f8329`
- **🐛 Reject Assignment IDs that cannot be delivered (2026-12-12)**: `8a6459150d0f02e223db57a9933cf70cfd3fac28`
- **⚡ Reuse the fenced delivery projection for a new Bind (2026-12-12)**: `57e2e80de0114542cb9317ff48c2607d1094050e`
- **📝 Record transport inventory and deadline test timings (2026-12-12)**: `a633c440c1cd90fcef9454ae10ceedcb56ca6b76`
- **✅ Separate deadline diagnostics from locale rendering checks (2026-12-12)**: `b2564ceaa3ac88df128a072ac651941610a29010`
- **♻️ Move Worker and Server transport tests into module files (2026-12-12)**: `185d65660d5efa230cf017e20cb2a25c111f8b10`
- **🐛 Surface assignment conditions in the inbox and delivery header (2026-12-12)**: `672e39da6a76984de07c21ae0ff3a954324ee340`
- **📝 Record v0.0.2 release latency measurements (2026-12-12)**: `18f0b7017bb2e81670a7bf88c530e4ce21bd8d8d`
- **📝 Track only open v0.0.2 release goals in TODO (2026-12-12)**: `6f3a6b49ba8d9b43fe8d27ab79057aaabe1c56d1`
- **📝 Complete the v0.0.2 Unreleased notes (2026-12-12)**: `9a7abadd687d0c0917da9691d1355cc8973708db`
- **📝 Use Azami as the product name across public documents (2026-12-12)**: `5b1e5050bcc1626ab9211f3293f3fd0fe9690d27`
- **📝 Lead with multi-site Formation use (2026-12-12)**: `4e00159db560887cce9d5f70eeff190c44da8837`
- **📝 Show how one Formation spans many machines (2026-12-12)**: `ed9ade44b9eee6315ae436c966a237358ccb6bcf`
- **✨ Include Assignment context in native Delivery prompts (2026-12-12)**: `794c3d63dd89545b38b9934711b713570ec07a21`
- **📝 Clarify live Formation timing and permission observations (2026-12-12)**: `aad7c6a35ce4591ca5b0bbece14129a5e9e3cda6`
- **📝 Record a live Formation across server replacement (2026-12-12)**: `a75489964d6ea4a33dab1eeba32813d88c44da0e`
- **📝 Clarify Formation CLI help for Members (2026-12-12)**: `c644f7d160116446407e9496025a1f0cb5f0dd95`
- **📝 Document Homebrew upgrade timing boundaries (2026-12-12)**: `441dbc8a8e9e7d74c6a26009b5e72479d2fec0fd`
- **📝 Clarify Homebrew rehearsal timing and upgrade scope (2026-12-12)**: `82e2386124b0905f0c47e75f6f6f6521a4ffa28c`
- **📝 Record the v0.0.2 Homebrew upgrade rehearsal (2026-12-12)**: `b88da11e9faae64bf7101ccdd40dcc4d897fb873`
- **🐛 Preserve environment-selected deployment files in server guidance (2026-12-12)**: `834764774fa26827730fb3c905db936e279769af`
- **📝 Record the release decision and deferred recovery cohorts (2026-12-12)**: `e5036bf67d78172784171548b47b6fa6b7c2dcc0`
- **📝 Link recovery experiments to the reproducible probes (2026-12-12)**: `6f07086f912808a63a8c4aef4367039a6a9f1659`
- **📝 Record the Apple Silicon SQLite recovery cross-checks (2026-12-12)**: `e00e6e34e64c1d595ae7e442c126976869faabfe`
- **📝 Preregister v0.0.2 recovery cost measurements (2026-12-12)**: `19d4c63e5a4b1e0c99b8b3d7bec5b9aa1dc31185`
- **🐛 Import the hook result writer bound (2026-12-12)**: `3077127a63b7c8e21c7aa67b34bfc308fe05e596`
- **🐛 Render legacy receipt hook guidance through CLI results (2026-12-12)**: `4ec7a6df0afb1729ae32900e110065171a376485`
- **🐛 Verify executable ownership before migrating legacy receipt hooks (2026-12-12)**: `b4fe901432f06cc9f362698564fca48a211ac54a`
- **📝 Describe Claude Code inbound choices during setup (2026-12-12)**: `d2d7e017af75c26c30a3c88895b2bf38d55471ba`
- **🐛 Explain recovery after Claude Code approval expires (2026-12-12)**: `3f8a372b196da1e0816d5332a0faa8decf6b5f84`
- **🐛 Validate the Worker receipt socket before installing hooks (2026-12-12)**: `9233f6dc2a232755a5cc2ef3d073159ca91b4477`
- **📝 Clarify which Runs the VM reboot comparison covered (2026-12-12)**: `c5fe91f4548953e3614004f3326e0c8613eba950`
- **📝 Record VM reboot recovery in v0.0.2 verification (2026-12-12)**: `4e90d0f6a5b58baf9d02de896437e047599641af`
- **🐛 Log Worker connection outages and recovery (2026-12-12)**: `1631d9aa3b0e4750bf74800c0572d83f7e8b67be`
- **📝 Record live VM acceptance for v0.0.2 (2026-12-12)**: `5e929567fedc28b08249ecc53005b4f51c9c7848`
- **📝 Summarize the latest v0.0.2 changes (2026-12-12)**: `1a419803498ac0dd50d7b280d0e8893cea9a014a`
- **✅ Check pending Delivery JSON independently of field order (2026-12-12)**: `1bfe00ec60e36276d6233e8cab116ef74f86f613`
- **🐛 Guide approval of held Claude Code Deliveries (2026-12-12)**: `d59cd126f50feae7136600f9212533fcbe72384f`
- **⚡️ Bound Member credential replay to the new work events (2026-12-12)**: `9629f42136e7b549e4ee3b646ffe5cd9d1bcfc47`
- **🐛 Route installed Codex receipts to the configured Worker (2026-12-12)**: `cdd343fc2de1872e9c48922e0c488cd60db5efa1`
- **🐛 Recover Delivery reservations changed during a subscription (2026-12-12)**: `1090fca8665e194acd75c51936516b48e1ae27ca`
- **🐛 Report unavailable Worker observations before Delivery input (2026-12-12)**: `723129d001f053a49c960a1d55af0bf9ca1cf6fe`
- **🐛 Preserve unrelated receipt hooks and Homebrew launchers (2026-12-12)**: `55301a41e6d2c1c4044f2c56f858cf668c87380a`
- **🐛 Preserve actionable CLI failure guidance (2026-12-12)**: `043f4e9d619255d4248ddffe6204a0186823d768`
- **📝 Align the preflight decision status with the retained policy (2026-12-12)**: `2510961db8c5ad93facb9cdc856d83866ef04679`
- **📝 Record ledger version gates and PostgreSQL connection decisions (2026-12-12)**: `8ff5c042599d19fc8b1d98cac686a53f6c1cb61d`
- **♻️ Share the gated ledger event version inventory (2026-12-12)**: `85e6438c8b37ef43cbe2e83c8f78ebbef846b3ef`
- **🐛 Reject incomplete Formation ledger restores on both databases (2026-12-12)**: `93451729b9fb5c6fa2a55408fe1e5dfdab92a60f`
- **🐛 Keep Report recovery under one client deadline (2026-12-12)**: `7a1da718f614780abcda738f8d6629634ac9e6e7`
- **🐛 Recover late Delivery commits on open Worker subscriptions (2026-12-12)**: `17f301dad269625df94fc1737a9e4ff2d0dbd6e8`
- **🐛 Revalidate the Member seat when the Run advances (2026-12-12)**: `c3cc69ff0e90473fb34a281d084848f82f121cca`
- **📝 Align v0.0.2 release documentation with verified behavior (2026-12-12)**: `099f1489a30fb1bdb0d52b5dfaa962bcfccd6a51`
- **✅ Script terminal Report recovery faults in CLI smoke tests (2026-12-12)**: `a4c967641fa0355bdde3de6082f333e1c59d6746`
- **✅ Cover macOS auxiliary identity rejections (2026-12-12)**: `e3b1c5ce0c1f1ffdfe399e38ed7550d37f9d4ce9`
- **📝 Record macOS signature verification timing (2026-12-12)**: `6954f0d82cf951365c2fce65859ce11c0c57b7f2`
- **📝 Record macOS auxiliary process verification rules (2026-12-12)**: `ac1009a9756fbd11a1313bca3309ef9374b1dc6e`
- **🐛 Record signed auxiliary foreground decisions in Worker logs (2026-12-12)**: `a94c7aa2f1df84e4ecac5b1623ceb3ee3176d849`
- **🐛 Verify signed macOS helpers before selecting Claude delivery (2026-12-12)**: `8feae4e27e6afa99f5c1b4f6c5b0db1a404dde3a`
- **📝 Show database lookup commands for both container paths (2026-12-12)**: `29c42348ea194f674bf2d8de1632bbc14c4db4b0`
- **📝 Document database hostname resolution in containers (2026-12-12)**: `58a028b7477a25e18979841b38aa025b07185fe4`
- **✅ Simplify the PostgreSQL fixture URL fallback (2026-12-12)**: `d96fe0d41325ba6a641eb6b621f2540eb101c96c`
- **🐛 Classify redacted Ledger connection failures (2026-12-12)**: `8661e54a6a87b1fcb583a98731a8bca01f7f9dc5`
- **🙈 Ignore local environment, Finder, and quarantine files (2026-12-12)**: `2412c0110d78ea2e5117973c6ada4c4af5dc755c`
- **🐛 Recover Member reports across server replacement (2026-12-12)**: `3ab55103358a936aa2bf45eecb669b7a296e56b1`
- **✅ Isolate the PostgreSQL writer contention test by database (2026-12-12)**: `6ab1bd3ac0592ce8f7a14bbce4f9ef0addce2d70`
- **✅ Preserve acknowledgement and writer ordering test coverage (2026-12-12)**: `296bb8d98f44c136948c03c86665456c7e8f7ca9`
- **✅ Observe delivery pacing and isolate Member credential deadline tests (2026-12-12)**: `e0dbe443363cea35334e7523e2f7146d0a658f92`
- **✅ Synchronize hook and report recovery fixtures on observed events (2026-12-12)**: `d58453a614787b4bfc9262a9850999b18c231036`
- **✅ Prove writer contention before testing reader expiry (2026-12-12)**: `815edb39c5c15008031423515e7775cad0c52b8e`
- **🐛 Recheck transient macOS foreground mismatches before Delivery (2026-12-12)**: `f1206e158aabac3d357533fb27b54c765f900424`
- **📝 Clarify which server closes Delivery subscriptions (2026-12-12)**: `f4863625b770a3f3462b042b8b83e2fd35b7de66`
- **📝 Record late v0.0.2 changes in the changelog (2026-12-12)**: `b887fe3d73830a8824e94d579510c69f5ac51662`
- **📝 Record generated release workflow ShellCheck findings (2026-12-12)**: `2cb6a8da74a362848f0291ec666e518013c6f3ce`
- **📝 Illustrate server replacement in the v0.0.2 record (2026-12-12)**: `4a9841276003adbeead29e956fb8299f32075d0b`
- **✅ Isolate Worker replacement fixture command IDs (2026-12-12)**: `af9a683c4203d44d6349f49366a9653bbd2a4f78`
- **🐛 Reconnect Workers after Server replacement (2026-12-12)**: `c59a8b7577b5f1bade7555f6f895dcd9a5b3158b`
- **✅ Exclude the manual drain benchmark from PostgreSQL CI (2026-12-12)**: `a0440c4070748ef5ef49615800e36c047dacd560`
- **📝 Record drain timings and replacement recovery results (2026-12-12)**: `1266242b485f0f5a2cba5b41edccfe626600223d`
- **⚡ Reduce the server request drain to two seconds (2026-12-12)**: `e7f22de9b0dde2fdbd538e1939259cc2070e5c89`
- **✅ Keep paired drain measurements opt-in (2026-12-12)**: `201932ef5937bdbc3cbfbe29a5d1ffeab9c97a18`
- **✅ Measure graceful replacement with an open Worker stream (2026-12-12)**: `21f07ade140b78517eba8ce8908e898a524aa4d7`
- **📝 Preregister the server replacement drain experiment (2026-12-12)**: `935d740312f228a20c0dbc8a58933e3b8ab1c30e`
- **🐛 Keep native route rejection reasons extensible (2026-12-12)**: `97c5f27061ca79c03833ec34b7be00fc2b1d6a66`
- **🐛 Log native delivery rejection reasons in the Worker (2026-12-12)**: `aee26bc41fd750aefcbea3284e1aea8434afa08c`
- **🔧 Enable filename exclusions for generated protocol bindings (2026-12-12)**: `078d8345808f343d092cba2ece62202842cce9f6`
- **📝 Track Client enrollment with private-network pairing (2026-12-12)**: `b8ec40f7056b9de7f776f1d35b7a390b996b449d`
- **📝 Sequence container readiness and Ledger backups (2026-12-12)**: `449b1a775471bff27d0bfc233dd666d9676e9383`
- **📝 Clarify container TLS and replacement checks (2026-12-12)**: `0ce80b93bd992bb5c87d41072041b592958f58ab`
- **📝 Document staged server container deployments (2026-12-12)**: `ce65afaf0f245e20d843ef4f66c1defb2e1eb0b1`
- **📝 Assign display preferences to picker and localization tasks (2026-12-12)**: `ca947f90c84867314c8ab37cbf1626bd0b9ba764`
- **🐛 Distinguish measurement bars in both themes (2026-12-12)**: `4a9ce0d12e97f310932f4fa1af985fb3de19bec6`
- **📝 Link to the release acceptance results (2026-12-12)**: `b0bfee2781bb5bab747df41ba105d08af1207a9e`
- **✨ Support comparison and layout figures (2026-12-12)**: `b9bc3f7ecd6d29c5f0acbab6c983bce711cdde7e`
- **✨ Generate README figures with xtask (2026-12-12)**: `d7b352b50188da2504520ca3aeba6be3f00387f3`
- **📝 Show the server and Worker topology in the README (2026-12-12)**: `74474f42adac6ef5c045e75ca8225128fd92e2c8`
- **📝 Ask contributors to report test results by database (2026-12-12)**: `1f0300a62a3ecbf62b2a6e5f024681a216f73a99`
- **📝 Require testing ledger changes on both databases (2026-12-12)**: `6de302445e886adb7201da8f0ec0f54e96f801a2`
- **📝 Make release verification usable from the release record (2026-12-12)**: `d61b898dd600f7592efa446b3267aa82723420b4`
- **📝 Link the live deployment gates for v0.0.2 (2026-12-12)**: `b8cbfd02aff68bd167c1e597ec02e141d5554721`
- **📝 Preserve release features and list the live replacement check (2026-12-12)**: `590da5afd7c5456decb8558368f247b1beed04f3`
- **📝 Update the v0.0.2 release and upgrade guidance (2026-12-12)**: `bf8ba09a3ac186c4d5bb23a8c9d2c08e02b18e59`
- **📝 State replacement and migration release gates (2026-12-12)**: `86633a452ec55255e863bf9c1892235592dc51f5`
- **📝 Preserve recovery guidance and capacity references (2026-12-12)**: `7c881e59a0413c6c14e44f5d72fc190510eb97c9`
- **📝 Keep migration operation details in the server guide (2026-12-12)**: `303e683cfe4d83e9a14e788ed9d85d4ecb1ca12e`
- **📝 Consolidate v0.0.2 recovery and acceptance guidance (2026-12-12)**: `02deb72300a5d4f258c619ef67af584e91bd4225`
- **📝 Clarify pre-release Homebrew and replacement checks (2026-12-12)**: `02f7d4619ae5cf120e9d592024f21a507b33ca05`
- **📝 Organize the v0.0.2 release checklist (2026-12-12)**: `1a1e1cfc41041353c60cdde98d8d437fab1a2d33`
- **📝 Preserve planned update and hook removal behavior (2026-12-12)**: `735673febf430edbcf569cfd47ba96d79265bb67`
- **📝 Document server replacement and CLI recovery (2026-12-12)**: `4f986ddd3df6ac3b40d446d83547e67d94c0afba`
- **📝 Identify SQLite in both directions of TLS acceptance (2026-12-12)**: `50428ea84aa750b18e318194a9e6d0e99fb73748`
- **📝 Preserve the experiment record link and measurement conditions (2026-12-12)**: `e46e0755ebe001ee40c73d76096977adbe6e6bf2`
- **📝 Organize experiment records and preregistration (2026-12-12)**: `ead4af8fb434099406dac36dc4013d1c4f979a5c`
- **🐛 Recover hook receipts during Worker restarts (2026-12-12)**: `5eef2d1a8b8ec7a380ee01888452bd5a37486688`
- **🐛 Bound waits between recovered delivery offers (2026-12-12)**: `075ec457061398c5b206f9c00f618a2c8cc7daa3`
- **🐛 Recover unadmitted deliveries after server replacement (2026-12-12)**: `598a26489bec2eed9e829816553a47b62b6161af`
- **🐛 Classify migration timeouts by database driver (2026-12-12)**: `cbff752448f16121222da51c76da70459c0a9e13`
- **✅ Check short migration budgets on the isolated ledger (2026-12-12)**: `28860cc2af4e51883d11b0c86cd0977b83f13d39`
- **🐛 Refresh migration timeouts before each schema step (2026-12-12)**: `40d16ca024bc036aecdcc2b7bd6417a774545920`
- **📝 Separate startup migration timeout requirements (2026-12-12)**: `dcbc6eb2ddc6a4bb2cbdd24b7d7c357aa06dfb99`
- **🐛 Bound additive ledger migrations during server startup (2026-12-12)**: `f9fd4214afc51de5695e934bd3361c89289a1ed9`
- **📝 Record PostgreSQL 19 direct TLS acceptance (2026-12-12)**: `8529b249dc5a88daf8313dc27fbb61b4ca7b05e1`
- **🐛 Recover Formation reports during server replacement (2026-12-12)**: `987be410f064ed34f9078dff42e60bf48d7105a0`
- **✅ Keep the shutdown fixture input single-shot (2026-12-12)**: `f6edfb209c18cfc60dd3ca7abf335948013e2001`
- **🐛 Leave saved hook receipts for the replacement Worker on shutdown (2026-12-12)**: `9a37dfc5a3579cd94dd14c90ab100fb891e4f383`
- **✅ Keep receipt recovery tests lint clean (2026-12-12)**: `8efc29d28155369d7d9781f86a60fe7b6a49022c`
- **🐛 Preserve accepted hook receipts across Worker and server replacement (2026-12-12)**: `df4137350fb97a168c3093f67b2484365fd57749`
- **📝 Guide first-time users through a Formation Run (2026-12-12)**: `ed3c261e9945d644167e224a9c266d94c3fc5c84`
- **📝 Identify the recorded Claude Code TLS test revisions (2026-12-12)**: `b966b16b0eabebb6521218e66b335b303853b066`
- **📝 Centralize v0.0.2 acceptance status in the release record (2026-12-12)**: `8124c67dfba6c49a714ff4ae385f98e99d8bf86b`
- **📝 Reconcile v0.0.2 release scope with recorded evidence (2026-12-12)**: `8952504730926455b337e3c640c044884a84772e`
- **📝 Specify the readiness retry configuration (2026-12-12)**: `8e917458e4f314e2c75fb40cb3849bb326a11dc2`
- **📝 Align release architecture and specifications with implementation (2026-12-12)**: `57cf1e5f4db9a832a314c210776ff64866062d9b`
- **📝 Link CLI hook commands to the installation guide (2026-12-12)**: `2a5d53887f3de6fa4b970199f5daced37f517807`
- **📝 Align CLI and configuration docs with v0.0.2 (2026-12-12)**: `0ef600a044c797a5b935ee13e3f7bf2d8ada9c52`
- **📝 Improve navigation to release and hook documentation (2026-12-12)**: `7cb8dae212af1811c08bab6f3ee6a7df34259960`
- **📝 Document the supported server origin forms (2026-12-12)**: `4a2eda16cb273e037f9a34b4ecbfd8c470f83f04`
- **🐛 Serialize concurrent receipt hook settings updates (2026-12-12)**: `5c422f1e4b657ea03d9f7976bfdb34c50f69e25c`
- **✅ Keep the member origin rejection test at the transport boundary (2026-12-12)**: `b564598e65e685047d23c4f3c29e779b221c7dc8`
- **✅ Keep receipt test listeners reserved across server starts (2026-12-12)**: `6d66ed35c56b5bd8b37a774af5588e5cffb99335`
- **🐛 Share server origin validation between config and client (2026-12-12)**: `a6cd50bb605139abc2d7cb6e223256be9bb70383`
- **🐛 Recover a Worker origin after partial enrollment (2026-12-12)**: `877a11b3915ca82594ee784326ad7f7a64ed142b`
- **🐛 Bound Herdr observation refresh and resubscription (2026-12-12)**: `b934774682555cd0a28b128242263595edd00d08`
- **🐛 Follow up on receipt handling and report rendering (2026-12-12)**: `cc97b876933bf59115040e80b33cfcf979f6232d`
- **📝 Document PostgreSQL test selection across the workspace (2026-12-12)**: `15106d866122aab9406a65e6a368c6215a493916`
- **🐛 Unify startup diagnostics and verify PostgreSQL test selection (2026-12-12)**: `036423e2e7a51075c6e5146dffc25212c7f0c834`
- **🐛 Share the Worker provider socket and retry hook observation (2026-12-12)**: `fee673c29290aa40147b61f4cbd051f860563c87`
- **📝 Track CLI and lifecycle MCP work in MCP tools (2026-12-12)**: `ba82719ebfa63c78d1d46fe2d51b3532fd159a7a`
- **🐛 Expire report bodies without changing ledger history (2026-12-12)**: `2933679c223384893a438198b7c21c3a7ca8e5f6`
- **🐛 Escape control characters in report terminal output (2026-12-12)**: `31482c7cd5a3c3fc4e23f277227b91d468a9e0c2`
- **📝 Track shared client and Delivery MCP work together (2026-12-12)**: `7369fb4fb2478ad80fc3c7907916f9d82682d10b`
- **✨ Add uninstall for delivery receipt hooks (2026-12-12)**: `168091bda416896239a5521b34073685ce52871a`
- **🐛 Honor worker pairing and ledger reader deadlines (2026-12-12)**: `36910fd0665c96fd07b171014aebc471712c9a41`
- **📝 Clarify the scope of the Claude TLS results (2026-12-12)**: `f626ed4669262b8413855f3a65e3c10d7a74c557`
- **📝 Distinguish Claude TLS route candidate results (2026-12-12)**: `d35627f1b1819cb8a268f1d9de5b9ba054f08e38`
- **📝 Record Claude Code direct TLS acceptance (2026-12-12)**: `3bc87d73e12f9ca8ba30e432e923642b9af7c7f3`
- **📝 Include macOS in the Claude Code session socket guide (2026-12-12)**: `d732e469651953559dd71fbebd2c0ad5a4685acf`
- **🐛 Keep verified Claude input available across version updates (2026-12-12)**: `ff20316812e3cf089f3843f4eddf569988aa8308`
- **✨ Enable verified Claude Code native input on macOS (2026-12-12)**: `7d0125f3f0562b38bf8904ccf54124a18142498a`
- **✅ Preserve the macOS Claude socket verification fixture (2026-12-12)**: `c5a6360af9bb21dc4525e25c84ae0231f2171e3a`
- **📝 Move popup wiring and refresh to the Herdr picker (2026-12-12)**: `43bbe4440abb876b4f82214daa3dad56c0d59768`
- **✅ Isolate the PostgreSQL migration contract schema (2026-12-12)**: `04c697fa10a3b17aa12aa1bec04a17beebdcc1b1`
- **✅ Apply the PostgreSQL guard to every integration fixture (2026-12-12)**: `528d15e19a3ce90c9ebf245f7c1dbfbf7690e435`
- **♻️ Keep PostgreSQL dependencies out of xtask (2026-12-12)**: `27ac0eac180e35ca5425010ff4c2f2eea3f9f4c0`
- **🔒 Validate disposable PostgreSQL test targets (2026-12-12)**: `e0a39088919954dd0d5c50392dafd6e782d6098a`
- **🐛 Preserve retries of legacy SQLite report bodies (2026-12-12)**: `51eaacb0683c322f3f274b32998406a289e6c794`
- **✨ Retain report bodies on both ledger backends (2026-12-12)**: `a7868fb9b3503a2320ecb5c6ac761e440fbb8a65`
- **♻️ Reuse the SQLite ledger clock helper (2026-12-12)**: `774bd7292689707e5bcce04684b739c8bd30b4de`
- **🐛 Preserve Worker delivery fencing with PostgreSQL (2026-12-12)**: `a9556350bf7421dbee1482d3be7f43c593852a5c`
- **✅ Verify clean PostgreSQL report fixtures before running checks (2026-12-12)**: `3d1e66b84173568c3caaa2744f6994988f8ab2c4`
- **✅ Isolate PostgreSQL databases for report integration tests (2026-12-12)**: `f04a172ad2fe90ecb90b9c9cd935b87e6c8b9dc5`
- **✅ Select the PostgreSQL server library tests in CI (2026-12-12)**: `2727979e7b45a86c08d3e68068336e6d8e3dc845`
- **📝 Document PostgreSQL integration test selection (2026-12-12)**: `e0a3ec9a9263f0365772737a44a3b0de9a0240fb`
- **✅ Cover PostgreSQL ledger upgrades and CI integration targets (2026-12-12)**: `908c3f02c0e447918a49481b320f5557f780c6c0`
- **🐛 Finish ledger reader renewal before retirement (2026-12-12)**: `febceb56890a629cb2975654d282db774367fbac`
- **✅ Preserve file-backed SQLite registry coverage (2026-12-12)**: `eae0a5e7097897ac997e003e162fb7efcc9e9f36`
- **✨ Add PostgreSQL ledger reader leases (2026-12-12)**: `9510377373afea18e05d2503ff4f77c164acef1f`
- **📝 Record direct TLS Worker acceptance (2026-12-12)**: `43bc1d04352f83472aaa7e4a064c6ce8db1e0d13`
- **✨ Run Formation ledger commands on PostgreSQL (2026-12-12)**: `5aafc5f4e4a57d445c95a1bdcd08a69ea0e534f9`
- **♻️ Share ledger transaction boundaries across backends (2026-12-12)**: `b53f19a5feb59c1aa4f8938080e93f970c41e76a`
- **🗃️ Add the PostgreSQL Formation ledger schema (2026-12-12)**: `467b58c62fb68f79047eed2f78509f454d56937a`
- **🔧 Run PostgreSQL CI against version 19 (2026-12-12)**: `aa9461f4d3b890c0e6fa7baad3eabf4546d03022`
- **📝 Document two-machine Formation release acceptance (2026-12-12)**: `ae87695e6d8c861bbe932e7168ad8d77cdbd1939`
- **📝 Close the v0.0.2 Formation CLI verification tasks (2026-12-12)**: `35d443f1cdb8df79cc492e859cd3a83d4a30158c`
- **🐛 Preserve the server shutdown verification budget (2026-12-12)**: `d1a5fcb085a81bed06a133fa54c42162894fdf6f`
- **📝 Clarify published ports and image approval timing (2026-12-12)**: `266bd0b569043d80d8d083f5b39bdbfaf8b593eb`
- **🐛 Use the supported Protobuf handshake in image smoke tests (2026-12-12)**: `a9f5dabe1991ff704fa711deb00555efafdff612`
- **🔒 Require recorded approval before publishing server images (2026-12-12)**: `cffdd5c01c2337ffaf46d1240b4940e4747b74e4`
- **🚀 Prepare pinned server container deployments (2026-12-12)**: `8ed746dec9ff4370f808b43cc2c195d6a4a6cc75`
- **📝 Clarify App Server thread availability and version checks (2026-12-12)**: `ac451bbc33221dbb2fd7282bc0fc96f4dfd50472`
- **📝 Specify native Codex App Server delivery (2026-12-12)**: `6b0efaa621b9e39a1f11c2cbe33a0e951616e229`
- **📝 Move lifecycle and Integration measurements to follow-up (2026-12-12)**: `a8d8e38c70ff1edfb12b16e02253b24bd1fe8aa0`
- **📝 Limit pairing replacement tasks to the short-code follow-up (2026-12-12)**: `70d2d79004ac21c867715e56fce00d5de0fc37b3`
- **📝 Stage private CA trust before short-code pairing (2026-12-12)**: `d71a1771e4d357c3053aabfe9fd9b988f04ecb5f`
- **🐛 Report unconfirmed hook Receipts at Worker shutdown (2026-12-12)**: `107a9442cb21bce029abdb1853fed7735bc45ee8`
- **📝 Clarify recovery for conflicting hook Receipt evidence (2026-12-12)**: `1c52f7d044123a62fc5e59d8dffd54a997d37292`
- **📝 Design durable Worker hook Receipt replay (2026-12-12)**: `8a6a200e19e6a28edeb98b1cfd07210c091e4c15`
- **♻️ Share Worker retry delay calculation (2026-12-12)**: `cedc59c0c2909131cc2c6f12a158680ee383adb7`
- **📝 Move Worker and CLI measurements to follow-up (2026-12-12)**: `e6b0cf3e13423a22d994b3bafba1d436cf7b17a9`
- **🐛 Keep fenced Delivery reservations visible while pending (2026-12-12)**: `4cda41b7ef2077d5ad78f638bc95cb1da569345d`
- **📝 Record isolated Delivery recovery acceptance (2026-12-12)**: `0aa6a270bcd2d81bd2f490e1287e18dd208041ed`
- **🐛 Recover unadmitted Delivery offers on a new Worker connection (2026-12-12)**: `9f55067395f5b1ab2ad9eac7f95a6208d354e06e`
- **🐛 Classify ledger reader registration timeouts in the CLI (2026-12-12)**: `d54af649017f89ca2e1ec58f931ebc38f10ee768`
- **📝 Fix isolated acceptance setup and cleanup order (2026-12-12)**: `ac33584d0b185ad210211bd5791abb0ecfab0517`
- **📝 Record the isolated native delivery retest (2026-12-12)**: `5a54a3f863cb04a2b1e6072cb5ab9bfc72be7d01`
- **📝 Draft isolated provider setup for live acceptance (2026-12-12)**: `6241cc6dcf1cb38dcf0a12f5499ec2cd08ed6a39`
- **🔍 Explain how to retry ledger reader registration (2026-12-12)**: `cd0e3171a5aa233d85a730313e70b0c17b311d81`
- **🔍 Identify ledger reader registration timeouts (2026-12-12)**: `ec2b2ec4cabeb73ce6219c3c3a62c7b7b4c32172`
- **📝 Record single-host native delivery acceptance results (2026-12-12)**: `65133004e17cc2a0d4a3c3c0588d1d8377f10199`
- **📝 Move localization and Delivery benchmarks to follow-up (2026-12-12)**: `89ccacce9a8b52e67d56c9bc3c2ef89f30541480`
- **📝 Draft the v0.0.2 release record (2026-12-12)**: `e81bdb3388c48aac33f18ffecbfff6a19c6ed1f5`
- **📝 Refresh the v0.0.2 Unreleased notes (2026-12-12)**: `9ba3c5f2116c0b706bec60c2f4b1373273133c28`
- **🐛 Retry transient local hook accept failures (2026-12-12)**: `bfb9d35d020656ccccdd2b9d219bbf98ad1449f5`
- **🐛 Retain hook Receipts with native Worker delivery (2026-12-12)**: `a12f89750abf709ef8eaddcb224a97869ce30366`
- **📝 Separate current localization from deferred workflow wiring (2026-12-12)**: `2eb138a7cfe0d387c22ee8cca77e32ee4172104d`
- **📝 Record the decision to retain the Rustls transport (2026-12-12)**: `207bcd77fac25256f3dbd58c0bf1b69c922486d7`
- **📝 Clarify release checklist order and acceptance gates (2026-12-12)**: `79f1233d7f20bd9833089f44fceb7da1d5974efd`
- **📝 Focus TODO on remaining v0.0.2 release work (2026-12-12)**: `e2ee679bb77acc20254549747df2f1fd1e145c7c`
- **📝 Distinguish native Delivery support from live acceptance (2026-12-12)**: `fbddc8972b6b19b23272e330e9fc17f52aa54d2c`
- **📝 Record live acceptance status in the protocol (2026-12-12)**: `c724a8262431e7bbc0496ab809167b3f565c58cf`
- **📝 Align user and contributor guides with v0.0.2 behavior (2026-12-12)**: `1193a94fdb733522847aa277199a6d24be6dc065`
- **📝 Preserve CLI profile evidence and record the follow-up decision (2026-12-12)**: `d5c457b59a83cacfba77e545514cedae793c1c91`
- **📝 Record CLI first-output profiles on macOS and Linux (2026-12-12)**: `9273cee26b99e597cf65e9f23e1077683d58b41c`
- **🐛 Keep the Worker running during ledger reader upgrades (2026-12-12)**: `eeefe771cb42835da56e9c1d39c22fd3a0faae45`
- **📝 Document the Codex native delivery limitation (2026-12-12)**: `718d18f9fe41e20714f59c54818320555456486a`
- **📝 Clarify native Delivery and Receipt evidence (2026-12-12)**: `829c5ae7a4f538d14afaa18fe4f74f500ad54ce1`
- **📝 Clarify Worker pairing output and inbox scope (2026-12-12)**: `ada3f52b54a79ea6690093da304d7fb0f8d17043`
- **📝 Align CLI conventions and help with v0.0.2 (2026-12-12)**: `4a4fca7656fcd0f78beaf04cf4a8aaea63a9e6b6`
- **🐛 Replay committed CLI seating by original intent (2026-12-12)**: `116eed01a2dab9221978eb0e95920d7002c5cb12`
- **🐛 Keep prompts flowing when receipt hooks fail (2026-12-12)**: `c74c447f91d426c724e55a615375c646cf5e12eb`
- **📝 Fix the repository shipping roadmap link (2026-12-12)**: `125362af13e43224bcff6dd42c00f9eb3465ba49`
- **📝 Separate native Delivery acceptance from deferred routes (2026-12-12)**: `63f08c3281e18afe93617f63618826fac1f3917c`
- **📝 Defer host wiring for repository shipping policy (2026-12-12)**: `1f4592fe381d631cf4ec18baf1e1820a867554c8`
- **🧪 Bind the native session in the input abandonment fixture (2026-12-12)**: `2939f8b927c182249b859e444f5de2aa9e1c3475`
- **🔒 Bind native hook receipts to the verified agent session (2026-12-12)**: `f523ac320e5eb3f5d2d587db6bb6df5ed91b765b`
- **✨ Deliver Worker messages through guarded native agent routes (2026-12-12)**: `3db9d9bad157ea6b6eeaf8f83bfeb450ae676755`
- **♻️ Map Worker delivery deferrals at the RPC boundary (2026-12-12)**: `7247f1d160dd091f1999c5adc771981dc41fd695`
- **📝 Clarify deferred surfaces and pairing scope (2026-12-12)**: `b313c4783858d041135effb88ded9e4f3a3b9e21`
- **📝 Distinguish current and planned architecture guides (2026-12-12)**: `67040d15ff518117ce3c2b43467d7966111184ac`
- **📝 Clarify release scope in architecture decisions (2026-12-12)**: `11feb5ee69340d9b454c51228df76ae1594ff8ae`
- **📝 Defer unwired CLI failure classifications (2026-12-12)**: `b9c18ead0719bb5c7d1365d84b22f063c480b72a`
- **📝 Refresh the v0.0.2 changelog draft (2026-12-12)**: `00649b13973cf57b7bbe2b68310f1ddc2d46943f`
- **🐛 Explain pending, deferred, and abandoned Deliveries in CLI reads (2026-12-12)**: `8ba57e6055d78240f7843172057864e74c3f185a`
- **🐛 Show Delivery Receipt evidence in CLI reads (2026-12-12)**: `c4908c9b6991fa135bab6193f32b58fe3d3d18d2`
- **📝 Record adoption of typed readiness failures (2026-12-12)**: `dc3547483ba34f6186471de9753e8c45c0811e2e`
- **🏷️ Preserve typed readiness probe failure causes (2026-12-12)**: `c2e2ad289f2d85b7e7ee47c32a9bebc44f29646a`
- **Record macOS workspace check and timing comparison (2026-12-12)**: `e3ef7044d91c5dbfff70cd7714772f446d557743`
- **🐛 Use the enrolled Worker origin for Member commands (2026-12-12)**: `b4f76410c6c5b634ba34839cc9fb8baefa85dcbf`
- **♻️ Derive the Member exchange error with thiserror (2026-12-12)**: `b0fa1410774b1f92ad389f31718dafd4a4a74fd5`
- **🐛 Identify local Herdr re-observation timeouts (2026-12-12)**: `50fc0e7aa41df3137e1aa36f646d56ed2494ebcb`
- **📝 Sync improvement decision statuses with develop (2026-12-12)**: `dd89747d8ce79a3f7acaf4fea40b1c009bc77e25`
- **📝 Record how to verify the Worker registry move (2026-12-12)**: `f5df3d15fdd4bc9c6fa7b007c6fee57e4f93f469`
- **♻️ Separate the Worker connection registry from RPC transport (2026-12-12)**: `bcc4e5260c852661d068176f7a39df750c8d9658`
- **📝 Separate deferred Integration tasks from the v0.0.2 lifecycle (2026-12-12)**: `d6e39b5a4744ef58cb94e46eb06e192b959b1d42`
- **Expose Operator input abandonment in the CLI (2026-12-12)**: `c56bf0c2a632eff16b9bf2eb13cd6e405ec09b6d`
- **♻️ Share the server epoch-millisecond conversion (2026-12-12)**: `7bc072552394d622d4801a94ea0b2fc05ae22278`
- **🐛 Report partial hook installation when Codex cannot be configured (2026-12-12)**: `124c63a2a4a53dcd9f701fa12b3818235355afc8`
- **🐛 Bound only local Herdr observations for Member commands (2026-12-12)**: `496e26906b946935fd2c9ad9f032cad082d88409`
- **Document tag-free release rehearsals and notes handoff (2026-12-12)**: `dbbe09cf94a69016a6e1196cc47f9c9bd6956fb5`
- **✨ Fence stale Delivery input with a one-time permit (2026-12-12)**: `d47e983efad00c8a85141a3f9dd157c0532cd3b1`
- **📝 Record the second release latency survey (2026-12-12)**: `e1b208e93c09cc5588c3af351fd36ad021215dfb`
- **📝 Document live protocol negotiation and Worker observations (2026-12-12)**: `c923604f7ddef074d6bc5ff484965a4327b7b715`
- **🐛 Expose recorded Assignment reports to Members (2026-12-12)**: `c4e349e7e0874f6a116a6f367f38850686c4b598`
- **🐛 Inspect Run state after a command ID conflict (2026-12-12)**: `911f55b333d4719c9b32a2c733e5e0856a1eb758`
- **🐛 Inspect uncertain Run closure with status (2026-12-12)**: `cfd2a28380ca7a6839fe5c97e1f19a3d24e3bcca`
- **🐛 Localize missing Formation server origin guidance (2026-12-12)**: `8ced50f1fd8f8803693d0689d47e715b3c3c0232`
- **📝 Align seating error terms and dependency guidance (2026-12-12)**: `4b6836a5a8f0c116795255d76f16cc0db240fd36`
- **📝 Clarify the single-host Formation acceptance commands (2026-12-12)**: `9125b1bbdc9513d5ad76adec60a6163d2dd1cd79`
- **🐛 Keep the Worker receipt socket within the Unix path limit (2026-12-12)**: `97615e212abf55dd90cd47d9b708472997e1ee2d`
- **📝 Align hook receipt requirements with Worker authentication (2026-12-12)**: `6bfb97285d3444779d2491e7668b0773ed6e1271`
- **📝 Draft verified user-facing changes for v0.0.2 (2026-12-12)**: `f8db14488abe6c09e0e414931ed2564841a25193`
- **📝 Distinguish hook implementation from the pending design (2026-12-12)**: `ce45b8846bdeeeb31d850fff2438f178c1daa0b0`
- **📝 Align Formation tasks and roadmap with implemented behavior (2026-12-12)**: `0e0c91bc471ce28aa0d315ff2e5ebbf756a5e03c`
- **✅ Check CLI JSON diagnostics with existing test helpers (2026-12-12)**: `02bf6f5ee2fea24044a1dc440103e4b8d2ac88ef`
- **⚡️ Reduce CLI runtime startup work (2026-12-12)**: `c7f86d5962d0b24c60d185e61ad82381b7674456`
- **Document reseating and live Assignment commands (2026-12-12)**: `c8afced9efd271d27138e5310f62390732ed4c31`
- **♻️ Share CLI configuration environment capture (2026-12-12)**: `0517dd318edd4bfefd7bc16cecb158330f4d1a6e`
- **🐛 Receive hook reports after the client exits on macOS (2026-12-12)**: `96817e3d423869f5cd80009b1bc02353689b851c`
- **✅ Keep CLI smoke test ports bound across server restarts (2026-12-12)**: `82ceaf92aa281b4d94f22366be93164ac69e6a88`
- **Select English for the Worker credential diagnostic test (2026-12-12)**: `dba7f46f2e3a907911fdd5c81e2d845a4fa587e1`
- **Localize run panes help in English and Japanese (2026-12-12)**: `b624bca22b17c8ff2f7070d431baea3d5cd1b4c6`
- **Inspect Worker panes before starting a Run (2026-12-12)**: `9cd12096a71609774221b0ee988eb9de2dcd78f3`
- **✅ Check the translation keys used by CLI failures (2026-12-12)**: `8052e0a4f61ff8b17eb8fb8d0a8a510ced3d4fb5`
- **📝 Align roadmap plans with shipping and metrics references (2026-12-12)**: `a1dede76b255330c92c5432c5b1d938ba718af1c`
- **📝 Document the v0.0.3 release direction (2026-12-12)**: `df281fc314fa218749d3f25a593326c2e4a2c260`
- **📝 Record deferred refactors in the decision register (2026-12-12)**: `3e0e7ef3a30b4df63c0bdff43668d1cf1250b8b3`
- **♻️ Consolidate legacy server configuration parsing (2026-12-12)**: `32dafa8b9e87ad29f4f4b1a1d18c0143ddbf47ca`
- **✨ Install agent hooks for delivery receipts (2026-12-12)**: `6221b076b5e3af495c2e259b616aec30ad93b95c`
- **📝 Mark the Web dashboard as planned (2026-12-12)**: `bafbae6b169261dfe3e9f0d0ce4f7858770f1275`
- **📝 Fix the Worker pairing design link (2026-12-12)**: `d32938744482149ee2e0d63f1e03af4afa638e8c`
- **📝 Fix the quota notice decision link (2026-12-12)**: `736d9f0148d70b0ef499c27f3f5d1d80e3d16dd8`
- **🔥 Remove the planned mcp command until MCP tools ship (2026-12-12)**: `b609f6250460957740a27bc9f7da75d3cddd8113`
- **🐛 Finish SQLite rollback before rejecting a migration (2026-12-12)**: `fb412a386b50ea085fed615931edad7677007a77`
- **Show Delivery notices in Run status JSON (2026-12-12)**: `b0d257f6e9b89ced250ddbe23dede4329a764220`
- **🐛 Finish ledger rollback before returning a rejection (2026-12-12)**: `1bfbbc9d546a3a88583ec7835c2ef6c186a61bd8`
- **📝 Document atomic Role exchanges in the Formation CLI (2026-12-12)**: `0a363bab19c647e2b10db6d74cfe60cd777d49f8`
- **✨ Swap Formation roles from the Operator CLI (2026-12-12)**: `263ca1187f97f8d9b62cab970369ea9b6b99db72`
- **♻️ Share seating target resolution between the CLI and picker (2026-12-12)**: `2a42a49cc21cc8c18cd33c04b61dba25de9532fe`
- **✅ Verify localized Assignment command routing (2026-12-12)**: `bba94dd24e63dfa6fa2f6742e535ec895d29aa11`
- **♻️ Nest Assignment closure under assign (2026-12-12)**: `d6a29967e9912889be687d8547252d480025e19b`
- **📝 Record CLI closure verification (2026-12-12)**: `6e17e28c599087942014276e108ee0f0d5ec52d0`
- **✨ Expose result Assignment closure in the CLI (2026-12-12)**: `3c5e2f6d37d5a72467eb486777b0ae9028f48391`
- **Clarify Worker socket discovery and Codex recovery (2026-12-12)**: `bf1fb9b1e3bafa6955cf26b2145ab50f32d24eea`
- **Document and verify Herdr setup for Formation acceptance (2026-12-12)**: `1aa7cf758efbc1123561b11b034019cbddf8f7ba`
- **✅ Verify Formation recovery and CLI conflict diagnostics (2026-12-12)**: `5baa2a2988c8b32e5271ae531538e16baaa24061`
- **Log established Worker connection generations (2026-12-12)**: `848823aab6619518473351c660ba164e806ab10d`
- **Mark completed Worker connection and recovery tasks (2026-12-12)**: `b84ebcfebdb27ebb3ce4c69b732e022984063627`
- **✨ Add scoped enrollment to the shared client (2026-12-12)**: `b3f31b2d48c213d86eeadef17ce3cf217da86de4`
- **Read timing fields from versioned ledger events (2026-12-12)**: `c3503e97e06de32e78e2a58b7c7d05e6f6618d11`
- **Document how to record single-host acceptance timings (2026-12-12)**: `b482025d142a56d6858009100f7763149a57c372`
- **🐛 Distinguish startup from readiness failures (2026-12-12)**: `9021f9b906312d28369177a465909f733a44adae`
- **✨ Close result Assignments through the shared API (2026-12-12)**: `962f33e1b8affe995d0d2884875e19907ba9f6fe`
- **✨ Expose Formation assignments, reports, and inbox in the CLI (2026-12-12)**: `29c009b588cf3729adb9c65848e27f078bdced7e`
- **Keep seating rejections compatible with older clients (2026-12-12)**: `2c363c561ac153410db804c0db32e076e6ae9363`
- **Verify the current seating recovery guidance (2026-12-12)**: `fd4bc1cc38dec66f632d6131338784ff471c2802`
- **Preserve recovery classification for delivery rejections (2026-12-12)**: `a758b61afd67dda2e5915ce75397be19b70d4177`
- **Deliver typed recovery for pending seating (2026-12-12)**: `14c2b79ec335e634bb6c60bfe43eba992c36ee25`
- **✨ Explain pending agent sessions before seating (2026-12-12)**: `57e8821b37162c37173543cf8da77d7c104fff4a`
- **✨ Show recorded Delivery receipts in Formation reads (2026-12-12)**: `601c6c83974c2edde261e55735eddb2deb3dba53`
- **Compare the recorded Worker receipt without cloning its ID (2026-12-12)**: `9a2a39ffc3be933da21736105da5be428d027bd1`
- **Mark Worker receipt recovery coverage complete (2026-12-12)**: `077d989cd6f7e570aa26d4678062e70f7bd74ade`
- **Test Worker receipt replay across recovery boundaries (2026-12-12)**: `b433724a769644152bef80424385b6f8b12c1cc4`
- **🐛 Finish Worker deferral rollback before returning a rejection (2026-12-12)**: `93991fe26fa60a7efa77c81cae964221c9c44e12`
- **♻️ Move delivery deferral handling into the Worker (2026-12-12)**: `003bc9c22f57f93525fe89e71b1f2bf025ad739f`
- **📝 Record the workspace lint inheritance decision (2026-12-12)**: `86cdd2333da574057a15778646072f2ac049edef`
- **✅ Require workspace lint inheritance for every crate (2026-12-12)**: `56fb31ae041fc7bdc37fcb88b5dd7af99840668b`
- **📝 Document recovery for uncertain Run start and seating (2026-12-12)**: `6f43a22b25b9b17299d81ce5d64f1fd6b8c744f5`
- **✅ Isolate smoke-test databases from build output (2026-12-12)**: `c3841f082413efb3d8748a8572fff4ec4f7a0d21`
- **🐛 Guide uncertain Run writes to read-only status (2026-12-12)**: `6fdf39ead761d92e3a54593ebda494b33ca1c049`
- **✨ Expose Operator Run lifecycle commands in the CLI (2026-12-12)**: `20c4a9b51766e656d51ef7db5d31dcdc6aab963a`
- **✅ Cover Formation actor boundaries and Member recovery (2026-12-12)**: `b62f6e0652427615991040e3e38425fce3d20d59`
- **🐛 Point Worker failures to available commands (2026-12-12)**: `bc2b9e7b49d4dd54c7145a130a53702590cdfcf6`
- **✨ Offer Assignment deliveries and expose pending outcomes (2026-12-12)**: `9550a38357d4fc556145ad3f4df0c26cd4e1112c`
- **✅ Reject Run end with a stale Member credential (2026-12-12)**: `c0f9c6377c347e6b7570393eea7c3d8489808490`
- **🔒 Verify Run end authority when writing the ledger (2026-12-12)**: `ba2b6a854348039a4b042363422ef8e4cfb0fdbd`
- **✨ Share the delivery receipt frame with agent hooks (2026-12-12)**: `a1b846d25fff3dfca68e7660096588febbd0ae44`
- **📝 Document CLI failure codes and recovery (2026-12-12)**: `2007c098fffd850411267f507416bd158732c901`
- **📝 Document Operator token authentication for v0.0.2 (2026-12-12)**: `b23241eada8d45a6158bcc7263a1cecbf220d489`
- **📝 Reuse the acceptance fixture on restart (2026-12-12)**: `eb99b1c4ebb750f20a37ee5057cfdbe3aa5e9890`
- **📝 Make the single-host rehearsal fixture reproducible (2026-12-12)**: `b17376312ef421d75f0442e7a5ccd7a75a1e3105`
- **📝 Document available single-host acceptance steps (2026-12-12)**: `33901c6ef52ec081138b149c6bd0d3275483b8b9`
- **✅ Exercise receipt retries on a file-backed ledger (2026-12-12)**: `013d414650908b2002d7aad6b401ba4c7b0a6c2b`
- **✨ Persist and replay Worker delivery receipts (2026-12-12)**: `006d701e0e62a18d78bed34caa71868dbbd97317`
- **✅ Verify that stale picker seating revisions are rejected (2026-12-12)**: `eb9893aad39694f702c879fb504be121618a7d99`
- **♻️ Share seating revision rules between the picker and ledger (2026-12-12)**: `b6eaa51486302b0a22b1c721a72ce195556832b1`
- **🚨 Return the picker test response directly (2026-12-12)**: `2684b7b86de0aacd5061f512e7a18dcb2f9ff114`
- **✨ Start Runs with seats confirmed from the picker view (2026-12-12)**: `3f20b49af644ee36eb3c2970a75f0324c4f1b2fc`
- **✨ Expose Run status and inbox reads (2026-12-12)**: `3bc9d0fb1ad8cc6dafe70812e74efe18cbd5fca1`
- **🔧 Record the message crate in the workspace lockfile (2026-12-12)**: `21bdc9889aca3205d8eaa7b017646c4ef913fdd8`
- **✅ Verify native delivery with fresh Worker observations (2026-12-12)**: `bc018f132f9d8ee39c87bdc30f3283d7ac9eddc5`
- **♻️ Remove the unused Herdr text delivery path (2026-12-12)**: `67bace88b46d3e9e240904c785cdf8d348492dad`
- **✨ Add a reusable text handoff and evidence interface (2026-12-12)**: `d52bf798c9c29d80f1a2e7932f7e95ecde328a20`
- **🐛 Back off while Herdr is unavailable (2026-12-12)**: `555d7cc4b09632bccc296c0032f6386fb6db9fe9`
- **📝 Document Worker observation reporting as implemented (2026-12-12)**: `a282e13662a3475cd9692510512417ed497b3b85`
- **✅ Stop the Worker before closing the Herdr fixture (2026-12-12)**: `bffcea4d8c37fa9c080fff1a9796a6e185a2b4d5`
- **✅ Wait for server startup and Herdr recovery events (2026-12-12)**: `63f5c520e8e71457783255958a32edf5bf73a71b`
- **🐛 Start Worker observations when Herdr becomes available (2026-12-12)**: `b66f87c731b9748e460f5addcf86d0b27bb6543d`
- **✨ Send Worker observations to the server (2026-12-12)**: `29c8cefb6e644cc407567847af0791a7310bd727`
- **🐛 Separate Run end recovery from automatic retries (2026-12-12)**: `c4dd3a90f9d9a9b5077a0f89ff32715231d95c70`
- **🐛 Preserve the Worker join invalid endpoint exit status (2026-12-12)**: `9afaecc003c9477da09887f459457679ca5c8a79`
- **✅ Keep Worker registration readiness checks unchanged (2026-12-12)**: `164e838495e020f9140673c91dc0e639a41603b8`
- **🐛 Preserve validation of explicit Worker endpoint spellings (2026-12-12)**: `1aaeb452ec6d2685a70de4bd795601a294d2f7c5`
- **📝 Record resolved settings coverage for Worker and Operator (2026-12-12)**: `0f61faca3cf15b356443569e0a39863a323798ac`
- **🐛 Resolve Worker command endpoints through shared configuration (2026-12-12)**: `e7f469a19bcf3bee0a9e6f3629832998ed3b0d03`
- **🐛 Point Member connection diagnostics to available commands (2026-12-12)**: `5b3dd97bf7dd68103ae9dbdf9704724c296526a7`
- **🐛 Guide Member credential exchange failures to Worker enrollment (2026-12-12)**: `9aa6830a761d7ea8066f7eb183d526ed81983794`
- **✨ Connect Formation Member clients to Worker credential exchange (2026-12-12)**: `c2adbf4ec7992e429792f7be147805b599611c57`
- **✨ Connect Assignment creation and reporting RPCs (2026-12-12)**: `25b4856625d94001475137338b9394b66f456cd3`
- **✅ Use an unused preparation for each rejected credential (2026-12-12)**: `b9a2e36dd98fae236a9a16a6b05accf66bba9e76`
- **✅ Verify credential boundaries on the Run end RPC (2026-12-12)**: `4c7f316771f50250c02206c07c469368875f9894`
- **✅ Verify recovery after Member credential rejection (2026-12-12)**: `15efe2012e3061fd88dfac204aeb6cb699ee4f2b`
- **📝 Align picker seating with Worker observations (2026-12-12)**: `648b3687699b8993fc79473a706fc7b8eba7a9da`
- **🚚 Use snake\_case for the migration test module (2026-12-12)**: `faeb35f004efe327b8367ea2acf0cd5ca1862101`
- **🐛 Authenticate Members on Run write requests (2026-12-12)**: `5f0f1e1923b7af731ae35cd5c9a5c8dd731ffc77`
- **✨ Expose Run end and seating writes (2026-12-12)**: `5344fcda3f628c5136db231ef7cece19d229eb47`
- **📝 Record repository read deferral in the v0.0.3 roadmap (2026-12-12)**: `c7557277772c9d26adac85d295c7648aa30c636c`
- **✅ Verify shared Worker liveness and reconnect settings (2026-12-12)**: `98d3b69f10def21d017b480ccb40cc452561ee1d`
- **✅ Verify seating across Worker observation providers (2026-12-12)**: `e1784c4ee037bb2ff29ea1964edd6c248461a6b9`
- **✅ Allow the offline PostgreSQL capability fixture to create a pool (2026-12-12)**: `24ed7e6e338dad77477fbd95fc0b7ff8fa7d2e01`
- **🐛 Advertise Member credential exchange only with a supported ledger (2026-12-12)**: `dfad2a3d77d37515479bc51958c79f04f407a9f8`
- **🔒 Verify the current Run seat at Member credential issuance (2026-12-12)**: `73981736f550eb468ce24ab366f753a2fff10b2b`
- **🐛 Keep Worker lease renewal independent of Member seat reads (2026-12-12)**: `c1b0cbba849ad1ce2899b0440fc277d7b737023e`
- **🐛 Keep concurrent Member preparations independent (2026-12-12)**: `494a9a4d2a4a940e0efac2ae7cff15962263b372`
- **🔒 Bind each Member exchange to its preparation (2026-12-12)**: `d48731a6ba57e157db00e621ab2ccb102d94ecbd`
- **✨ Negotiate Member credential exchange support (2026-12-12)**: `e1d8e13d5a3f1b4bf2e5047c6049bdfdd09be747`
- **🔒 Share opaque binding revisions for Member credentials (2026-12-12)**: `fa57b99aa986e1b76a430dc8a4d8e7b8f84e3e88`
- **🔒 Fence credential exchange by observation revision (2026-12-12)**: `20508a504263a67af8c3ab51111ea4933346561a`
- **🔒 Fence Member credential exchanges by Worker generation (2026-12-12)**: `ef6fa080741ce678253b66d06bfddded0ea2003f`
- **📝 Document the Member credential trust boundary (2026-12-12)**: `408313ab1e3e0112f07d08857a24c349fc2d455b`
- **✨ Exchange Member credentials for verified Worker bindings (2026-12-12)**: `f4e617c68b8f85a4f41129f7821db195d7619cae`
- **✨ Resolve local Worker provider sockets through shared configuration (2026-12-12)**: `fbbdd149f14c7c63a6dbacbf611a27401f1e7b69`
- **📝 Synchronize roadmap task references (2026-12-12)**: `6195078e97783aa9c4ab6607bbc92af499c75b08`
- **✨ Store and read retained Formation report text (2026-12-12)**: `d4bce673eb0d2118a48ff0ecd3d282d9723471df`
- **✅ Verify Worker identity across connection recovery (2026-12-12)**: `b25886ceda37b5ebba66bd04217c53d91a9c7b90`
- **🐛 Store Worker credentials through the shared protected store (2026-12-12)**: `609c43f6eb0cda34a0585f25611a443631ef05ea`
- **♻️ Share Client failure classification with Worker commands (2026-12-12)**: `599ae88dafccbdaaacc76c570ae46c639f34b1a7`
- **🐛 Report Worker pairing failures and retain capabilities (2026-12-12)**: `246703a77780a7fe716a881db16e6cdc53538be6`
- **🐛 Preserve Worker credentials before opening a connection (2026-12-12)**: `6fe2edf8738baaa512c12bd2d0707bc149365504`
- **📝 Track Member credential exchange as a follow-up (2026-12-12)**: `adc5ab3e3869a2e1773dbac1d4ebd05cd3104566`
- **✨ Connect enrolled Workers to the server (2026-12-12)**: `5f4ae015324b16620b6daa59757f09d9d5c5f761`
- **🐛 Isolate OpenSpec output during workspace checks (2026-12-12)**: `1b9514f1c3be804512cc4c8f8051759285541443`
- **📝 Label the Run in the Formation diagram (2026-12-12)**: `4571fb9db5c650c4a7ee8e817301bb44c2230a66`
- **📝 Show how a Formation Run works (2026-12-12)**: `7a9a82b5fcdb8efdfeefb95a8f16947850950ae9`
- **📝 Define evidence for single-host Formation acceptance (2026-12-12)**: `762936e630105f7cf40c4c302103ab2dce7b3eeb`
- **📝 Record shared configuration startup and resolver latency (2026-12-12)**: `302ba2ca4f525c51cce3e00962a33f297d6cf4a0`
- **📝 Pin the configuration latency harnesses (2026-12-12)**: `a7b4b1829c5336caac5e7ae0176b5fc4ad8d6928`
- **📝 Register shared configuration latency measurements (2026-12-12)**: `89984620b9930870e67f7f34e67d14020ebcc9d9`
- **✅ Verify startup uses defaults without configuration files (2026-12-12)**: `8171cd5f57a64f57d6a1ba06cbe0ac06d5256d04`
- **✨ Load Formation Operator credentials from the shared store (2026-12-12)**: `53bbd2cab260c27e63803cb213797d300bcf871e`
- **📝 Document how to write and migrate configuration files (2026-12-12)**: `135acc8e6de88c69a7ce00c3c4169f2c060aac72`
- **📝 Keep Formation acceptance evidence independent of step numbers (2026-12-12)**: `026dae5f8ae00c623f6b98d6ec23777ec802a4df`
- **📝 Link prerequisites for live Formation acceptance (2026-12-12)**: `841b4c9306d0cc612be23756232c4afd783aec47`
- **✅ Verify Formation run replay after a lost reply (2026-12-12)**: `b5ce7827961e9dfbdf09e1889a82ef6c8e525f88`
- **🐛 Restart Worker observation reporting after reconnect (2026-12-12)**: `f2784ee57b2ba1116770f7324f07e318ef769a7d`
- **🐛 Let Worker observations run independently of delivery (2026-12-12)**: `2145a0fc535fea019fab605af3b61060d57c0073`
- **✨ Prepare ordered Worker observation reports (2026-12-12)**: `66484ba6ae43258b9d08c96f77748ae224cacf2b`
- **📝 Document the available azami quick-start commands (2026-12-12)**: `83148a072c36af5c08f0a9d0e95b3850cade25e8`
- **✨ Store Client and Worker credentials securely (2026-12-12)**: `d9bf1d08f720716a30293cde47a7836c30ad4330`
- **✨ Project Formation status and inbox from the ledger (2026-12-12)**: `21dede90012fc9f93f33a4f86414d45ac7ff2361`
- **✨ Start Worker hosts with an initial observation view (2026-12-12)**: `515af4ef10c3814b1d9520f7fa35d91cdfbf9f74`
- **📝 Focus v0.0.2 on single-host Formation acceptance (2026-12-12)**: `0a47ab8cddea252f92cb8e1cd7699b26ccfe5f50`
- **🐛 Return recorded Formation command results after a run ends (2026-12-12)**: `829d163eebde8d2d362cb6b57ef11eca40fa90c3`
- **✨ Authorize Formation run commands before ledger writes (2026-12-12)**: `0e7e594193e73b8db2ecf2c17cf54768cbb71b02`
- **✅ Verify Worker observation bindings for Run seating (2026-12-12)**: `a8f9310977ee323043a4ef4066b768d43801ddd9`
- **✅ Verify Formation seating with issued Member credentials (2026-12-12)**: `d3854b212bea864b8c3dc28933ce08d16b00413c`
- **📝 Ask reviewers to consider user effort (2026-12-12)**: `36125480641d5c8b68cfcd856953f03a8b360380`
- **✨ Show effective settings with azami config explain (2026-12-12)**: `137ceb2847c9677afbd9a92fbc3ae309a62c8b6d`
- **🐛 Expire Member read access when a Run ends (2026-12-12)**: `5628832a79f11774ee863cc66b8ac1cc24fda921`
- **✨ Share Run authorization across server entry points (2026-12-12)**: `16b59a1b31a41dc4340a989cbe65c43815c15d8b`
- **📝 Define pairing upgrades and local bootstrap (2026-12-12)**: `ea2cc98e146d211ad79664087834ee2a86cab1ff`
- **📝 Define private re-pairing and restrict bootstrap output (2026-12-12)**: `7ed4cae98a122ce4c85e0dbfec8f115663c9bc6f`
- **📝 Reuse the Operator role for deployment approval (2026-12-12)**: `8f3eb76fbfeb2f5467284d46ca53255146ca2eb1`
- **📝 Document private pairing at each capability boundary (2026-12-12)**: `6b28c81476183abfee56d6ef5aceca998c93978d`
- **📝 Specify pairing authority and enrollment migration (2026-12-12)**: `24b5a256bd522a59f32911d972634f08b56c0898`
- **📝 Define server-owned approval for short-code pairing (2026-12-12)**: `7178bcd2cf175600365a81c41adfc19f591a1092`
- **📝 Propose short-code pairing for private networks (2026-12-12)**: `37aef464017358879691dc134c54536e29548afd`
- **✨ Validate current seats before writing Run commands (2026-12-12)**: `edc548eb1b3b808605208101f3d8254d6ffb600d`
- **♻️ Group Worker access policy and Member token issuance (2026-12-12)**: `01f0ddb5d2f6cb91f3c7386c9b5407eb1e9fbb15`
- **✨ Issue short-lived Member credentials for verified Worker sessions (2026-12-12)**: `81e0c097edf3741de6e7d8bc01a08a05cfb52c88`
- **✅ Verify atomic Formation seating through the application (2026-12-12)**: `51141c4ea75b0c712351f7c863b20b14560cedcd`
- **🐛 Keep JSON diagnostics free of logging fallback text (2026-12-12)**: `cbe3fec62b1c1e16996da93dcb8196ee45670e1b`
- **✅ Verify CLI output failures through the executable (2026-12-12)**: `84cc603d18ac94474a10e8710ff838e070c87e8c`
- **🐛 Accept --json anywhere before the CLI argument terminator (2026-12-12)**: `d0104e8ba54e19fdaddb77b89bc34d2c719d073c`
- **✨ Localize CLI diagnostics and add JSON output (2026-12-12)**: `384aeac4c38b635582fc5ca7c1dc4dc24bf4441d`
- **✨ Activate ledger Event kinds after reader admission (2026-12-12)**: `cbb9f91b3b7d78eadefcb5a3fbf055efd5d50174`
- **📝 Archive four implemented OpenSpec changes (2026-12-12)**: `212599485651790b47d2506f2649b6962b93b03f`
- **📝 Archive the release tag verification contract (2026-12-12)**: `ffdc26eae0b038cb0258fb94b1f0f15aef022689`
- **✨ Apply Formation Run seating plans atomically (2026-12-12)**: `cb47662b184ce5537abeea5dd464483174ea401c`
- **✨ Open Formation picker drafts from the server view (2026-12-12)**: `f8e3e714be8ba5acf6e1957494051f499486ac7e`
- **📝 Align Formation terminology across documentation (2026-12-12)**: `20e2ce18019b77848cf3a5b63ba1df3bacfd5506`
- **📝 Consolidate single-host delivery acceptance checks (2026-12-12)**: `019c08210692f390d53a73d1ff55bd5efadf34de`
- **📝 Keep measurement and safeguard rules in one place (2026-12-12)**: `7c52b47a36ed06d9a7d2a2bf33865caa424ce2e3`
- **📝 Clarify azami design and review principles (2026-12-12)**: `09667c3e5fd2d39884ec4ed5ab9b9a30a7bfd95a`
- **📝 Specify that v0.0.2 Workers leave Herdr text unwired (2026-12-12)**: `6d6b1ab8c7a32a1a56235cf274cf408003ce8848`
- **📝 Keep route eligibility rules in Message Delivery (2026-12-12)**: `b6ae91f2e8b46598cea4ff76581fed98bc9bc68e`
- **📝 Use one route eligibility contract for Herdr text delivery (2026-12-12)**: `728c9fc14b4d0a6b91da1f223046c9c1eb6b6647`
- **📝 Clarify when deferred settings and tools take effect (2026-12-12)**: `d6df7ce5e6f9790570738489da4768f246043691`
- **📝 Defer optional Formation features past v0.0.2 (2026-12-12)**: `5ef23e0158365569c0c4a70632625945098feaf1`
- **🏗️ Define crate responsibilities and protect the server boundary (2026-12-12)**: `b8542487e0f6994a38d9ba01786eaa8e69d2f4eb`
- **📝 Identify the server as the Member token issuer (2026-12-12)**: `7ebe79412cc24f6b2603209d28ab31a54eb1e6c3`
- **📝 Audit the v0.0.2 contracts against the landed designs (2026-12-12)**: `79a97fd54716ee69d534cdbb0a993776f3c46dd8`
- **♻️ Use the shared catalog for Formation picker text (2026-12-12)**: `48e6546602f3a3229ab9cb7e2b2025a1a7a29bf9`
- **✨ Add keyboard seating drafts for the Formation picker (2026-12-12)**: `924633d33fb342f4ad3a6857e0225233946c8045`
- **📝 Clarify plugin services and configuration scope (2026-12-12)**: `0d60e51e3dc1a466ed2c1d9a0a327da04f7a2873`
- **📝 Align the glossary with v0.0.2 contracts (2026-12-12)**: `001d2fa43455d692f11b9b5af01f611dc15fc7ff`
- **🧪 Measure Worker observation and provider latency (2026-12-12)**: `d672c16ef3001b90a9363208eb439c1c2082476c`
- **✅ Cover the application dependency boundary (2026-12-12)**: `fb41266c57f6725e2240da89bc7ae32330e377eb`
- **✨ Share Run lifecycle operations in the server (2026-12-12)**: `bed5f3ec61fead659324470d8883c0d3a91df342`
- **📝 Align roadmap acceptance with delivery and integration contracts (2026-12-12)**: `44e0991977f6a8aa2d1fa6ba25912b578b4f3a17`
- **📝 Clarify MCP dependencies and Member seating guidance (2026-12-12)**: `f4ab6b62241b85cf6786a0ce3cccc5619dd33a1a`
- **📝 Describe the v0.0.2 design sequence and acceptance plan (2026-12-12)**: `b3c596cc2187947131b3974d5b90dbfd48203bf5`
- **✨ Add the shared client read for the Formation picker (2026-12-12)**: `af5fc302062f7eae92f69e16f44b610f4e40803b`
- **📝 Clarify when Worker delivery tries the next route (2026-12-12)**: `a5df9112beaaa9f311e3c1d29b5b0b93abdcd80d`
- **🧪 Record plugin host integration cases and provider latency (2026-12-12)**: `c5a358cd0db44f2018d6af5ad60da927e96439d4`
- **🔧 Move release distribution settings into Cargo metadata (2026-12-12)**: `ef13e132e73c5836e2241aa4fd6f164690a8299d`
- **📝 Separate manual integration authorization, handoff, and verification requirements (2026-12-12)**: `005c227bcceabd7c5e158fbd7341320f4d68aaf3`
- **📝 Align manual integration with the landed Formation contracts (2026-12-12)**: `1f0631ab09e3ca0a3b26fb865cf69231f8c8080a`
- **📝 Align manual integration with Worker and Run contracts (2026-12-12)**: `b9c1ba54373091bff2b3b88349983f14b14b0978`
- **📝 Specify how azami records manual integration (2026-12-12)**: `021cbaa435d4d42f6f286a7c6ebaef6eef8f7397`
- **✨ Localize CLI help in English and Japanese (2026-12-12)**: `4509f4eef2f6af2b030c686710e62d71a1c7788b`
- **✅ Measure shared client connection and recovery latency (2026-12-12)**: `ab9c76c1ffbc75287119687eab68e30747085c81`
- **✨ Embed and validate shared Fluent catalogs (2026-12-12)**: `fe150d2b49598d9c07aeb264be87ff31150b3e40`
- **📝 Align message delivery with guarded host and inbox contracts (2026-12-12)**: `14752df518873545965621d209537fde151690de`
- **📝 Require proof of non-submission before delivery retry (2026-12-12)**: `b66711978eee2285546a7973a5b6e054121f8a18`
- **📝 Align lifecycle restart checks with delivery evidence (2026-12-12)**: `98ad89e99869b00cb52e0fd781fce529cad6197b`
- **📝 Align delivery receipts and restart acceptance with evidence (2026-12-12)**: `31af9501baea1e0a281e3dbdbdb6fd706bba0bee`
- **📝 Persist hook receipt correlation before message delivery (2026-12-12)**: `79d676b69cbe7c24e539a42c1ccc5545e71eb33d`
- **📝 Identify the source of agent runtime definitions (2026-12-12)**: `b946faf124a13d302f77507321c6f183c9725f58`
- **📝 Record Member guidance with message deliveries (2026-12-12)**: `0f5cece3300ae702e80f0c317fd5999259b0fd52`
- **📝 Define native delivery acceptance and Member authentication (2026-12-12)**: `74860781a73119f272ad07208c1ceefc1c8d05c7`
- **📝 Specify verified message delivery and receipts (2026-12-12)**: `3995e23dbcc2c13e642f5d0645d6812ac646fe55`
- **📝 Guard Herdr delivery against session replacement (2026-12-12)**: `e191df5edd2fb5281fdb4d7d9149545ed92dca92`
- **📝 Use the shared repository language keys (2026-12-12)**: `e40d2b775dad4b4051bea0fb954fc7c3a6e711b4`
- **📝 Separate presentation and repository language choices (2026-12-12)**: `448d0e5fefbe754ced89278e15041ebd7deeb719`
- **📝 Plan delivery verification and latency measurement (2026-12-12)**: `f70b6d9901670f549bbcf852a7ced6657e7ff30a`
- **📝 State the delivery draft dependency prerequisites (2026-12-12)**: `112f8d8aa218a3e77ad751cc77f76dcb437f1d28`
- **📝 Require session evidence for quota notices (2026-12-12)**: `d3070318e5f4c791f21e6d6de08d35cead5baeb5`
- **📝 Select native delivery by live capability (2026-12-12)**: `2ac7b9fc79ef3bdadbe1ded2ad64c39e4cd7a009`
- **📝 Distinguish native responses from agent hook receipts (2026-12-12)**: `cbf7349b0d308b196c841e251e3cedecd2375d55`
- **📝 Match Receipt evidence and replay to the delivery contract (2026-12-12)**: `720d627ee34bc7984807f646e823430b7642766f`
- **📝 Define the boundary for model and effort choices (2026-12-12)**: `4ac09dd020f3847e4ddd334e49ffab8df370e3dc`
- **📝 Specify built-in AgentDefinition files and package boundaries (2026-12-12)**: `e8adeca6d9e7a445f4f46d0b0142a93c4db0ff70`
- **📝 Use the new public plugin crate name (2026-12-12)**: `8e5b7bef54eead6de22ee592cdef50e14f4dcac3`
- **📝 Specify agent Message delivery and Receipt evidence (2026-12-12)**: `326f7a76b430391232a22b6d2dc2f03a74508616`
- **📝 Compare agent-bus messaging with Formation delivery (2026-12-12)**: `88224bf2d291aca5b490f2dcbec674918274ca68`
- **📝 Include Claude Code and Codex native delivery in the proposal (2026-12-12)**: `f6fc8513cb8a64ff78a49368d20c14b6197176cf`
- **📝 Define when to share agent runtime descriptors (2026-12-12)**: `a1236f5def679c6882b672d7249ec4524e655c24`
- **📝 Keep the message package reusable outside Formation (2026-12-12)**: `6e0aca2a439a569ef3aa1df8784969479991ad2d`
- **📝 Propose Worker delivery for Formation Messages (2026-12-12)**: `c97080b4852c99dac2d1bdba5c2d04df415e6948`
- **✨ Track current Worker observations on the server (2026-12-12)**: `d1da23561dedfcec04edd687480f0031b6fd9c43`
- **✨ Observe Herdr sessions and guard Worker delivery (2026-12-12)**: `bd4cba36725d64d29015caad47b78c3f04f7e7e3`
- **✨ Report the source of the selected display language (2026-12-12)**: `46915bd2fab4927e20aef860ace92e1de510e91d`
- **✅ Verify that conflicting Run starts are never retried (2026-12-12)**: `9cd83c0645dad278d5e4604a9d0f5e399cf760b5`
- **📝 Specify Formation commands for operators and members (2026-12-12)**: `11b30bf2813b034ee14434135d40aa2b2004a5e4`
- **✨ Explain resolved public settings and their sources (2026-12-12)**: `d8610fdaa49f312c8daa66778af0a249274925a2`
- **📝 Align picker recovery with the Run and client contracts (2026-12-12)**: `32d0fcafb534a86bb9dcfbc7cbafcff20862549e`
- **📝 Align picker start permissions with the Run lifecycle (2026-12-12)**: `a0c316ae54c153a7e7d6c47408650a5ce5209226`
- **📝 Align the picker with the shared localization API (2026-12-12)**: `d3c8d2a8cf07ceb5217d32bd291c034a91cbdb9d`
- **📝 Define the first Formation picker around server observations (2026-12-12)**: `a9ddfc538af9adb35cfd7851b473663e70d732e5`
- **📝 Name the picker dependency on Message delivery (2026-12-12)**: `fc703a0b574395abde5394c51927a1385df0a399`
- **📝 Require session-guarded Herdr message delivery (2026-12-12)**: `1e5247699a504f57310360264eba0c306b55841a`
- **📝 Specify moves between Roles in the Formation picker (2026-12-12)**: `bbb3d1d31a825ea6b205b30499534916379ca0de`
- **📝 Require atomic seating commands for the Formation picker (2026-12-12)**: `3aaa244ae64f51b9ae84dad5711384d2e7e5024b`
- **📝 Define Formation picker verification and latency checks (2026-12-12)**: `7b40d924c362ead5f04072843fedeaaa977caef8`
- **📝 Clarify picker dependencies and seating conflicts (2026-12-12)**: `67b27602b6e588937d37baa70493a736c9ab9c15`
- **📝 Reuse Herdr native surfaces for the Formation picker (2026-12-12)**: `2462b596e368852f429ddfcc00f446896772e297`
- **📝 Specify shared observation for Herdr pane events (2026-12-12)**: `832232ca9cfb58111bd56861eebd524c9b442b2e`
- **📝 Verify Herdr pane observations and delivery targets (2026-12-12)**: `fac824ca211d3213f856a4e1259dfa7e70e20cf7`
- **📝 Keep picker messages at the Herdr integration boundary (2026-12-12)**: `044889697595080dda278507ce6dba4ca5600303`
- **📝 Specify the Herdr Formation picker (2026-12-12)**: `31810cef1db3b0a7803325622600c45de8272e21`
- **✨ Define Worker observation reporting on the wire (2026-12-12)**: `923179d72e5ab278928fc09445e2033e9d102342`
- **📝 Document localization for standalone Rust plugins (2026-12-12)**: `33c46b5383fb6121b8c267b48835aa9caa4d38ef`
- **✅ Verify TLS rejection and client credential redaction (2026-12-12)**: `cfef33b7585475fa7c70a536d4e1d389c320c2f6`
- **📝 Explain shared configuration and server settings migration (2026-12-12)**: `cbcc554e66a1e1190f7253a0debf775831b180b7`
- **✨ Resolve CLI display language before parsing (2026-12-12)**: `e3484ddaf8de2549a1594fc0c93c1a7de4bc11b2`
- **✨ Validate runtime routes and resolve Herdr aliases (2026-12-12)**: `3a19a9b1e5c01fedbb82ae7ba877b1600b808e94`
- **✅ Verify one deadline across Connect retries (2026-12-12)**: `75d3a46f12a95c84c9bdd9c8e8fc32a9243507a9`
- **✨ Validate Formation workflow configuration (2026-12-12)**: `d51c2b1d6856d1c0e2fef5784323f935c5202b55`
- **✨ Track Worker pane observations across subscription changes (2026-12-12)**: `64a81931f487f0a3a4a9cf3a3db58f807cd6bcdf`
- **🏷️ Classify agent definition loading errors (2026-12-12)**: `51c0d3c5d5613380956d6bcf2e136826380adb8d`
- **✨ Load bundled agent runtime definitions from versioned TOML (2026-12-12)**: `53cc341721e5f359b48c6412b2f4b336de269160`
- **📝 Record the actor on every new seat (2026-12-12)**: `8a93e1e010a16916d0845daee5980293501b6fdf`
- **📝 Preserve workflow validation and name the verified closure event (2026-12-12)**: `d3f663a87f775658c2d6a6720beb30ed281972fe`
- **📝 Preserve Run actors in event envelopes (2026-12-12)**: `d743058900ec5d4cda959cd6ffe39b5ccaecae31`
- **📝 Align Run lifecycle with Worker and integration contracts (2026-12-12)**: `e57d416d5a11c2f4e51764f6b9ff32770d61b401`
- **📝 Allow revised candidates after integration stops (2026-12-12)**: `ed4ea4c3a09ba2371a89fe1c23cd95637c447c96`
- **📝 Define shipper routing and verified Assignment closure (2026-12-12)**: `8181f827cb480f3d807aabe1b9177ffd0be1797f`
- **📝 Align Run handover and actor provenance contracts (2026-12-12)**: `56938eab1778b48690ac5c83894eca0e9a2e64b0`
- **📝 Scope Run creation to Operators and current coordinators (2026-12-12)**: `1f5d07865449cc80131d97018ee61743d949f815`
- **📝 Record Run communication and lifecycle actors (2026-12-12)**: `192e677382cc4099b9cbf23239ce3e9075dd5bc0`
- **📝 Define lifecycle actors and shipping policy (2026-12-12)**: `f47ed1ac8138d6b65971d1d7b8255fd416696718`
- **📝 Clarify lifecycle activation and integration contracts (2026-12-12)**: `b52c3438338f6f66343c902a15459be0490671c6`
- **📝 Declare the lifecycle spec archive prerequisite (2026-12-12)**: `15c350f135cddada16fcb77aee7c734f54f3299f`
- **📝 Clarify how declined candidates and code work close (2026-12-12)**: `62ed071c66adf5e7af2158e5d044cd128539f830`
- **📝 Preserve actor attribution in integration closure (2026-12-12)**: `5de8f1d8e1c0b08bda15d84d70bea9391428344c`
- **📝 Define Assignment closure and restart acceptance (2026-12-12)**: `1c82e41d083c34252d683042b23e938212089042`
- **📝 Specify explicit reseating within a Run (2026-12-12)**: `3e8f31ae8e1c9c7c3ab1774e264a04995c66941e`
- **📝 Specify atomic Run start and seating plans (2026-12-12)**: `64cac7b946c6e47dc2efec9ae32bdeabf88a0b5e`
- **📝 Define lifecycle boundaries and latency verification (2026-12-12)**: `4974d640e656cd54d907caf58e7bbe93e49ac894`
- **📝 Specify safe Role transfers and Run completion (2026-12-12)**: `02dcce9c90c0b4baf76bc468959734d22b52664b`
- **✨ Define the Worker connection wire contract (2026-12-12)**: `864eed83e5abb2f7b74300bddbecd269f2793fa4`
- **✨ Share server failure guidance across client surfaces (2026-12-12)**: `0680759343d78ee1349850a88b845cd7f098b208`
- **✨ Preserve the command identity when retrying Run starts (2026-12-12)**: `ae94ef421fb354dc3be875b4f2b80750a5d2a8b9`
- **🐛 Retry transient handshakes within the original deadline (2026-12-12)**: `e6ba741f86cdfaee909d7344f0067e9ff8dceedc`
- **✨ Resolve the full verification suite for fallback checks (2026-12-12)**: `ae0fc71d39d975516b3f97debf3cbb8e81859040`
- **✨ Resolve display preferences before operational configuration (2026-12-12)**: `054ccd0d95a3f46fcba03b913dcc1676f14aa0ee`
- **✨ Pass resolved settings to enabled Worker providers (2026-12-12)**: `24d8253cdbc02509fac063fed7fc3df8510a7eec`
- **✨ Load shared server settings and require explicit deployment files (2026-12-12)**: `917d7df4a58c617f7592dbea0db0f9995d8de3da`
- **✨ Define Worker plugin host services (2026-12-12)**: `f1d19c98a5ad4a816b5a39f81b3d6583b4b40e06`
- **🧱 Register the agent runtime crate and enforce its dependency boundary (2026-12-12)**: `a0ff5730751be5e2a1666badd40470a5469a2a99`
- **✨ Resolve shared settings with source precedence (2026-12-12)**: `6abe874f2edc0f602595baa95e062f7ffa127944`
- **📝 Use the deferred Delivery state in Worker acceptance (2026-12-12)**: `45d5209ec291ef2bc98de70c72d737cb7bed70a3`
- **📝 Align Worker connection with the host and client contracts (2026-12-12)**: `7cdd676be763d711072c01dbcfe18e8310336bf7`
- **📝 Reference the public plugin host services contract (2026-12-12)**: `5f65935654f300a4e6c3a88873d3ef1f8519e60f`
- **📝 Define the Worker contract for Member token issuance (2026-12-12)**: `e945b43afd14cf9783f56dba1775cb332c3520a0`
- **📝 Clarify Worker authority and delivery safeguards (2026-12-12)**: `4b2118a464ceeffc8fbd649ae9ac9c7cdff0766b`
- **📝 Specify how Workers connect to the server (2026-12-12)**: `f34dddbfac90b11abb8d988687378fe6713b0873`
- **📝 Document the localization dependency boundary (2026-12-12)**: `2aa2e2ccbd430fdcc6d59e33729dc6488ab1d29e`
- **🧱 Register the server client and enforce its dependency boundary (2026-12-12)**: `681f8966e7bb1d66819f16da3bfbb9f890973cfc`
- **✨ Negotiate authenticated connections to the central server (2026-12-12)**: `fe3fd74e40301cc72c9b3e33a44541d589a35aa7`
- **🐛 Preserve literal values in localized messages (2026-12-12)**: `1e53a3767b647bdaf97f405c6e0524d1e9653a3a`
- **✨ Add Fluent rendering and language resolution (2026-12-12)**: `580d682d95189b1ae025c78f055daad189ab5e8b`
- **📝 Clarify guarded plugin delivery and Herdr eligibility (2026-12-12)**: `957f89cc4e221c09de049ced1530556798682683`
- **📝 Specify Worker plugin host services (2026-12-12)**: `2e1b8e06f157696130082fa90b68c2f2fded603a`
- **✨ Load user and repository configuration files (2026-12-12)**: `1de00eb14fd35ad7dbd8ba8c9b6f9eedbe38fa6f`
- **📝 Scope Herdr route eligibility to deployment policy (2026-12-12)**: `d3b00bbad6f5696e5f75ff6f5f39440d188e95b0`
- **📝 Align agent runtime definitions with shared contracts (2026-12-12)**: `6e4eed970dea5c45bf23523401a9fe24b3e861fc`
- **📝 Define ordered native routes and runtime aliases (2026-12-12)**: `caa02027e4796a8003ced6dea1c14f98ca323d19`
- **📝 Clarify the plugin contract rename prerequisite (2026-12-12)**: `c0f30b19215b8df60435cc1f0512cc84305d1fe5`
- **📝 Use live capabilities to choose agent delivery (2026-12-12)**: `79c0457293b01255e4a26cded313e4da2b9bfe03`
- **📝 Clarify where agent model selection belongs (2026-12-12)**: `c49d9ab466b8af26869e3381017c2e592452e674`
- **📝 Record the bundled agent runtime definition decision (2026-12-12)**: `60848875c66125f4f8e45c566d48fbb594c0599a`
- **📝 Recover rejected Member tokens through the Worker (2026-12-12)**: `e3161240e88ae9d316f6b02091607296351e6c36`
- **📝 Separate Member credentials and classify rejected client calls (2026-12-12)**: `95ce70e32a1137e95223fddccb4bb9ffd2444e28`
- **📝 Align server client settings and errors with shared contracts (2026-12-12)**: `d32e4e768e26c609ab159638d2fc02dfb1310ef7`
- **📝 Distinguish client transport failures by exit status (2026-12-12)**: `b027e50d92404bfdb83b53f8403d4e7ce9a5ed8c`
- **📝 Preserve the Run lifecycle command conflict status (2026-12-12)**: `e14471eb586c860f262a8d9ac312abc7042d872a`
- **📝 Preserve mutation safety across transport failures (2026-12-12)**: `e6c1c6986d0b19da77b2f2ca0a77d4e1a081cef8`
- **📝 Distinguish operator and coordinator credentials for Run commands (2026-12-12)**: `b4ecf1658d51da6c26944ba0b482a0e4445211a2`
- **📝 Use the shared server client for picker observations (2026-12-12)**: `b1d1c3c0ff6564ea6f3544a3bb9c1b276633db45`
- **📝 Align server client settings and connection rules (2026-12-12)**: `da5870f873514e374ae25186180e1b925bba53a9`
- **📝 Align client retries with caller-owned command IDs (2026-12-12)**: `41ea46c657c0f31ee2a2bca04c17bc93e09b5fd0`
- **📝 Specify client configuration boundaries and latency checks (2026-12-12)**: `3a11cc8a721db6cb831a8390d3746fac636e2bc9`
- **📝 Define shared server connections, enrollment, and retries (2026-12-12)**: `54fe87895c3fb270d9687ca0b32c152357184cd8`
- **📝 Align localization with shared language settings (2026-12-12)**: `20d4aa91129f4e49e11edbdc8aafb4f52f3725bc`
- **📝 Define plugin access and guidance compatibility (2026-12-12)**: `5b0f9ee6d43e255688bd2b1bc918560bce86b674`
- **📝 Keep the product catalog with the rendering clients (2026-12-12)**: `6695b7d484edcde09487ac87e65992cb88f69f3c`
- **📝 Reference the public plugin contracts for localization (2026-12-12)**: `bb5656d71d52f0fddd79e9fdf732c156ac30ddfb`
- **📝 Use the shared display preference contract (2026-12-12)**: `89e61c1575e7f39419448c40f9d97a4282cd5525`
- **📝 Align localization with lifecycle and delivery contracts (2026-12-12)**: `9ccc1282bde19e9448a63cc4bf6296d96d7a1ae2`
- **📝 Define localization behavior across ledger versions (2026-12-12)**: `18541c29a74401327be53ad4cbd47e1a8767cfcb`
- **📝 Localize delivery deferrals and recorded actors (2026-12-12)**: `d370c99a008511bbfe863e0ce292399cebae2c6d`
- **📝 Render Member guidance in the Worker (2026-12-12)**: `5605e2cf7f5fd8b3dec53fbd050efd6826eec2fd`
- **📝 Pass display preferences through the CLI boundary (2026-12-12)**: `8b7f1ade82a2a45c6696d9ee11bf8e9fde079d61`
- **📝 Keep repository schema ownership in shared configuration (2026-12-12)**: `d185a15c87ede90a49d5bc24f22eeae90ab6b320`
- **📝 Clarify localization dependencies and configuration boundaries (2026-12-12)**: `8c2fd744b9748407b23a7c5fc83e5d3ba7e2d1a9`
- **📝 Name the repository communication and artifact language keys (2026-12-12)**: `9835f2113a6581f8b6c5e20b6ee7e138df2c892f`
- **📝 Separate display language from repository language policies (2026-12-12)**: `b141248d52c58c92e0f1f4b0cb767df7f378c486`
- **📝 Use the renamed public plugin crate in the localization design (2026-12-12)**: `a9257d5f3910e3605c976925d10b26ff00a739a2`
- **📝 Separate reusable messages and localization from domain adapters (2026-12-12)**: `5ba7460ad68659d361286bce35a840805b726c42`
- **📝 Keep help available when language settings cannot load (2026-12-12)**: `8609d641341d3734d990124cb4e81dd05ab3c57a`
- **📝 Specify platform language preferences and Fluent checks (2026-12-12)**: `2a436069af861da77e81ba081cc0729d04615409`
- **📝 Define the plugin localization boundary (2026-12-12)**: `3905291d1fb6d66c0af3b33053ae4e5700290e66`
- **📝 Share Fluent messages with the Topcoat Web UI (2026-12-12)**: `b2c89f9e27bf6247a1c7a8f55e54e0318f939fa5`
- **📝 Specify locale-independent server error details (2026-12-12)**: `9e5bb3123c6bfbbfd871e0ba85d88e9bdc92860a`
- **📝 Define English and Japanese message localization (2026-12-12)**: `f3256e3bbf289a4c935718827608fb03a246a717`
- **📝 Clarify configuration sources and Formation acceptance (2026-12-12)**: `439e84132715c75a61a5e2fa790f1a3753aa2d55`
- **📝 Define shared configuration for azami clients and repositories (2026-12-12)**: `7dd268527990bd1283103f4b0f4de29f197f3c41`
- **📝 Specify Run actor identity and cleanup behavior (2026-12-12)**: `f735986c42050c5a337fe23357b9492d629f1ed4`
- **📝 Preserve candidate history and identify Run actors (2026-12-12)**: `d840b4ab399101610f2e5eb6fb70931551d90402`
- **📝 Clarify who acts as a Run operator (2026-12-12)**: `8568580333e343bb25fa276a0a22875ca54d4d47`
- **📝 Define repository acceptance and integration settings (2026-12-12)**: `24647e661b391c5ab827f4c30c236fe7d3512a94`
- **📝 Define integration events and Git ancestry checks (2026-12-12)**: `d6d483cae0af394903e3829c4ee1cb7a8f952cac`
- **📝 Align repository policy and integration documentation (2026-12-12)**: `2a96e6b0cd4beb8e7dffc7262cfe5d90ee4da860`
- **📝 Define separate responsibilities for Formation and integration (2026-12-12)**: `b61f466b1c876a26bf0597d44f3f5fe16a9dd23b`
