cli-about = Coordinate coding agents in formations.
worker-member-guidance = Follow the instructions for your { $role } role.
worker-task-delivery =
    Task { $task }{ $scope }
    Report (stdin): { $command }
    Scope and acceptance: { $task_list } --json
    For updates, replace result with progress and keep working in this turn while you can.
    Submit a Result only when every acceptance criterion is met.
    If blocked on a reply or signal, or after sending your Result, end your turn. Wait for the reply, signal, or next Task without sleeping or polling.

cli-command-config = Inspect shared configuration.
cli-command-config-show = Show effective public settings and their sources.
    This command explains local CLI settings and repository policy. To trace a Worker or Member provider socket, check AZAMI_WORKER_PROVIDER_SOCKET and the Worker's deployment file. See the configuration guide for the socket lookup order.
    Set client.unary_deadline_ms in the user or system configuration to override the unary deadline. Defaults are 30 seconds for replayable calls and 10 seconds for other calls.
cli-command-server = Start the central server.
cli-command-worker = Start the enrolled Node Worker.
cli-command-node = Enroll this machine and manage its local Worker service.
cli-command-node-add = Register at SERVER and set up the Worker login service.
cli-command-node-show = Inspect the owned login service, process, and logs.
cli-command-node-delete = Remove the Worker login service and the local Node credential.
cli-command-server-node = Manage Node enrollment through the private local socket.
cli-command-server-node-list = List active Nodes and open enrollment requests.
cli-command-server-node-add = Review and approve a registration from a verified device.
cli-command-server-node-delete = Revoke a Node enrolled with this Server.
cli-command-server-node-cancel = Cancel a pending or approved enrollment attempt.
cli-option-server-node-delete-all = Reset the enrollment registry while the Server is in backup recovery mode.
cli-command-worker-stop = Gracefully stop the owned login service.
cli-command-install = Install local agent integrations.
cli-command-uninstall = Remove local agent integrations.
cli-command-uninstall-hooks = Remove Azami delivery receipt hooks for Claude Code and Codex.
cli-command-hooks = Manage local agent receipt hooks.
cli-command-help = Print help for a command.
cli-option-lang = Select the display language. Place this option immediately after azami.
cli-option-config = Read server settings from this TOML file.
cli-option-worker-config = Read Worker deployment settings from this TOML file.
cli-option-listen = Override the configured API listener address.
cli-option-bind-address = Override the API bind address while preserving the configured port.
cli-option-help = Print help.
cli-option-version = Print the version.
cli-option-subcommand = Command to show help for.
cli-command-task = Give a Member work, read reports, close a Task, or cancel it.
cli-command-report = Record progress or a result for a Task.
cli-command-close = Accept the result and close a Task.
cli-command-cancel = Cancel an open Task and schedule a notice. This does not stop tools or guarantee immediate attention.
cli-command-reports = Read one page of reports for a Task.
cli-option-page-token = Continue with a token returned by the previous page.
cli-task-reports-empty = No reports recorded.
cli-task-report-kind-progress = progress
cli-task-report-kind-result = result
cli-task-report-kind-unknown = unknown type
cli-task-report-no-body = Report body is unavailable.
cli-task-reports-more = Continue with --page-token={ $token }.
cli-option-close-command-id = Choose a command ID, for example --command-id close-review-1. { -cli-command-id-recovery }
cli-task-closed = Closed Task { $id } (command { $command }).
cli-task-closed-short = Closed Task { $id }.
cli-option-cancel-command-id = Choose a command ID. { -cli-command-id-recovery }
cli-option-cancel-reason = Optionally record why the Task is canceled.
cli-task-cancellation = Task { $id } canceled. Reason: { $reason }
cli-task-cancellation-no-reason = Task { $id } canceled. No reason recorded.
cli-task-canceled = Canceled Task { $id } (command { $command }).
cli-task-canceled-short = Canceled Task { $id }.
cli-error-ledger-contains-secret = Remove credentials from the input before writing it to the ledger.
cli-error-task-already-closed = This Task is already closed.
cli-error-task-not-found = This Task was not found in the selected Team.
cli-error-task-id-prefix-required = Include the task: prefix in the Task ID, for example task:example.
cli-error-task-result-required = The assigned Member must record a Result before you can close this Task. If no Result will follow, use the suggested task cancel command.
cli-option-as-member = Select the Member context verified by the local Worker.
cli-option-member = Select the target Member, not the acting seat.
cli-option-summary = Describe the work the receiving Member should do.
cli-option-touching = Allow edits to this repository-relative path. Repeat to add paths.
cli-option-acceptance = Optionally state what must be true before accepting the Result. Repeat --acceptance for each condition.
cli-option-task = Select the Task by its ID.
cli-option-task-reference = Select the Task by its full ID or eight hexadecimal digits.
cli-option-kind = Select progress or result. The report text is read from standard input.
cli-option-task-wait-after = Resume with next_cursor and keep the same --progress setting. Without Task IDs, the wait skips Results it already returned. Use --after=0 to start from the beginning.
cli-option-task-wait-timeout = Set the overall deadline in seconds. Canceled Tasks without Reports can time out.
cli-option-task-wait-progress = Also return on unseen Progress. Task completion is separate.
cli-option-task-read-history = Read Report history in Ledger order.
cli-option-after = Continue after the sequence returned by the previous page.
cli-option-task-list-after = Continue with the cursor returned by the previous page for the same seat.
cli-option-task-list-all = Include closed and canceled Tasks with cancellation and Delivery history.
cli-error-hook-install-unsupported = Receipt hooks are unavailable on Windows.
cli-error-hook-install-failed = Could not safely update the Claude Code or Codex hook settings.
cli-error-hook-install-partial = The Claude Code hook is configured. The Codex hook could not be installed.
cli-error-hook-uninstall-failed = Could not safely remove the Azami receipt hooks.
cli-error-hook-uninstall-partial = The Claude Code receipt hook was removed. The Codex receipt hook could not be removed.
cli-error-hook-json = { $provider } is not valid JSON (line { $line }, column { $column }). Fix the settings, then repeat the hooks command.
cli-error-hook-structure = { $provider } has an invalid or ambiguous hook configuration. Inspect its hook entries before retrying.
cli-error-hook-permission = Permission denied for { $provider }. Check access to the settings file and its directory.
cli-error-hook-read = Could not read { $provider }. Check that the settings path is a readable regular file.
cli-error-hook-write = Could not write { $provider }. Check the settings directory before retrying.
cli-error-hook-locked = Another process holds the lock for { $provider }. Wait for the other edit to finish before retrying.
cli-error-hook-changed = { $provider } changed during the edit. Review the current settings before retrying.
cli-error-hook-settings-conflict = The hook settings changed or another writer is updating them. Retry after the other update finishes.
cli-error-hook-settings-conflict-partial = The Claude Code settings were updated.
cli-warning-unverified-legacy-receipt-hook = An unverified legacy receipt hook was kept in { $path }. If it belongs to Azami, run the command with the original Azami executable or review the hook before removing it manually.
cli-error-report-input = The Report body on standard input is empty or contains only whitespace. Supply nonempty UTF-8 text.
cli-error-report-input-unreadable = Could not read the Report body from standard input. Check that the input file or pipe is readable, then submit the Report again.
cli-error-report-input-encoding = The Report body on standard input is not valid UTF-8. Convert it to UTF-8, then submit the Report again.
cli-assigned = Recorded Task { $id } (command { $command }).
cli-assigned-short = Recorded Task { $id }.
cli-task-create-queued = Delivery was queued for the Worker. Check Team status for a Receipt.
cli-task-create-deferred = The Task has not been delivered yet: { cli-delivery-reason }.
cli-task-create-worker-ended = Delivery not confirmed: the reserved Worker connection ended.
cli-task-create-deferral-unconfirmed = Delivery not confirmed: { cli-delivery-reason }, and the Server could not confirm recording the deferral.
cli-task-create-reoffer-unconfirmed = Delivery not confirmed: the Server could not confirm a new reservation for this recorded Task.
cli-task-create-not-confirmed = This reply does not confirm Delivery. Check Team status for current evidence.
cli-task-create-retry-guidance = Inspect the existing Task before retrying. The same Command ID and inputs refer to this Task and may reoffer eligible Delivery.
cli-reported = Recorded Report { $id } (command { $command }).
cli-reported-short = Recorded Report { $id }.
cli-report-notification-waiting = Notification waiting at recording.
cli-report-notification-not-registered = No notification was registered because no Coordinator was seated.
cli-report-notification-not-confirmed = Notification not confirmed by this response. Use Task history to verify the recorded Report.
cli-inbox-more = Continue with { $command }.
cli-task-list-open = Open
cli-task-list-result = Result submitted
cli-task-list-closed = Closed
cli-task-list-canceled = Canceled
cli-task-list-empty = No open Tasks.
cli-task-list-continuation-empty = No open Tasks after this cursor. Remove --after to start from the beginning.
cli-task-list-history = Use --all to include closed and canceled Tasks.
cli-inbox-allowed-paths = Allowed paths:
cli-inbox-acceptance = Acceptance criteria:
cli-command-status = Inspect the current state of a Team.
cli-next-delivery-input-retry-in = Wait about { $seconds } s, then run the same command again.
cli-next-delivery-input-retry-now = You can run the same command again now.
cli-next-delivery-input-abandon-now = The Server can record the unknown outcome on its next maintenance pass.
cli-next-delivery-input-abandon-in = The Server can record the unknown outcome after about { $seconds } s.
cli-error-input-blocks-mutation = A Delivery still has an unknown input outcome. Check Team status first. The Server records an unknown outcome after the input reservation and grace period expire.
cli-receipt-stage = { $stage ->
    [sent] sent
    [received] received
    [turn_started] turn started
   *[other] unknown stage
    }
cli-receipt-source = { $source ->
    [server] Server
    [worker] Worker
    [agent_hook] agent hook
   *[other] unknown source
    }
cli-delivery-receipt = Receipt { $event } for Delivery { $delivery }: { cli-receipt-stage } ({ cli-receipt-source }).
cli-status-late-receipt = Receipt { $event } for Delivery { $delivery } was recorded after Team end: { cli-receipt-stage } ({ cli-receipt-source }).
cli-delivery-reason = { $reason ->
    [input_outcome_unknown] the input outcome is unknown
    [invalid_identity] the information identifying the original delivery is invalid
    [unsupported_runtime] Azami cannot send input directly to this agent runtime
    [native_route_unavailable] the agent is temporarily unavailable for direct input
    [checking_native_route] checking whether the agent can receive input before sending
    [task_or_destination_changed] the Task or destination no longer permits automatic recovery
    [non_submission_unproven] non-submission has not been proven
    [awaiting_handoff] waiting for handoff evidence
    [receipt_recorded] matching handoff evidence is recorded
    [recovery_unavailable] required Worker or Ledger reader support is unavailable
    [worker_unavailable] the Worker is unavailable
    [worker_offline] the destination Worker is disconnected
    [worker_maintenance] the Worker paused delivery for maintenance
    [worker_incompatible] the connected Worker lacks delivery support
    [native_executable_missing] the Worker could not find the Codex executable on its PATH
    [native_agent_unsupported] Azami does not support direct input to the destination agent
    [codex_thread_missing] the Worker could not find the pane thread in its Codex store
    [native_socket_missing] there is no input socket for the destination conversation
    [binding_changed] the agent conversation assigned to the seat changed
    [awaiting_first_turn] the recipient has a seat and its conversation has not started
    [no_eligible_native_route] the Worker found no safe way to send input to the intended conversation
    [observation_unavailable] the pane observation is unavailable
    [payload_too_large] the rendered message exceeds the Codex queue limit
    [worker_at_capacity] the Worker delivery queue is full
    [operator_reported_unknown_outcome] the Operator recorded an unknown input outcome
    [coordinator_reported_unknown_outcome] the coordinator recorded an unknown input outcome
    [unspecified] the input outcome was recorded as unknown
   *[other] the reason is unknown
    }
cli-delivery-route = { $route ->
    [session_queue] session queue
    [session_socket] session socket
   *[other] unknown route
    }
cli-delivery-non-submission-reason = { $reason ->
    [deadline_expired] the input deadline expired
    [session_mismatch] the session did not match
    [rejected_before_input] the attempt failed before input was sent to the agent
    [unavailable] the route was unavailable
   *[other] the reason is unknown
    }
cli-delivery-pending = Delivery { $delivery } for Task { $assignment } is pending: { cli-delivery-reason }.
cli-delivery-pending-guidance =
    If the target is a Claude Code pane, approve the original message once while it is held. If the message is gone, the approval dialog may have expired (5 minutes by default).
    Wait for confirmation before resending. If the reservation and grace period expire without confirmation, the Server records an unknown outcome.
    Before starting work manually, check whether it has already started in the target pane. If work is still needed, the Assignee can read the same Task with azami task list, do the work manually, and submit azami task write.
cli-delivery-deferred = Delivery { $delivery } for Task { $assignment } was deferred: { cli-delivery-reason }.
cli-delivery-check-native-route = Use { $command } to check the target pane and the agent conversation open there. Check the Worker log to learn why input could not be sent.
cli-delivery-check-observation = Check the Worker observation of the intended target with { $command }. If the observation is missing or stale, check the running agent and its Worker connection.
cli-delivery-payload-size-guidance = The assignee can read the original Task with azami task list. Shorten the body for future handoffs.
cli-delivery-payload-size-task-list = See { $command } for Task list usage.
cli-delivery-abandoned = Input for Delivery { $delivery } (Task { $assignment }) was abandoned: { cli-delivery-reason }. Recorded explanation: { $detail }
cli-delivery-non-submission = Route: { cli-delivery-route }. Input was not submitted because { cli-delivery-non-submission-reason }.
cli-command-start = Start a Team with its initial seating.
cli-command-seat = Apply one seating plan to a Team.
cli-command-end = End a Team that satisfies the closure conditions.
cli-option-formation = Read the Formation definition from this TOML file.
cli-option-seats = Seat a Member in a Role using an exact, unique current pane label. Repeat for each addition.
cli-option-vacate = Vacate the current Member of a Role. Repeat for each removal.
cli-option-reseat = Move the current Member and session to another Role. Repeat in one plan to swap Roles.
cli-option-run = Select the Team by its immutable ID.
-cli-command-id-recovery = To recover an unknown result, check recorded state first. If you can retry, repeat the command with the same ID and inputs.
cli-option-command-id = Choose a command ID, for example --command-id review-1. { -cli-command-id-recovery }
cli-option-task-create-member = Select a recipient by Role or Member ID. Omit it when exactly one other Member is seated. Use id=MEMBER_ID for an exact Member ID.
cli-option-task-create-command-id = { cli-option-command-id } Use only the original Command ID to look up a prior write without creating a Task. Use --team only to select the Team.
cli-heading-usage = Usage
cli-heading-commands = Commands
cli-heading-arguments = Arguments
cli-heading-options = Options
cli-example =
    Getting started (help shows required settings and arguments):
      azami server start --help
      azami setup --help
      azami worker start --help
      azami pane list --help
      azami team create --help
      azami task create --help
    For agent setup and seating, see docs/getting-started.md.
cli-example-task-create =
    Examples:
      azami task create member-2 \
        --summary "Review the patch" --acceptance "Review every changed file" \
        --acceptance "Report findings"
cli-example-status = Example: azami team show


cli-option-json = Write command results and diagnostics as JSON.
cli-error-invalid-arguments = Invalid command-line arguments.
cli-error-managed-codex-profile = Codex App Server does not support named profiles. For managed Codex, pass the settings you need with -c key=value. To keep the named profile, open codex with the same arguments and take a seat. Messages sent while Codex is working enter the next turn in that window.
cli-error-invalid-task-list-cursor = Use a Task list cursor from this seat with an explicit --team, or read again from the beginning.
cli-error-invalid-task-report-page-token = Cannot continue reading reports. The page token is invalid for this Task. Use the command below to read the first page.
cli-error-invalid-task-command-id = The Task command ID must contain a non-whitespace character and must not contain control characters.
cli-error-server-enrollment-admin-busy = Another Server is already running. Check it with azami server show before starting another one.
cli-error-server-failed = The server command failed. Check the server log and reuse the same server settings when following the next command.
-cli-server-repeat-environment = Execute it from the same working directory with the original server environment, including AZAMI_DATABASE_URL if it was set.
-cli-server-check-ready-location = Have the Operator run azami server show where the target server is running (inside its container, if applicable), using the server’s effective configuration and health port.
-cli-ledger-deployment-source = Check the effective database_url in the server deployment file selected by --config or AZAMI_CONFIG, and any AZAMI_DATABASE_URL override in the server environment.
cli-error-ledger-connect-invalid-configuration = The Ledger URL is invalid. { -cli-ledger-deployment-source }
cli-error-ledger-connect-network-unreachable = The Ledger endpoint is unreachable. Check the network and the host and port in database_url, then retry with the same server settings. { -cli-ledger-deployment-source } { -cli-server-repeat-environment }
cli-error-ledger-connect-name-resolution = The Ledger hostname could not be resolved. Check DNS and the host in database_url. { -cli-ledger-deployment-source }
cli-error-ledger-connect-tls-failed = The Ledger TLS connection failed. Check the certificate chain, hostname, and sslmode and sslrootcert in database_url. { -cli-ledger-deployment-source }
cli-error-ledger-connect-authentication-rejected = PostgreSQL rejected the Ledger credentials. Verify the username and password in database_url and check the database authentication rules. { -cli-ledger-deployment-source }
cli-error-ledger-connect-database-missing = The PostgreSQL Ledger database does not exist. Check the database name in database_url and create the database if necessary. { -cli-ledger-deployment-source }
cli-error-ledger-connect-timeout = The Ledger connection timed out. Check its availability and retry with the same server settings. { -cli-ledger-deployment-source } { -cli-server-repeat-environment }
cli-error-ledger-connect-busy = The Ledger is busy or locked. Wait for competing operations to finish, then retry with the same server settings. { -cli-ledger-deployment-source } { -cli-server-repeat-environment }
cli-error-ledger-connect-file-inaccessible = The SQLite Ledger file could not be opened. Check the file path in database_url and the permissions of the file and its parent directory. { -cli-ledger-deployment-source }
cli-error-ledger-connect-permission-denied = Access to the Ledger was denied. Check the database role privileges or the SQLite file permissions. { -cli-ledger-deployment-source }
cli-error-ledger-connect-unknown = The Ledger connection failed. Check database_url and the database service before retrying. { -cli-ledger-deployment-source }
cli-error-ledger-migration-required = The Ledger requires a migration. Back it up, then start the Server with the same settings. { -cli-server-repeat-environment }
cli-error-ledger-migration-timeout = The startup time budget was insufficient to complete the Ledger migration. Check database availability and wait for any operations holding Ledger locks to finish, then repeat the original command with the same server settings. { -cli-server-repeat-environment }
cli-error-ledger-migration-budget-insufficient = The migration plan's upper time bound exceeded the remaining startup time. Retry startup with the same server settings. { -cli-server-repeat-environment }
cli-error-ledger-generation-incompatible = This Azami Ledger is newer than this Server can open. Use a Server build that supports its migration history.
cli-error-ledger-metadata-invalid = The Ledger compatibility metadata is invalid. Follow the Ledger recovery procedure and verify the metadata before starting the Server again.
cli-error-ledger-history-invalid = This Azami Ledger has a migration history that does not match this Server build. Check the database setting and use the matching build, or restore a verified backup if the history is damaged.
cli-error-ledger-unrecognized = The selected database was not recognized as an Azami Ledger. Check the database setting and choose an empty destination if you intend to create a Ledger.
cli-error-ledger-migration-policy-missing = This release has a migration without a compatibility policy. Use a release that declares a policy for every migration before trying again.
cli-error-ledger-schema-incomplete = The Ledger schema is incomplete. Restore a verified complete Ledger backup before trying startup or migration again.
cli-error-ledger-migration-failed = The Ledger migration failed. Check database availability and follow the Ledger recovery procedure before starting the Server or migrating again.
cli-error-ledger-reader-registration-timeout = Ledger reader registration timed out after { $budget_seconds } seconds during { $stage }. If SQLite is busy, wait for the active transaction to finish, then retry with the same settings.
cli-error-readiness-check-failed = The readiness probe failed. Check the server log and try again.
cli-error-ledger-reader-lease-expired = The Ledger reader lease expired. { -cli-server-check-ready-location }
cli-error-ledger-reader-renewal-failed = Ledger reader renewal failed. { -cli-server-check-ready-location }
cli-error-readiness-ledger-reader-lease-expired = The server reports an expired Ledger reader lease.
cli-error-readiness-ledger-probe-timeout = The Ledger readiness query exceeded its deadline.
cli-error-readiness-ledger-probe-failed = The Ledger readiness query failed.
cli-error-readiness-draining = The server is draining.
cli-error-readiness-listener-unreachable = The readiness listener could not be reached. Check the target server environment and health port.
cli-service-readiness-ready = Server ready.
cli-service-server-configuration-valid = Server configuration is valid.
cli-error-server-configuration-invalid = Fix the Server configuration before starting it.
cli-service-connection-log-evidence = Check the Worker logs for worker_connection_lost and worker_reconnected. Match events to the same process and incident.
cli-error-readiness-starting = The server is starting. Wait for Server listening in the server log, then retry with the same settings.
cli-error-server-restart-unavailable = The running Server could not start the executable at its original location and is still serving. Restore an executable at that location or use the service manager or container runtime.
cli-error-worker-credential-store = The Worker credential store could not be accessed. Check the Worker account's HOME or XDG_DATA_HOME and ensure that the credential file and directory are owner-only.
cli-error-worker-enrollment-missing = No saved Worker enrollment is available. Use { -node-registration-command } SERVER under this account and ask the Server administrator to approve the Node.
cli-error-worker-saved-credential-rejected = Check that the Worker is using its enrollment origin. If the saved credential was revoked, use azami node delete and request a new enrollment with { -node-registration-command } SERVER.
cli-error-worker-credential-store-windows = The Worker credential store could not be accessed. Use the Windows account that enrolled the Worker, and check access to Windows Credential Manager and the protected directory under LOCALAPPDATA.
cli-error-worker-enrollment-missing-windows = No saved Worker enrollment is available. Use { -node-registration-command } SERVER under this Windows account and ask the Server administrator to approve the Node.
cli-error-worker-saved-credential-rejected-windows = Check that the Worker is using its enrollment origin. If the saved credential was revoked, use azami node delete and request a new enrollment with { -node-registration-command } SERVER.
cli-error-worker-receipt-socket-path-too-long = The Worker receipt socket path exceeds the Unix socket limit: { $path }. Use a shorter XDG_RUNTIME_DIR or unset it to use the default.
cli-error-service-receipt-socket-path-too-long = The saved Worker service receipt socket path exceeds the Unix socket limit: { $path }. Changing XDG_RUNTIME_DIR in this shell leaves the saved setting in place. Use azami node delete, then azami node add SERVER with a shorter XDG_RUNTIME_DIR.
cli-error-output-failed = The result could not be written. Check the output destination and inspect the command's effects before retrying.
cli-error-recorded-output = Result output failed. Use the command below to inspect the recorded change.
cli-error-invalid-team-directory-cursor = This Team page token is invalid for the current selection or filters. Repeat the same team list command without --page-token to start from the first page.
cli-error-report-body-too-large = The Report exceeds the 64 KiB limit. Shorten the text before submitting with the same Command ID.
cli-error-report-body-size = The Report is { $bytes } bytes. The limit is 64 KiB. Shorten the text before submitting with the same Command ID.
cli-error-report-input-over-limit = The Report exceeds 64 KiB. Shorten the text before submitting and reuse the Command ID if supplied.
cli-error-ledger-invalid-command = The Ledger rejected this Command as invalid. Check the command arguments and input before submitting again.
cli-error-ledger-invalid-event = The Ledger rejected an invalid Event. Inspect the current Team state and report the failure to the Operator before retrying.
cli-error-check-failed = The check finished with a failing result.
cli-error-timeout = Work timed out.
cli-error-resource-exhausted = Work stopped because resources were exhausted.
cli-error-invalid-configuration = The client settings are invalid.
cli-error-missing-formation-server-origin = Set server_url to the Formation server origin.
cli-error-member-preparation-timeout = Verifying the Member seat timed out before the binding could be confirmed. Check the current agent session and Worker connection, then run azami member show.
cli-member-no-pane = Azami could not identify the agent window for this command. If you already have a seat, retry from that seated conversation. In Codex, check that its shell preserves the window context. For a new Codex seat, run azami agent create codex. { -cli-codex-seating-terminal } To join an existing Team, ask its coordinator to seat your agent.
cli-member-no-pane-agy = Azami could not verify your Antigravity seat. If the command ran in the terminal sandbox, request it outside the sandbox through Antigravity's normal approval process. Wait for the user's decision if prompted. If it already ran outside the sandbox, check the seated window before retrying.
cli-read-unseated-window = This terminal has no verified Member seat for this read. Use a seated agent pane.
cli-member-observation-unavailable = Member seat verification stopped at observation because no current pane and agent session observation is available. For a managed Worker on this machine, run azami node show. For a manually started Worker, check its output. When observations return, retry the same command.
cli-member-observation-missing = The Worker observation could not verify the intended execution target. Check the active Worker with azami node show, then retry from the seated conversation. If this Codex window is showing a different conversation from the seat, exit Codex and reopen the seated conversation with azami agent create codex -- resume SESSION-ID.
cli-member-binding-changed = Member seat verification stopped because the observed binding changed during the check. Interact with the agent in that pane once, then run azami member show to verify your seat.
cli-member-caller-session-mismatch = Azami could not select your seat because your current session differs from the session the Worker observed. If this is the intended session, wait for the Worker to observe it again, then run azami member show. Otherwise ask a person to reopen the seated session.
cli-member-preparation-expired = Member credential exchange stopped because the verified preparation expired. Use azami member show to check your seat before issuing the command again.
cli-member-prepare-rpc-timeout = The client could not confirm the Member credential preparation response before the deadline. For a managed Worker, check azami node show. For a manually started Worker, check its output. Then run azami member show.
cli-member-exchange-rpc-timeout = The client could not confirm the Member credential exchange response before the deadline. For a managed Worker, check azami node show. For a manually started Worker, check its output. Then run azami member show.
cli-error-client-deadline-exceeded = The server call exceeded its deadline.
cli-error-client-unavailable = Cannot reach the Azami server, or it is temporarily unavailable.
cli-error-client-ledger-reader-unavailable = The server paused this request before processing because it could not confirm it can read the Ledger. Retry the same request once the server is ready. { -cli-server-check-ready-location }
cli-error-client-ledger-reader-deadline-exceeded = The server could not confirm Ledger read access before the request deadline. It refused the request before processing. Retry the same request once the server is ready. { -cli-server-check-ready-location }
cli-error-client-outcome-unknown = The server may have applied the command. Inspect its outcome.
cli-error-retry-same-command = The server may have recorded this write. Review the outcome with the inspection command. Repeat the same write with the retry command, against the original server as the same actor and with the same Command ID and inputs. The write will not be recorded twice.
cli-error-retry-same-command-stdin = The server may have recorded this write. Check the Task history with the inspection command. To repeat the write, use the retry command with the original text on standard input. Use the same server, actor, and Command ID. The write will not be recorded twice.
cli-error-report-retry-stdin = Retry from the currently seated conversation. Use the same Command ID and pass the original Report body on standard input. If the command shows TASK_ID, replace it with the ID from azami task list.
cli-error-client-endpoint-rejected = The server origin was rejected.
cli-error-client-tls-failed = The server TLS connection could not be verified. Check that the HTTPS hostname matches the certificate and that this account trusts its issuing CA. For a disposable local trial, set SSL_CERT_FILE to the absolute path of the trial CA PEM file.
cli-error-local-protected-state-unsupported = This operation requires protected local state. Use a Linux or macOS environment.
cli-error-client-authentication-failed = The Client or Worker credential could not be used.
cli-error-client-protocol-incompatible = The server and client could not negotiate a compatible protocol. Compare their versions and update through the original installation channel. Upgrade the Homebrew formula, replace the release archive, or rebuild from a compatible source tag.
cli-handshake-older = { $detail } is older. Replace it with a newer version. To check before updating, run the command below using that component’s executable. Supported communication versions are { $local } here and { $peer } on the Server.
cli-handshake-missing = This Server either does not support this feature or has disabled it in its settings ({ $detail }). Use the command below with the Server executable. Supported communication versions are { $local } here and { $peer } on the Server.
cli-handshake-unknown = Cannot tell which side is older. Use the command below on both sides. Supported communication versions here: { $local }. Versions reported by the Server: { $peer }.
cli-error-client-server-error-unknown = The server returned an unrecognized failure.
cli-error-client-member-credential-rejected = The Member seat could not be verified. Check the Worker connection and session binding, then run azami member show again.

cli-run-status = Team { $run } ({ $formation }) — { $ended ->
    [true] ended
   *[false] active
    }; seated Roles { $seats }, open Tasks { $assignments }, ledger sequence { $sequence }.
cli-run-started = Started Team { $run } (command { $command }).
cli-run-seated = Updated seating for Team { $run } (command { $command }).
cli-error-formation-file = The Formation TOML file could not be read.
cli-error-team-create-seats-without-formation = Use --formation with --seat, or create the Team first and add seats with member add --new-role.
cli-error-team-create-window-seated = This window is already seated on { $seats }. Open a new, unseated window and use the command below.
cli-error-invalid-seating-selection = The window name or ID was not found, or several windows have that name. Use azami pane list (with --node for another Node). If names overlap, rename the window on that Node.
cli-error-invalid-window-selection = { cli-error-invalid-seating-selection }
cli-error-member-delete-target-not-found = No seated Member in this Team matches { $target }. Use the suggested azami team show command and choose a current Member ID.
cli-error-invalid-initial-seating-selection = Select a unique current pane label for each initial seat. Use azami pane list from a registered Node to check labels. For a window on another Node, use its name.
cli-error-seat-write-outcome-unknown = The result of command { $command } is unknown. Check the Team and its seats with the suggested read command. If the change is absent, verify the windows before running the operation again.
cli-error-run-write-outcome-unknown = The server may have recorded command { $command }. Inspect the Team with the suggested team show command before submitting another write.
cli-error-task-create-reconcile = The server may have recorded command { $command }. Use azami task create --command-id with the original ID and no creation inputs to look it up. This creates no Task. If necessary, match command_id in azami --json task list --all. If the first page has no match and returns next_after, use --team and --after to check the next page.
cli-run-ended = Ended Team { $run } (command { $command }).
cli-error-run-end-outcome-unknown = The server may have ended the Team. Check it with the suggested team show command. If you repeat the close, use the original Command ID and authority.
cli-error-run-not-found = The Team does not exist. Verify the Team ID and server origin.
cli-error-run-actor-required = Use a credential authorized for this Team operation.
cli-error-run-ended = The Team has already ended.
cli-error-run-has-open-tasks = This Team has open Tasks. Use the suggested azami team show command. Use azami task close TASK --team TEAM for a recorded Result or azami task cancel TASK --team TEAM to stop unfinished work.
cli-error-delivery-input-unresolved = The outcome of the Delivery is unresolved. Check Team status for a matching Receipt and retry once the input is resolved. If the outcome is still unknown after the input reservation and grace period expire, the Server records it as unknown.
cli-error-delivery-input-lease-active = The Delivery input reservation and grace period are still in effect. The window may no longer be visible even if an earlier Worker can still use its input permit. A Server that has just observed the saved reservation waits the full period from that first check.
cli-error-delivery-input-already-admitted = An input permit has already been issued for this Delivery.
cli-error-delivery-invalid-transition = The current Delivery state does not allow this operation.
cli-error-ledger-command-conflict = This command ID belongs to different work. Verify the original operation before choosing a new ID.
cli-error-source-formation-mismatch = Use the source Team's Formation file with --formation. A follow-on Team must use the same Formation ID.
cli-error-ledger-event-kind-unavailable = The server cannot yet record this kind of Event. { -cli-server-check-ready-location }
cli-error-seating-plan-stale = The Team's seating changed. Use azami team show, check the current seats, and try again.
cli-error-seat-binding-changed = The pane binding changed. Refresh and confirm the seating plan.
cli-pane-waiting-for-conversation = Waiting for conversation
cli-error-seat-identity-pending = Azami could not verify the window for seating. Refresh the window list and check the window ID.
cli-error-selected-seat-identity-pending = Azami could not verify the windows for { $seats } (Role @ window). Use azami pane list and check the selected window IDs before trying again.
cli-error-target-session-ineligible = Select a target with a current session and confirm the plan.
cli-error-role-occupant-changed = The Member in that Role changed. Use azami team show to check the current Member ID before trying again.
cli-error-seating-window-occupied = Another Member already holds a seat in this window.
cli-error-seating-window-occupied-member = Member { $member } already holds a seat in this window. To keep their seat and Tasks after the old conversation ends, ask the seated coordinator to run member move with WINDOW replaced by the destination pane ID. To recover the coordinator’s own seat, run member move from the destination without WINDOW. To free a non-coordinator seat, close or cancel its open Tasks before running member delete.
cli-error-seating-plan-conflict = The selected seating changes overlap. Use azami team show and select each Member and Role only once.
cli-error-member-has-open-tasks = This Member has open Tasks. Use the suggested azami team show command. Use azami task close TASK --team TEAM for a recorded Result or azami task cancel TASK --team TEAM to stop unfinished work.
cli-error-member-delete-open-tasks-and-input = { cli-error-member-has-open-tasks } An input outcome is still unresolved. Wait for a Receipt or for the Server to record the outcome as unknown after the reservation and grace period.
cli-error-handover-set-changed = The Tasks to hand over changed. Refresh and confirm the seating plan.
cli-error-coordinator-role-required = The coordinator's Role must stay occupied. Use azami team show to see the coordinator. To end the whole Team once its Tasks are resolved, use azami team close TEAM.

cli-error-service-manager-unavailable = The login service manager is unavailable. Execute this command in your logged-in user session with its service manager available.

cli-error-service-worker-path-empty = The invoking PATH contains no usable absolute directories. To fix this, run azami node add SERVER from the terminal with the PATH you want the Worker to use.
cli-error-service-configuration-invalid = The service configuration is invalid. Check absolute executable, configuration, and runtime paths.

cli-error-service-definition-conflict = The service files or loaded job do not match the owned definition. Inspect them before making changes. If this service was installed with an older Worker start command, run azami node delete with the old executable, then azami node add SERVER with the new one. Do not edit the owned files to bypass this check.
cli-error-service-directory-writable = Other users can write to { $path }. Use chmod go-w on this directory. If this happened during registration, run the same azami node add command again after fixing the permissions.
cli-error-service-directory-not-private = The Worker state directory { $path } needs owner-only access. Set this directory to mode 0700 before retrying.
cli-error-service-configuration-ancestor-unsafe = Azami cannot trust the configuration directory ancestor { $path }. If the Worker unit is already registered, ask the administrator to check the existing path. If no unit is registered, set XDG_CONFIG_HOME to a trusted absolute directory you own.

cli-error-service-start-failed = The service did not start. Inspect its status and retained logs before retrying.

cli-error-service-stop-timeout = The Worker has not stopped within 30 seconds. No replacement was started and no force kill was sent.

cli-error-service-operation-failed = The service operation failed. Inspect its status and retained files before retrying.
cli-error-service-activation-busy = The Worker could not reach a safe point. Retry azami node add SERVER when it is ready.
cli-error-service-activation-target-changed = The installed Worker executable changed during activation. Check node show before retrying.
cli-error-service-activation-uncertain = The Worker switch could not be confirmed. Check azami node show. If the managed Worker protocol versions differ, switch builds with azami worker restart.
cli-error-service-activation-replacement-waiting = The previous Worker stopped sending messages. Delivery stays paused while the replacement checks that the server is ready.
cli-error-service-activation-replacement-unsupported = The server does not support safe Worker replacement. Check Worker status with azami node show.

cli-error-service-foreground-worker = A foreground Worker is running. Stop it yourself with Ctrl+C, then install or restart the login service.

cli-error-service-adapter-registration-unverified = Could not verify the terminal adapter registration. The saved settings were left unchanged. Check the registration and retry.
cli-error-service-provider-unavailable = The configured terminal adapter did not respond at its socket. Check its settings and start it before retrying, or disable the optional integration.
cli-error-service-provider-pane-unverified = The service could not verify this terminal at the selected adapter socket. Check the socket in the approved adapter settings, then run azami node add SERVER again. For an existing service, set the new socket in those settings and run azami worker restart.



cli-command-worker-restart = Gracefully stop and restart the owned login service. Restart after changing the Worker display name.


cli-service-plan = Worker login service plan:

cli-service-verified = The terminal adapter responded. This socket will be saved.

cli-service-selected = Selected build

cli-service-running = Running delivery Worker build

cli-service-supervisor-build = Supervisor build (retained until service restart)

cli-service-status = Worker status

cli-service-login = Starts after login. Does not respawn after a crash.

cli-service-absent = No login service is installed.

cli-service-unknown = unknown

cli-service-provider-wait = The configured terminal adapter is unavailable at the saved socket. Start the adapter at that socket, or set its new socket in the approved adapter settings and run azami worker restart. You can also disable the optional integration in those settings and restart the Worker.

cli-service-connection-unknown = Server connection is not observed by this command; inspect Worker diagnostics. A running process alone does not prove it is connected.

cli-service-next = Next

cli-service-logs = Logs

cli-service-executable = Executable

cli-service-config = Configuration

cli-service-workdir = Working directory

cli-service-default = default sources

cli-service-installed = Installed

cli-service-enabled = Enabled at login
cli-repair-missing = Required arguments are missing: { $arguments }.
cli-repair-command = Unknown command at argument { $position }.
cli-repair-option = Unknown argument at position { $position }.
cli-repair-value = An argument requires a valid value: { $arguments }.
cli-repair-integer = { $option } requires an integer from { $minimum } through { $maximum }.
cli-repair-equals = If the intended value begins with a hyphen, use equals syntax, for example { $option }='--example' (replace the example text with your actual text). Quoting a separate value is insufficient.
cli-repair-candidate = Did you mean { $candidate }?
cli-repair-remote-credential = The Server rejected the credentials. Check that this machine is set up for the intended Server.
cli-repair-missing-command = A required command or argument is missing. See the command help.

cli-repair-allowed-values = Allowed values: { $values }.

cli-worker-connected = Worker connected and running.
cli-worker-waiting = Worker is not connected yet. Retrying automatically.
cli-worker-interrupted = Worker connection interrupted. Waiting for a stable connection.
cli-worker-restored = Worker connection restored and running.
cli-worker-stopping = Stopping Worker...
cli-worker-keep-open = { " " }Keep this terminal open. Press Ctrl+C to stop.
cli-pane-seating-stale = Current seating cannot be confirmed from this stale observation. Check the Worker connection and inspect the intended pane, then refresh the pane list.
cli-pane-seating-unknown = Seating readiness and its reason cannot be determined from this observation. Inspect the intended pane, then refresh the pane list.
cli-pane-shared-server-disconnected = This window has no verified shared server connection. Reopen agy and resume the same conversation. Waiting work stays saved.

cli-error-worker-input-cancelled = Worker registration input was cancelled. Check the registration state before trying again.
cli-error-worker-input-failed = Could not read Worker registration input or restore terminal settings. Check the terminal and registration state before trying again.

cli-heading-advanced = Advanced
cli-command-pane = Inspect observed panes.
cli-command-list = List observed panes before choosing seats.
cli-command-server-start = Start the central server.
cli-command-server-stop = Stop the local Server after draining requests.
cli-command-server-restart = Restart the local Server with its original invocation.
cli-service-server-stop-requested = The local Server accepted the stop. Check its service status or logs for completion.
cli-service-server-restart-requested = The local Server accepted the restart. Use server show to check readiness.
cli-command-worker-start = Start the enrolled Node Worker. The optional [worker].display_name setting labels this Node in authorized seat views.
cli-worker-display-name-invalid = Worker display name ignored. Check [worker].display_name in the selected Worker configuration.
cli-command-server-show = Check loopback readiness or validate startup settings.
cli-command-check-config = Validate startup settings without starting the server.
cli-command-install-hooks = Install delivery receipt hooks for Claude Code and Codex.

cli-command-create = Give a Member a bounded Task.

cli-command-member = Show and manage Team membership.
cli-command-current = Discover active seats for the current local pane.
cli-member-current-empty = No active seat was found. Ask the coordinator to seat this agent and verify the seat from the agent window.
cli-member-seat-move-hint = If you reopened the conversation and the seat is still in the old window, see the azami member move instructions for restoring your seat. https://github.com/Miraius-LLC/azami/blob/develop/docs/seated-run-commands.md#restore-a-members-seat
cli-member-current-empty-terminal = { cli-member-current-empty } { cli-member-seat-move-hint }
cli-member-show-unseated = { cli-read-unseated-window } { cli-member-seat-move-hint }
cli-member-current-one = One active seat was found. Later operations verify the seat again.
cli-member-current-many = Several seats were found. Use --team for the intended Team and run from the intended pane.
cli-error-service-recovery-required = A file was preserved at { $path }. Safe removal or restoration could not be completed. Inspect the retained file and the original location before retrying.

cli-service-retained = Retained file

cli-service-linger = Optional startup without login (changes account-wide linger; run yourself)

cli-service-linux-login = Starts with the user manager; existing linger can allow startup without login. Does not respawn after a crash.
cli-error-task-wait-timeout = No matching report was observed before the deadline.
cli-task-wait-timeout-empty = The deadline passed. The last check found no readable open Tasks.
cli-task-wait-position-unsaved = Could not save the Report position. Continue with the displayed --after cursor, or set XDG_STATE_HOME to a safe absolute path outside HOME for automatic continuation.
cli-task-wait-timeout-open = The last check found open Tasks. No matching Report arrived before the timeout.
cli-task-wait-timeout-unchecked = The deadline passed before the open Tasks could be checked.
cli-task-wait-coordinator = Waiting without Task IDs requires the current coordinator seat. To wait from this seat, name a Task whose Reports you can read.
cli-task-wait-invalid-cursor = This cursor does not match the selected wait mode, Team, Member or Report filter. Use its original wait or restart without --after.
cli-task-wait-unsupported = This Server does not support waiting without Task IDs. Wait with explicit Task IDs or ask the Operator to update the Server.
cli-task-wait-review-and-close = After reviewing the Result, close the Task if appropriate.
cli-task-wait-read-on = To leave this Task open and read on, run the following command.
cli-error-task-wait-interrupted = Task report waiting was interrupted.
cli-task-wait-progress = progress (not completion)
cli-task-wait-remove-rejected = Remove the failed Task and use the next command to wait for the remaining Tasks.
cli-task-wait-last-rejected = The only requested Task failed. Select a readable Task before waiting again.
cli-task-wait-result = result
cli-command-skills = Manage bundled agent skills.
cli-command-skills-install = Install or update both role skills.
cli-command-skills-show = Inspect skill ownership and revisions.
cli-command-skills-uninstall = Remove unchanged owned skills.
cli-command-skills-read = Read bundled role guidance offline.
cli-option-agent = Select codex or claude; both role skills are included.

cli-skills-agent-required = No supported agent detected; select --agent codex or --agent claude.
cli-skills-home = Cannot find a usable home directory. Check your account and rerun the command.
cli-skills-layout = Unsupported skills layout at { $path }. Use separate standard folders or azami skills read. No layout was repaired.
cli-skills-codex-home = CODEX_HOME does not resolve to an existing directory. Set it to the Codex directory you intend to use, or unset it to use the default. Then run azami skills show.
cli-skills-codex-disabled = Codex configuration disables { $skill }. Review { $path } before installing, or read azami skills read.
cli-skills-codex-disabled-status = Disabled in Codex configuration at { $path }. Review the rule before installing for Codex.
cli-skills-codex-disabled-skipped = Skipping { $skill } for Codex. It is disabled at { $path }.
cli-skills-codex-config-ignored = Ignored invalid Codex skill settings in { $path }. Review the skills.config entries.
cli-skills-linked = The skills parent is a symbolic link: { $path }. Its target was not changed. Use separate standard folders, or read azami skills read.
cli-skills-recovery = Preserved interrupted or changed files at { $path }. Retry azami skills install. If still refused, save and move the indicated files aside before retrying.
cli-skills-duplicate = Duplicate skill discovery at { $path }; nothing was changed. Use separate standard folders or azami skills read.
cli-skills-conflict = Preserved foreign, edited or linked skill files at { $path }. To update, save and move the local files aside first.
cli-skills-busy = Another skills operation owns the lock at { $path }.
cli-skills-io = Could not complete the operation at { $path }; earlier destinations may have completed. Inspect skills show and retry skills install.
cli-skills-choose-role = Choose coordinator for coordination or member for bounded recipient work.
cli-skills-scope = Inspected standard personal folders and the current workspace, not future workspaces.
cli-skills-next = To install or update role guides, run azami skills install. Use a fresh session and explicitly invoke the role skill. Removing a skill leaves instructions already loaded in a conversation.
cli-skills-target = Install target
cli-skills-state-current = current
cli-skills-state-outdated = outdated
cli-skills-state-modified = modified
cli-skills-state-foreign = foreign
cli-skills-state-absent = absent
cli-skills-state-incomplete = incomplete

cli-skills-retained = Retained files (not loaded as skills; inspect before manual removal):

cli-skills-cross-device = Skills at { $path } are on a different filesystem from HOME backups. Cross-filesystem installation is unsupported; files were preserved. Use azami skills read.

cli-error-member-selection-no-match = No active seat matches. Use azami member show to check your seats. If retrying, confirm the original Team ID in the record and keep that Team on retry.
cli-error-member-pane-unseated = This pane has no active Member seat. Open a seated pane to act as a Member.
cli-error-member-selection-ambiguous = Several seats match. Use azami member show and choose the intended Team explicitly with --team.
cli-error-member-selection-candidates = Several seats match. Candidates include { $candidates }.
cli-error-positional-team-selection-candidates = Several seats match. Give the intended Team as a positional argument. Candidates include { $candidates }.

cli-member-added = Added { $count } Members.
cli-error-member-add-role-unavailable = That Role already has a Member. Use azami team show and choose a vacant Role.
cli-error-member-add-role-unknown = That Role does not exist in the selected Team. Use azami team show to check the Role name.
cli-error-member-add-mixed-modes = --new-role creates a Role. Positional ROLE[@LABEL] fill existing vacant Roles. Invoke the two modes separately.
cli-error-member-add-missing-target = Provide ROLE[@LABEL] as a positional argument to fill a vacant Role. Use --new-role ROLE[@LABEL] to create a Role and seat its first Member.

cli-option-add = Fill vacant Roles. Omit the window label when only one is eligible.

cli-service-codex = Codex executable (saved service environment)
cli-service-path-restart = Saved the new PATH. To apply it to the running Worker, run azami worker restart.
cli-service-path-next-start = Saved the new PATH. It will apply the next time the Worker starts.
cli-service-saved-path = Uses the saved PATH. To change it, run azami node add SERVER from the intended terminal.
cli-service-codex-unavailable = No usable Codex queue command was found in the saved PATH. Registration can continue. Codex windows opened as usual will not receive deliveries. On macOS and Linux, windows opened with azami agent create codex still will. Make codex and its dependencies available on PATH, then run azami node add SERVER.
cli-service-minimal-path = The saved PATH contains only system directories. To include tools installed elsewhere, run azami node add SERVER from the intended terminal.

cli-error-team-not-found = The Team does not exist. Verify the Team ID and server origin.

cli-error-team-actor-required = Use a credential authorized for this Team operation.
cli-error-task-read-actor-required = This seat cannot read the requested Task Reports. Ask the Task assignee or Team coordinator to run the command below from their seat and share the Report.

cli-error-team-ended = The Team has already ended.
cli-error-ledger-read = The server could not read the Team Ledger. Ask the Operator to check the storage connection. { -cli-server-check-ready-location }
cli-error-ledger-history-unreadable = The server could not reconstruct the Team from its recorded history. Ask the Operator to check the server logs before trying again. { -cli-server-check-ready-location }
cli-error-target-member-not-seated = The target has no usable seat. Check the Team before selecting a target again.
cli-error-target-seat-unavailable = That window has no usable Member seat. Use azami pane list to check the available windows before choosing a target.
cli-error-target-observation-stale = The window status has not refreshed yet. Wait for the Worker to refresh it before confirming a new selection.
cli-error-target-selection-changed = The selected window or session changed after it was observed. Refresh the Team and select the target again.
cli-error-worker-retirement-unsupported = The server or Worker generation cannot confirm safe retirement. Inspect Worker status before attempting replacement.
cli-error-worker-retirement-stale = The retirement request no longer matches the current Worker generation or pause. Inspect Worker status before attempting replacement.
cli-error-worker-retirement-pending = The server still has unresolved Delivery evidence, such as a pending Receipt. Inspect Worker status before attempting replacement.
cli-worker-retirement-not-paused = Could not confirm that the previous Worker paused delivery.
cli-worker-retirement-released = The previous Worker resumed delivery.

cli-error-team-has-open-tasks = { cli-error-run-has-open-tasks }

cli-run-members-self = Below: your own details only (summary scope is unchanged)
cli-run-members-all = Below: all seated Members in this Team
cli-run-members-unavailable = Member details are not shown here.
cli-run-members-role = Role
cli-run-members-unnamed-node = unnamed Node
cli-run-members-window = Window
cli-run-members-open = Open Task
cli-run-members-report = Last authored report
cli-run-members-observation = Observation
cli-run-members-codex-thread-missing = Delivery deferred. Check that the pane and Worker use the same Codex store.
cli-run-members-current = continuous
cli-run-members-stale = stale
cli-run-members-unknown = unknown
cli-run-members-no-observation = no observation
cli-run-members-received = receipt age
cli-run-members-compact-guidance = Observation does not prove work progressed or stopped.
cli-team-ended-receipt-history = Add --json for Receipt history.
cli-team-history = History: { $tasks } / { $receipts }
cli-run-members-closed = closed
cli-run-members-canceled = canceled
cli-run-members-cancellation = Last canceled
cli-run-members-guidance = Observations do not establish Task progress or stopping. Receipt age is not sample age. No report does not mean no question. Inspect the named window if reports do not explain it.
cli-run-members-template = Report template: replace TASK_ID with a complete ID above.
cli-run-members-state-open = open
cli-delivery-recovery-attempt = : Delivery { $delivery }, attempt { $attempt }
cli-delivery-recovery = Task { $task }{ $attempt }: { $state ->
    [pending] delivery is still unconfirmed
    [waiting] waiting for automatic recovery
    [retrying] retrying; handoff remains unconfirmed
    [recovered] handoff evidence recorded
    [blocked] recovery blocked; inspect the reason and read the original Task with azami task list
    [uncertain] input outcome unknown; inspect existing evidence without resending
   *[stopped] automatic recovery stopped
    }. Reason: { cli-delivery-reason } ({ $reason }). { $next }
cli-delivery-recovery-next = Next check (Unix ms; — means unscheduled): { $time }.
cli-delivery-recovery-capacity = Queued for automatic recovery.
cli-task-list-reported-input-unconfirmed = Task { $task }{ $attempt }: Report recorded (automatic input unconfirmed). Do not resend or enter the Task again.
cli-team-task-delivery-stopped = Task { $task }: Automatic delivery stopped.
cli-team-awaiting-handoff = Task { $task }: Awaiting handoff
cli-task-input-awaiting-confirmation = Task { $task }: Awaiting input confirmation
cli-task-input-outcome-unknown = Task { $task }: Input unconfirmed. A busy agent may start reading later. This status updates when reading is confirmed. No need to resend.
cli-recovery-more-in-task-list = See { $command } and follow its pagination cursor for more recovery details.

worker-task-cancellation = Canceled Task { $task }{ $scope }
    This Task is canceled. No further work or Report is requested for it. Authorized replacement work is unaffected. Read cancellation history: { $task_list } --all
    This notice does not stop running tools or roll back their effects. Reason:

cli-team-cancellation-undelivered = Cancellation notice for { $task }: { $state }. Check whether work stopped.
cli-cancellation-notice = Cancellation notice { $delivery } for { $task }: { $state }. This does not confirm that prior work stopped.

cli-cancellation-worker-unsupported = This Worker does not support cancellation notices. Update the Worker for future notices. This deferred notice will not be resent automatically. Check azami task list --all.

cli-error-task-selection-no-match = No open Task is assigned to this Member. Use azami task list and specify a Task ID.
cli-error-task-selection-ambiguous = Several open Tasks are assigned to this Member. Use azami task list and specify a Task ID.
cli-error-task-selection-candidates = Several open Tasks are assigned to you. specify a Task ID for the intended Task. Candidates include { $candidates }.
cli-error-task-full-id-required = The short Task reference is unavailable. Select the original Team or ask the sender which Team to use. Open its history with azami task list --team TEAM --all --json, and use the full Task ID.

cli-self-default = Omit selectors to use your own seat. For multiple seats, use --team; team list and pane list are exceptions.

cli-command-team = Manage a Team.

cli-command-team-create = Create a named Team with initial seating.
cli-example-team-create =
    From a verified, unseated agent window on an enrolled Worker, run azami team create example. Azami seats this window as lead.
    Use --formation FILE to define Roles in advance. Omit the coordinator's --seat to use this window; a --seat requires --formation.
    For a follow-on from an existing coordinator seat, use the source Team's Formation. Use 1–63 lowercase ASCII letters or digits with single hyphens between groups.

cli-command-team-show = Inspect Team state, including open Task IDs for each visible Member. Member seats show their Node IDs and any configured Worker display names.

cli-command-team-rename = Rename the Team from your verified seat or select it by name, eight-digit reference, or ID.
cli-command-team-close = Close a Team by name, eight-digit reference, or ID.
 Success confirms closure while withdrawal of old deliveries continues.

cli-command-team-list = List active same-owner Teams across machines.


cli-command-member-show = Use azami member show from a seated agent window to list your verified seats. To join an existing Team, ask its coordinator to seat your agent. Use coordinator to inspect the coordinator seat. Each visible seat shows its Node ID and any configured Worker display name.

cli-command-member-list = List Members. Use the Team argument to choose a Team explicitly and list its Message recipient IDs.
cli-member-message-recipients = Message recipients (Member | Role | Window)
cli-message-recipient-candidates = Available recipients (Member | Role)

cli-command-member-add = Fill vacant Roles or create Roles with --new-role. Use team show for vacant Roles from the Formation and later additions. Use pane list for window labels.

cli-command-member-delete = Remove explicit seats atomically and retain all records. Unfinished Tasks block removal. Never reuse retired Member IDs. Success confirms removal while withdrawal of old deliveries continues.

cli-command-member-move = Move a Member with MEMBER [PANE], where PANE is a name or ID, or move Members between Roles with MEMBER --role ROLE. Repeat one --role per Member for an atomic batch. Unfinished Tasks block Role changes.
cli-option-member-move-command-id = For a seat move or fresh launch, use the original Command ID only to look up the result. For a Role move, use the same ID and inputs to reconcile the batch.
cli-option-member-move-role = Destination Role. Repeat once per Member, in the same order.
cli-option-member-move-operator = Use explicit Operator authority for a Role move.
cli-option-fresh = Open and seat a fresh Claude Code conversation in an Azami-managed pane. Add the original Command ID to inspect a previous launch.

cli-command-task-create = Give a Member a bounded Task. Omit the recipient when exactly one other Member is seated. Put request details in --summary and leave standard input empty.

cli-command-task-write = Write progress or a Result from standard input. Omit the Task when you have exactly one open Task. With --command-id, specify the Task.

cli-command-task-read = Read the latest Report for a Task. With one open Task assigned to you, omit its ID. Use --history to page through all Reports.

cli-command-task-list =
    List open Tasks. Use --json for scope and acceptance.
    --all includes closed and canceled Tasks and Delivery history. Count distinct task_id values, since a Task can span rows.

cli-command-task-close = Close a Task with a Result. Omit the Task ID when exactly one Task is ready.

cli-command-task-cancel = Cancel an explicit Task with an optional reason.

cli-command-task-wait =
    If Reports arrive in your conversation, end your turn while waiting. Use azami task wait -p from a coordinator seat without direct delivery, or to wait in a script. It includes Tasks added while waiting. Add --team if needed.
    Name Task IDs to narrow the wait. Without -p, wait returns Results only. Repeat to resume when Azami can verify the last Report for the same seat and filter. Use --after=0 to start from the beginning, with or without Task IDs.
    Use task read to reread Reports or check uncertain delivery.

cli-example-member-add = Use azami pane list for window labels. A window marked ready can be added before its conversation starts. If the status is identity_pending, check that an agent is running in the window, then refresh the list.
cli-examples-member-add =
    Fill a vacant Role
      azami member add review@review-pane
    Create a Role and seat its first Member
      azami member add --new-role docs@docs-pane

cli-root-short =
    Human setup and maintenance: azami help setup
    Detailed help: azami --help
    Version: -v, --version

    For agents
      Coordinator: azami skills read coordinator
      Member: azami skills read member
      Seat unknown: azami member show
      Already loaded the relevant skill? You do not need to read it again.

cli-root-long =
    Use azami <object> --help for verb descriptions, targets and defaults.
    Human setup and maintenance: azami help setup
    Open Codex for seating with azami agent create codex. { -cli-codex-seating-terminal }

    Task reports
      task write requires --kind progress or --kind result; the body comes from stdin.
      Use progress for questions and blockers.
      task read reads report bodies. task list --json shows scope and acceptance. Use task list --all for cancellations.
    Work missing?
      Check task list → member show → team show for unread work and the seat.
      If a check is blocked, ask the coordinator; do not seek Operator credentials.
      If delivery remains unclear, ask a human for node show (help setup if unavailable).

    Options
      -h
          Show the short help for this command.
      --help
          Show detailed help for this command.
      -v, --version
          Show the build version. Use at the root, immediately after azami.
      --lang <LANGUAGE>
          Select display language. Only immediately after azami: azami --lang ja task --help.
      --json
          Use JSON for results/diagnostics. Available at the root or after subcommands;
          help stays text. Target selectors belong only to commands that accept them.

    References
      Configuration: $XDG_CONFIG_HOME/azami/config.toml (absolute XDG path), otherwise
          $HOME/.config/azami/config.toml; system: /etc/azami/config.toml. See docs/configuration.md.
      Worker logs: azami node show shows the platform's log command;
          macOS: ~/Library/Application Support/azami/org.azami.worker; Linux: user journal.
      Environment variables: docs/configuration.md and the shared-config key registry;
          use azami config show for effective public settings and sources. Never print tokens.

    For agents
      Coordinator: azami skills read coordinator
      Member: azami skills read member
      Seat unknown: azami member show
      Already loaded the relevant skill? You do not need to read it again.

cli-agent-footer =
    For agents
      Coordinator: azami skills read coordinator
      Member: azami skills read member
      Seat unknown: azami member show
      Already loaded the relevant skill? You do not need to read it again.

cli-error-explicit-team-seat-unavailable = No active seat matches. If the source Team ended, ask its administrator to inspect the record with { $command }. Keep the original Team on retry.

cli-error-missing-target = Provide a nonempty target using { $flag }.

cli-error-conflicting-target = The targets specified by position and { $flag } disagree.

cli-error-task-create-stdin-not-supported = Put Task details in --summary and leave standard input empty.

cli-option-team-create-name = A unique active Team name within its owner’s Teams.
cli-option-team-rename-name = The new Team name.
cli-option-team = Select an active Team by its exact name or select a Team by its immutable ID.


cli-error-reserved-member-id = Member IDs self and coordinator are reserved in any letter case. Choose another Member ID.

cli-option-operator = Use explicit Operator authority.
cli-option-node = Filter by immutable Node ID.
cli-repair-missing-subcommand = Choose a verb listed in this command’s help.

cli-root-shape = azami <object> <verb>
cli-details-team = Targets and authority: Reads use your verified seat or Node. Rename can use your unique seat. Close needs an explicit Team. Team list can filter by Node ID.
cli-details-member = Targets and authority: pass the target Member as a positional argument. Show defaults to your verified seats. --team narrows to one Team. Add can omit the Role when one vacant Role and one eligible window remain.
cli-details-task =
    Targets and authority: --team selects your verified seat's Team. List shows your assigned work. From a coordinator seat, list shows the Team's open Tasks, and wait without Task IDs watches all of them. Write and read can omit the Task ID only for one currently held open Task. Create can omit the recipient when exactly one other Member is seated. Close can omit a Task ID when one Result is ready. Cancel takes a Task ID.

    With task write --command-id, specify the Task.

    To read a Report that has already arrived, find its Task ID in the list, then use it as TASK:
      azami task list
      azami task read TASK
cli-details-message = Targets and authority: --team selects your verified sending or reading seat. Cross-Team writes address the other Team’s coordinator. Read is limited to Messages you sent or received.
cli-details-pane = Targets and authority: List agent windows visible to your verified seats or registered Node. --node filters by immutable Node ID.
cli-details-skills = Targets and authority: Use azami skills read ROLE for offline guidance and azami skills show to inspect local skills. See azami help setup for installation and removal.
cli-error-hook-ownership-conflict = Azami could not verify the existing receipt hook in { $path }. Review the entries there. Remove a stale entry only after confirming its purpose, then run azami hooks install again.
cli-error-service-executable-unavailable = The saved Worker executable is unavailable at { $path }. Restore an executable at that exact path, then retry azami node add SERVER. The registration and process were left as found.

cli-service-delivery-child = Worker delivery process PID
cli-service-activation-pending = A committed Worker activation is pending.
cli-service-receipt-intake-fault = The Worker host could not save a hook receipt.

cli-option-new-role = Create one new Role and seat its first Member. Omit the window label when only one is eligible.
cli-error-member-add-role-exists = That Role already exists. Choose a new Role ID, or use member add without --new-role for an existing vacant Role.
cli-team-added-roles = Added Roles: { $roles }
cli-team-vacant-roles = Vacant Roles: { $roles }

cli-error-worker-enrollment-busy = Another local enrollment or recovery is in progress. Wait for it to finish before trying again.
cli-option-replace = Explicitly replace an existing local Worker enrollment.
cli-worker-enrolled = Enrolled Worker Node { $node } for { $origin }.
cli-node-deleted = Removed the local Node credential and Worker login service. To register again, choose a Server and use azami node add.
    If you are uninstalling a mise installation, run azami hooks uninstall and azami skills uninstall first, then run mise unuse --global github:Miraius-LLC/azami to remove the global request and prune unused versions.
cli-service-server-node-revoked = Revoked the Node credential.
cli-service-server-node-recovery-guidance-unavailable = Could not read Team recovery guidance. Using the same configuration, check again with azami server node list.
cli-service-server-node-coordinator = Coordinator
cli-service-server-node-recovery-pending = Revoked, recovery pending
cli-service-server-node-recover-coordinators = To recover a coordinator seat, run its command from a new window on a Node registered with this same Server. Skip Teams that have already closed.
cli-hook-settings-updated = Installed the receipt hook in { $path }.
cli-hook-settings-current = The receipt hook is already configured in { $path }.

cli-service-admission-awaiting-child = Delivery is paused while the Worker starts.
cli-service-admission-connecting = Delivery is paused while the Worker connects to the server.
cli-service-admission-server-unavailable = Waiting for the server connection. Delivery stays paused while the Worker reconnects.
cli-service-admission-server-incompatible = Delivery is paused because the Worker and server do not share the required delivery or pane monitoring features. Check their versions and the Worker logs below.
cli-service-admission-preparing-observations = Delivery is paused while the Worker checks the available panes.
cli-service-admission-observation-failed = The Worker could not refresh its observations, so delivery remains paused. Check the running agents, the terminal adapter if configured, and the Worker logs below.
cli-service-admission-child-ready = Delivery is still paused while the service verifies Worker readiness.
cli-service-admission-origin-mismatch = Delivery is paused because the running Worker and the service are configured for different server addresses. Check the saved Worker configuration and the logs below.
cli-service-admission-retirement-unsupported = Delivery is paused. The server lacks the support needed for safe Worker replacement. Use the commands below to inspect the Worker logs.
cli-service-admission-retirement-check-waiting = The previous Worker stopped sending messages. The replacement is waiting for the server to confirm readiness.
cli-service-admission-receipt-failed = The service could not connect the Worker to its receipt store, so delivery remains paused. Check the Worker logs below.
cli-service-admission-open-not-sent = The service could not ask the Worker to enable delivery. Check the Worker logs below.
cli-service-admission-awaiting-confirmation = The service is waiting for the Worker to confirm that delivery can begin.
cli-service-admission-confirmation-timeout = The Worker did not confirm delivery readiness before the deadline. Delivery remains paused. Check the Worker logs below.
cli-service-admission-confirmation-failed = The Worker returned an invalid confirmation of delivery readiness. Delivery remains paused. Check the Worker logs below.
cli-service-admission-open = The Worker is ready to deliver messages.
cli-service-admission-child-disconnected = Delivery is paused because the service lost its connection to the Worker process. Check the Worker logs below.
cli-service-admission-child-recovery-failed = Delivery is stopped because automatic recovery of the Worker delivery process failed. Check the Worker logs and run azami worker restart.
cli-service-admission-child-recovery-exhausted = Delivery is stopped because the Worker delivery process exited again after its one automatic recovery attempt. Use azami worker restart to resume delivery.
cli-service-admission-activation-pending = Delivery is paused while the service verifies the switch to the replacement Worker.
cli-service-admission-stopping = Delivery is paused while the Worker service stops.

cli-delivery-check-worker = On the destination machine, inspect { $command } and its logs before taking further action.
cli-delivery-check-compatibility = On the destination machine, inspect { $command } and compare the Worker and server versions for delivery support.
cli-delivery-wait-maintenance = Wait for Worker maintenance to finish, then check the Task again. Azami retries when automatic recovery is available.
cli-delivery-wait-capacity = Leave the original delivery pending. Azami retries when capacity returns and automatic recovery is available.
cli-delivery-check-executable = On the destination machine, use { $command } to check whether the Worker can find Codex on its saved PATH.
cli-delivery-check-agent = Check the agent directly in the destination pane. On that machine, use { $command } to find the Worker logs.
cli-delivery-check-codex-store = On the destination machine, use { $command } to check which Codex executable the Worker uses. Start the pane with the same Codex store and confirm its seat.
cli-delivery-check-socket = On the destination machine, use { $command } to inspect the Worker logs and check that the destination session has opened its native socket.
cli-hook-settings-removed = { $provider }: Removed the managed receipt hook.
cli-hook-settings-absent = { $provider }: No managed receipt hook found.

cli-command-message = Exchange private text between verified Member seats.
cli-command-message-write = Send up to 16 KiB of UTF-8 text from standard input, or look up an earlier write.
cli-command-message-list = List sent Messages and delivery status. JSON: messages.
cli-option-message-list-undelivered = Show only Messages still waiting or with an unknown delivery outcome.
cli-command-message-read = Read the latest Message, a full ID, or --history. JSON: result.messages. Saved output can outlast the body on the Server.
cli-example-message-write =
    Coordinators can find other Team coordinators using the team_name or team_id column of azami team list.
    Pass the recipient Team name or ID as the positional argument. Use --team to select your source Team when you have more than one.
    Send: azami message write target < message.txt
    Use a Team ID for a saved address or a Team named coordinator or member: azami message write run:target < message.txt
    Send a new Message to a Role on the same Team: azami message write member lead < message.txt
    Reply to the sender shown by azami message read: azami message write member id=MEMBER_ID < reply.txt
    Use azami member list to find other recipient Roles and Member IDs.
    Check a previous write using its original source Team and Command ID.
    POSIX: azami message write --team=TEAM -c COMMAND </dev/null
    PowerShell: @() | azami message write --team=TEAM -c COMMAND
cli-example-message-read =
    Read from your seat: azami message read 1a2b3c4d
    Only coordinators can reply across Teams. Use the source Team ID shown on the left as the destination:
    azami message write run:original-source < reply.txt
    This addresses the Team's coordinator. For a same-Team reply, use the shown source Member ID with azami message write member id=MEMBER_ID < reply.txt.
cli-example-team-list-message =
    The team_name and team_id columns supply destinations for azami message write.
    An empty coordinator_node_id means the Team has no seated coordinator to receive a Message.
cli-option-message-read-history = Browse received Messages in newest-first order.
cli-option-message-destination = Choose a recipient Team name or ID, coordinator, or member followed by a Role or Member ID.
cli-option-message-member = Choose a recipient by Role or Member ID. Use id=MEMBER_ID to require an exact Member ID.
cli-option-message-id = Read one full Message ID or eight hex digits. Omit it to read the latest received Message.
cli-option-message-command-id = Look up an earlier write using its original Command ID and sender scope. For a recorded send, the original sender can also use eight hex digits. Omit the destination and leave standard input at the terminal or redirect it from the null device. To send a new Message, omit --command-id.
cli-message-lookup-with-write-input =
    The Message was not sent. --command-id is only for looking up an earlier write and cannot be combined with a destination or body input.
    To send the body, omit --command-id.
        azami message write DESTINATION --team=TEAM < message.txt
    To look up the earlier write from a POSIX shell, use its original Team and Command ID.
        azami message write --team=TEAM --command-id=COMMAND </dev/null
    In Windows PowerShell, use an empty pipeline.
        @() | azami message write --team=TEAM --command-id=COMMAND
cli-message-check-recipient-id-length = The supplied ID has { $digits } digits after the member- prefix. Automatically generated hexadecimal IDs have 64 digits, so check for a copying error with azami member list.
cli-message-invalid-destination = Use a Team name or Team ID as the destination. To address a Member, use member followed by the role, or member followed by id=MEMBER_ID.
cli-message-invalid-input = Check the destination and its required options. For a lookup, pass the original Team and Command ID with terminal or null-device standard input.
cli-message-body-blank = The Message body is blank. Supply nonblank UTF-8 text on standard input.
cli-message-body-too-large = The Message body exceeds 16 KiB. Shorten the UTF-8 text before sending.
cli-message-body-encoding = The Message body is not valid UTF-8. Convert it before sending.
cli-message-body-unreadable = Could not read the Message body. Check the file or pipe supplying standard input.
cli-message-secret = The Message matches a credential pattern. Remove the credential before sending.
cli-message-source-required = This command needs a verified Member seat in an active Team. Use a seated pane and specify the Team if several seats are available.
cli-message-destination-unavailable = The recipient may be missing, unseated, or in a closed or inaccessible Team. Check the current address within your authorized scope.
cli-message-cross-team-coordinator-required = Only coordinators can send Messages to another Team. Ask your own Team's coordinator to relay your Message.
cli-message-destination-changed = The pinned destination changed before the write. Check the current destination before deciding to send.
cli-message-team-address-advice = Ask your own Team's coordinator to contact another Team. You can message seated Members of your own Team directly.
cli-message-conflict = The Command ID conflicts with the recorded intent. Look up the original outcome.
cli-message-unknown = The server did not confirm whether the Message was recorded. Look up the outcome before deciding to send again.
cli-message-unavailable-outcome = The original outcome could not be verified. A commit is still possible. Confirm with the intended recipient through an authorized channel before deciding whether to send again.
cli-message-not-recorded = The Message was not recorded. Send it again.
cli-message-not-found = The requested Message is unavailable to this Member. Read the mailbox for the verified seat.
cli-message-lookup-full-id-required = The short reference cannot identify a recorded send. Use the full Command ID from the send result with the original Team.
cli-message-full-id-required = The short Message reference is unavailable. Select the original Team or ask the sender which Team to use. Open azami message read --team TEAM --history --json. Follow the page token if needed and use the full Message ID.
cli-message-page-invalid = This page token cannot be used for the current mailbox. Start again from the first page.
cli-message-rate-after = The write rate limit was reached before recording. Wait at least { $seconds } seconds before deciding whether to send again.
cli-message-rate = The write rate limit was reached before recording. Wait before deciding whether to send again.
cli-message-capacity = Capacity was exhausted before recording. Maintenance can free capacity for a new send.
cli-message-pending = The outcome is pending. The preparation has at most { $seconds } seconds remaining. Repeat the lookup.
cli-message-incompatible = This server does not support the Message operation. Check that the client and server releases match.
cli-message-lookup-connection = The lookup could not obtain a server reply. The write outcome is still unknown.
cli-message-connection = The operation could not obtain a valid server reply. Check the connection and command help.
cli-message-recorded = Recorded Message
cli-message-notice = Pane notice
cli-message-delivery-waiting = Waiting
cli-message-write-unconfirmed = Window delivery is unconfirmed.
cli-message-history-unconfirmed = Window delivery unconfirmed
cli-message-delivery-agent-unavailable = Azami could not verify the agent in the recipient's window.
cli-message-delivery-action-agent-unavailable = Azami will deliver the Message once it sees the agent is available again. Do not resend. Resending may deliver it twice. If it remains pending, check whether the agent is running in the recipient's window.
cli-message-delivery-worker-offline = The recipient's machine is offline. Delivery will resume when it connects.
cli-message-delivery-awaiting-confirmation = Awaiting confirmation
cli-message-delivery-handed-off = Handed off to the window
cli-message-delivery-codex-queued = Accepted into the Codex queue
cli-message-delivery-codex-awaiting-pickup = Waiting for the conversation to start reading it
cli-message-delivery-codex-queued-reason = Codex reads queued messages in order after its current work
cli-message-delivery-started = Started reading
cli-message-delivery-unknown = Unknown
cli-message-delivery-not-delivered = Not delivered
cli-message-sent-unsupported = This Server does not support listing sent Messages yet.
cli-message-sent-unconfirmed = Unconfirmed in this list
cli-message-sent-none = No matching sent Messages.
cli-message-sent-remaining = { $count } more undelivered recipients.
cli-message-recipient-can-read = The recipient can use azami message read from their verified seat until the body’s retention period ends. To check the notice, use the command below.
cli-message-none = No received Messages.
cli-message-expired = The server-managed Message body has expired.
cli-message-continue = Continue with
worker-team-message = Private Message · { $address }
    { $command }
cli-message-notice-pending = Waiting to notify the recipient.
cli-message-notice-capacity = Skipped because the notice queue is full.
cli-message-notice-expired = The notice expired.
cli-message-notice-suppressed = Skipped because the selected seat is no longer current.
cli-message-notice-deferred = The Worker could not submit the notice.
cli-message-notice-received = The Worker confirmed handoff.
cli-message-notice-turn-started = The pane reported that a turn started.
cli-message-notice-unknown = Native input was authorized and handoff is unconfirmed.
cli-message-notice-unavailable = No notice evidence is available.
cli-message-notice-short-pending = Pending
cli-message-notice-short-capacity = Queue full
cli-message-notice-short-expired = Expired
cli-message-notice-short-suppressed = Seat changed
cli-message-notice-short-deferred = Could not notify
cli-message-notice-short-received = Handed off
cli-message-notice-short-turn-started = Turn started
cli-message-notice-short-unknown = Unconfirmed
cli-message-notice-short-unavailable = No record
cli-message-notice-binding-changed = Held because the observed pane or session differs from the recipient’s seat.
cli-message-notice-observation-unavailable = Held while the recipient’s pane and session observation is unavailable.
cli-message-notice-retrying = Held until the Worker can retry the notice.
cli-message-notice-short-binding-changed = Held: seat changed
cli-message-notice-short-observation-unavailable = Held: observation unavailable
cli-message-notice-short-retrying = Held: retry pending
cli-message-notice-follow-up = Contact the recipient another way or ask their coordinator to check the seat with azami team show { $team }.
cli-message-body-missing = The ledger contains the Message record, but its body is missing before the retention deadline. Ask the Server operator to check the ledger and its backup.
cli-message-recorded-output = The Server recorded the Message, but its receipt could not be written to standard output. Use the lookup command to recover the receipt without sending again.
cli-error-invalid-team-selector = Use an exact active Team name or an immutable Team ID beginning with run:.
cli-error-team-create-inspect-owner = Check the original Team ID from a verified window on the Node that created it.
cli-error-team-name-invalid = Use 1 to 63 lowercase ASCII letters or digits with single hyphens between segments.
cli-error-team-name-conflict = An active Team in the current scope already uses that name. Choose a different name.
cli-error-team-name-not-found = No authorized active Team matches that reference. Check your Teams and use a listed name or ID.
cli-error-team-name-ambiguous = More than one authorized Team matches. Replace the positional target or --team value with one of these IDs. If both are present, make them agree or keep one.
cli-error-team-name-ambiguous-candidates = More than one authorized Team matches. Replace the positional target or --team value with one of these IDs. If both are present, make them agree or keep one. Candidates: { $candidates }
cli-error-team-target-id-required = The write was not submitted. To recover an earlier attempt, use its original Team ID and Command ID. If the original Team is unknown, inspect the original records.
cli-error-team-rename-authority-lost = The original coordinator placement is no longer authorized. Inspect the Team from the current coordinator window.
cli-error-team-rename-unknown = The outcome of Command ID { $command } is unconfirmed. Use its original Team ID, Command ID, and new name to reconcile. The current Team name alone does not confirm this command committed.
cli-run-renamed = Team { $run } renamed (command { $command }).
cli-named-team-recorded = Team { $name } ({ $run }) recorded with Command ID { $command }.
cli-team-created = Created Team { $name }.
cli-team-created-next = To add a Role and seat, replace WINDOW with a target from azami pane list: { $command }
worker-delivery-input-refused = The Worker stopped before submitting input at { $stage } ({ $reason }). Check Delivery evidence with { $command } before taking further action.
worker-delivery-admission-unconfirmed = Do not resend. Check { $command }. Input permission was not confirmed at { $stage } ({ $reason }).
worker-delivery-outcome-recorded = Do not resend. Check { $command }. This Delivery already has a recorded outcome.
worker-delivery-payload-too-large = The message exceeds Codex’s input size limit. Check { $command } and run { $worker } on the destination machine.
worker-delivery-input-stage = { $stage ->
    [bind_session] session binding
    [begin_input] input admission
   *[before_input] the final native check
}
worker-delivery-input-reason = { $reason ->
    [delivery_deadline_expired] the Delivery deadline elapsed
    [deadline_expired] the native input deadline elapsed
    [client_outcome_unknown] no conclusive Server reply
    [ledger_command_conflict] an earlier binding may have been recorded
    [delivery_input_already_admitted] a previous attempt already obtained permission
    [session_mismatch] the observed session no longer matches the pinned recipient
    [rejected_before_input] the attempt failed before input was sent to the agent
    [unavailable] the agent could no longer receive direct input
   *[other] { $reason }
}

cli-error-task-close-input-unresolved =
    The input outcome is unresolved. Use the suggested team show command to check the Receipt.
    When the Receipt arrives or the Server records an unknown outcome after the reservation and grace period, repeat the task close shown below with the original Command ID. If a Result will not follow, cancel the Task instead.
cli-error-task-close-input-active = The Result is recorded. After the input reservation and grace period expire, run the suggested task close command with its original Command ID.
cli-service-install-unchanged = The Worker is already running the selected executable.
cli-service-install-switched = Switched the Worker to the selected executable.
cli-service-install-unconfirmed = Could not confirm the Worker switch. Check azami node show.
cli-service-install-left-stopped = The Worker is still stopped.

formation-recovery-waiting = Waiting for the Azami server to respond.

worker-picker-coordinator-guide =
    An enrolled Worker created Team { $run }. You are the coordinator.
    First, read `azami skills read coordinator`.

cli-message-sender = From { $team } / { $member }
cli-message-operator = Operator
worker-team-sender-name-with-id = { $name } ({ $id })
worker-team-message-operator = Operator
worker-team-announcement = Announcement · { $address }
    { $command }

cli-member-rebind-restored = Restored seat
cli-member-rebind-unsent = Tasks whose input was kept without resending
cli-member-rebind-continue = From the restored Member's seat, read its Tasks with
cli-error-member-rebind-ineligible = The replacement could not be verified. The reference may have expired, the previous session may still be active, or the selected placement or observation changed. Use azami team show TEAM to check the current seat.
cli-error-member-rebind-target-not-found = No seated Member matches that Member or Role ID in this Team. Check the Members and Roles, then try again.
cli-error-member-rebind-unknown = The outcome of Command ID { $command } is unconfirmed. Use the read-only reconciliation command before submitting another recovery.
cli-member-rebind-registered = Replacement Deliveries were registered. Input was unconfirmed at registration. Check the current Delivery status with
cli-option-reconcile = Inspect the original Command ID and confirmed TARGET without writing. Use the immutable Team ID.
cli-member-rebind-messages = From the restored coordinator's seat, read retained private Messages with
cli-error-coordinator-recovery-needs-move = To restore the coordinator from a new registered window, see azami member move --help.

cli-command-agent = Launch an interactive agent in this terminal.
-cli-codex-seating-terminal = Use a regular terminal on macOS or Linux, or a Herdr pane on Windows.
cli-command-agent-create = Launch Claude Code or Codex under Azami. To open Codex for seating, run azami agent create codex. { -cli-codex-seating-terminal }
cli-option-agent-create-arguments = For managed Codex on macOS or Linux, pass additional Codex arguments after --.
cli-command-plugin = Manage a bundled integration and its agent skill.
cli-command-plugin-install = Enable or repair the named integration.
cli-command-plugin-uninstall = Remove the named integration's managed registration.
cli-error-agent-launch-failed = Azami could not run the managed agent.
-cli-codex-launch-retry = Check the Codex configuration, then run the launch command again.
cli-error-codex-app-server-startup = The managed agent launch or terminal operation failed: Codex App Server failed during startup ({ $status }). { -cli-codex-launch-retry }
cli-error-codex-app-server-running = The managed agent launch or terminal operation failed: Codex App Server failed while Codex was running ({ $status }). { -cli-codex-launch-retry }
cli-error-codex-launch-exited = The managed agent launch or terminal operation failed: The dedicated Codex launch exited with { $status }
cli-codex-launch-exit-code = exit status: { $code }
cli-codex-launch-exit-signal = signal: { $signal }
cli-codex-launch-exit-unknown = unknown exit status
cli-codex-launch-diagnostic-path = Diagnostic: { $path }
cli-error-managed-restart-pending = This seat has a pending managed restart. Inspect its outcome before giving the seat more work.
cli-service-managed-restart-reserved = Fresh restart reserved. Inspect this command to follow its progress.
cli-service-managed-restart-claimed = The terminal claimed the restart. Inspect this command to confirm the outcome. If the parent process is gone, inspect this same Command ID and use azami member delete to retire the old seat if the result is still uncertain.
cli-service-managed-restart-seated = A new conversation is seated in the original Role.
cli-service-managed-restart-unseated = Azami could not verify a new seat after the restart. From the coordinator's window, run azami team show TEAM, replacing TEAM with the Team name or ID.
cli-service-managed-restart-closed = The reservation closed before another conversation could start.
cli-service-managed-restart-missing = No matching restart was recorded for this Member and Team.
cli-service-managed-restart-no_start = The parent confirmed that Claude Code did not start.
cli-error-managed-child-running = Claude Code is still running in this Member's terminal. Save or finish your work, exit Claude Code, then request a fresh restart.
cli-error-managed-parent-unavailable = Azami cannot verify a managed terminal waiting after exit. Check the terminal and azami node show. If you want to seat a different conversation, open it, then use azami member delete for the old Member and azami member add for the new window.
cli-error-managed-restart-work-unresolved = This seat has unfinished work, unconfirmed input, or a pending Message. Check the Team and settle what remains before restarting.
cli-details-agent = Targets and authority: agent create starts Claude Code in your current terminal without requiring a Team seat.

cli-error-node-credential-invalid = Enter a token without whitespace or control characters.
cli-error-node-credential-save-unconfirmed = The keyring did not confirm the save. Check the keyring before trying again.
cli-error-node-credential-save-failed = The Node credential could not be saved. Check keyring access and the permissions of the local credential directory.

cli-error-macos-keychain-save =
    Could not save the Node credentials. Keychain failed while { $stage ->
        [open] opening the default keychain
        [find] looking up the entry
        [add] creating the entry
       *[update] updating the entry
    } (OSStatus { $status }). { $cause ->
        [interaction_denied] macOS did not allow user interaction. Check that the default Keychain is unlocked, then retry from a terminal in your macOS login session.
        [missing_default] Use your usual macOS account with its normal HOME and a default Keychain.
        [authentication_failed] Keychain authentication failed. Check the default Keychain's lock state and any macOS authentication prompt.
        [permission_denied] macOS denied access. Check that this Azami process has permission to access the Keychain and its entry.
        [cancelled] The Keychain request was cancelled. Retry from a terminal and respond to the macOS prompt.
       *[other] Check Keychain access in this session.
    } { $registration ->
        [true] Then repeat the registration command to resume.
       *[false] Check the selected credential with azami config show before retrying.
    }

worker-continuation-moved = Azami moved the seat for { $address } to the Claude conversation branch in use.
worker-continuation-conflict = Azami kept the seat for { $address } in place because another Member occupies the Claude conversation branch in use.
cli-message-notice-retrying-codex-thread-missing = Held for retry. The Worker could not find the thread in its Codex store.
cli-message-notice-expired-codex-thread-missing = The retry expired. The Worker could not find the thread in its Codex store.
cli-message-notice-deferred-codex-thread-missing = The Worker could not find the thread in its Codex store.
cli-message-notice-short-retrying-codex-thread-missing = Held: Codex thread missing
cli-message-notice-short-expired-codex-thread-missing = Expired: Codex thread missing
cli-message-notice-short-deferred-codex-thread-missing = Codex thread missing

-node-registration-command = azami node add
cli-command-setup = Prepare local agent integrations and the Worker service.
cli-details-setup =
    If this machine is enrolled, run azami node show to check the Worker. Otherwise run { -node-registration-command } SERVER to register it.
    The administrator approves the code with azami server node add.
    Example origin: https://server.example.com:7420. Omit the path.
cli-option-setup-yes = Apply the local plan without prompting.
cli-option-node-add-server = Register this machine with an approval code at this HTTPS origin.
cli-option-node-add-replace = Replace the saved credential while keeping the same Node.
cli-option-setup-agent = Limit setup to this agent's skills and hooks.
cli-option-hooks-install-agent = Limit installation to this agent.
cli-setup-environment = Detected environment
cli-setup-agents = Agents
cli-setup-detected = detected
cli-setup-absent = not detected
cli-setup-skills = Skills
cli-setup-hooks = Hooks
cli-setup-herdr = Herdr plugin
cli-setup-worker = Worker service
cli-setup-ready = ready
cli-setup-skipped = skipped
cli-setup-disabled = installed but disabled
cli-setup-deferred = waiting for Worker registration
cli-setup-failed = failed
cli-setup-next = Next command
cli-setup-registration = Register this machine
cli-setup-name-prompt =
    Authorized readers on this Server can see this name.
    Name of this machine
cli-setup-name-none = (Enter to leave unnamed)
cli-setup-name-saved = Machine name saved
cli-setup-name-save-conflict = The Worker configuration is being updated or has changed. Review it and run setup again.
cli-setup-name-foreground = Restart the foreground Worker with the same command and configuration.
cli-error-setup-terminal-required = Setup requires terminal input and a terminal for prompts. Use --yes to apply the local plan without prompting.
cli-error-setup-input-closed = Setup stopped because its input ended. Restart setup in a terminal. Components already installed are kept.
cli-error-setup-agent-unavailable = The selected agent was not detected.
cli-error-setup-herdr-failed = The Herdr command failed.
cli-error-setup-herdr-manifest-missing = This installation does not contain the Azami Herdr manifest.
cli-setup-group-claude = Claude Code
cli-setup-group-codex = Codex
cli-setup-plugins = Plugins
cli-setup-herdr-enable = Herdr (install and enable)
cli-setup-autostart = Start automatically (Worker service)
cli-setup-choose = Select what to install
cli-setup-controls = ↑/↓ Move   Space Toggle   Enter Review   Esc Cancel
cli-setup-language = Language
cli-setup-switch-preference = Tab / ←→ Switch
cli-error-setup-language-save = Could not save the display language in the user configuration.
cli-setup-review-title = Review setup plan
cli-setup-review-install = Components to install
cli-setup-review-config = Settings to write (config.toml)
cli-setup-review-none = None
cli-setup-review-controls = ↑/↓ Scroll   Enter Install and save   Backspace Edit   Esc Cancel
cli-setup-applying = Applying setup…
cli-setup-results = Setup results
cli-setup-unavailable = cannot verify
cli-setup-install-operation = Install
cli-setup-detect-operation = Read status
cli-error-setup-incomplete = Some setup components could not be checked or installed.
cli-error-setup-herdr-timeout = Herdr did not respond within { $detail } seconds.
cli-error-setup-herdr-exit = Herdr returned { $detail }.
cli-error-setup-herdr-connection = Herdr could not connect to its service ({ $detail }).
cli-error-setup-herdr-status = Herdr returned invalid plugin status JSON at { $detail }.
cli-error-setup-herdr-io = Herdr could not access the target: { $detail }.

cli-enrollment-origin = Server { $origin }
cli-enrollment-request =
    Server { $origin }
    Approval code { $code }
    Ask the Server administrator to run azami server node add and enter this code. Waiting for approval.
cli-enrollment-confirm-registration = The Server rejected the saved Node credential. Type yes to request a new registration.
cli-enrollment-enter-code = Approval code:
cli-enrollment-confirm-approval = Approve this registration? Type y or Y to approve. Any other input exits:
cli-enrollment-preview =
    Server { $origin }
    Device name (self-reported, unverified) { $label }
    Expires at { $deadline }
cli-enrollment-device-name-unavailable = Unavailable
cli-enrollment-verify-machine = Approve only a registration you started on the intended machine.
cli-enrollment-worker-effect = Register Worker Node { $node }.
cli-enrollment-replace-effect = Replace the Worker credential for Node { $node }.
cli-enrollment-credential-id = Credential { $id }
cli-enrollment-approved = Approved. The requester can finish registration.
cli-enrollment-registered = Registration is ready on { $origin }.
cli-error-enrollment-terminal-required = An interactive terminal is required for this registration command.
cli-error-enrollment-origin-mismatch = Set the effective Server origin to the exact registration origin and repeat the command.
cli-error-enrollment-https-required = Use an HTTPS Server URL to register this machine.
cli-error-enrollment-https-required-windows = Use an HTTPS Server URL with { -node-registration-command } SERVER.
cli-error-enrollment-store-unconfirmed = Check the local credential store and repeat the same command to resume registration.
cli-error-enrollment-worker-credential-save-unconfirmed = Credential Manager could not confirm the Worker credential. Check access under this Windows account and repeat the same registration command to resume.
cli-error-enrollment-slot-busy = Wait for the other registration using this local slot.
cli-error-enrollment-pending-scope = Resume the registration with the original replacement option.
cli-error-enrollment-worker-replacement-required = Review the existing Worker registration. Use --replace to keep its Node and replace its credential.
cli-error-enrollment-worker-origin-change-refused = This Node is registered with another Server. To switch, use azami node delete, then use azami node add for the requested Server.
cli-error-enrollment-origin-settings = Before registering, update or clear the Server URL in { $sources }.
cli-error-enrollment-worker-origin-changed = The saved Worker belongs to another Server. Use the original registration origin or clear the Server URL override to use the saved origin.
cli-error-enrollment-worker-origin-changed-windows = The saved Worker belongs to another Server. Set the configured Server URL to the original registration origin, or clear the Server URL overrides to use the saved origin. Then start the Worker.
cli-error-enrollment-worker-identity-unconfirmed = Verify the existing Worker enrollment before replacing its credential.
cli-error-enrollment-inactive = The Server did not activate this registration.
cli-error-enrollment-code-expired = The approval code expired. To request a new code, repeat the registration command.
cli-error-enrollment-approval-pending = Approval is still pending. Check the requesting terminal.
cli-error-code-enrollment-unsupported = This Server does not support approval-code enrollment.
cli-error-code-enrollment-unsupported-windows = Use matching Azami builds on the Server and this machine, then run { -node-registration-command } SERVER.
cli-error-code-enrollment-invalid-request = The Server rejected the enrollment request.
cli-error-code-enrollment-lookup-rejected = The Server could not verify this approval or enrollment attempt.
cli-error-code-enrollment-requester-proof-rejected = The Server could not verify the requester.
cli-error-code-enrollment-candidate-proof-rejected = The Server could not verify the proposed credentials.
cli-error-code-enrollment-authority-rejected = The server refused the registration request. If replacing a Worker, check the saved credential for that server. Use the original registration command again to check its status or obtain a fresh code.
cli-error-code-enrollment-approval-authority-rejected = Use azami server node add as the Server account with its deployment configuration.
cli-error-code-enrollment-intent-conflict = The stored enrollment request differs from this attempt.
cli-error-code-enrollment-capacity = The Server has reached its enrollment capacity. Try again later.
cli-error-code-enrollment-slow-down = Wait before repeating this enrollment operation.
cli-error-code-enrollment-retry-allocation = The Server could not allocate a code. Repeat the same command.
cli-error-code-enrollment-registry-unavailable = The enrollment registry is unavailable. Check the Server.

cli-setup-review-resize = Enlarge terminal to review. Esc cancels.
cli-setup-preserved = existing registration preserved
cli-setup-not-applicable = unavailable in this environment
cli-setup-left-stopped = installed and still stopped
cli-setup-unconfirmed = Worker service status unconfirmed
cli-setup-review-language-override = This run uses the selected language and saves it in config.toml. AZAMI_LANG still takes precedence on the next run.
cli-setup-service-status = Worker service status
cli-setup-not-running = installed but not running
cli-setup-running = running; readiness unconfirmed


cli-team-close-unconfirmed = Closure notice awaiting delivery (receipt unconfirmed) for
cli-team-close-no-window = Closure notice cannot be delivered without a verified window for
cli-team-close-capacity = Closure notice could not be recorded due to storage capacity for
cli-team-close-notice-replayed = The Team is closed. Individual seat notice outcomes are unknown.
cli-team-close-notice-unsupported = This Server does not support seat notices, so none were sent.
cli-error-closure-seats-changed = The Team seats changed. Review the closure again.

formation-notice-created = Team "{ $team }" is set up. You are the coordinator ({ $coordinator }).
formation-notice-added = Seats added to Team "{ $team }". You are the coordinator ({ $coordinator }).
formation-notice-idle = Idle
formation-notice-done = Turn complete
formation-notice-working = Working
formation-notice-blocked = Waiting for human confirmation
formation-notice-waiting = Waiting for the conversation to start
formation-notice-unknown = Status unknown
formation-notice-window = "{ $window }" window
formation-notice-window-unavailable = Window name unavailable
formation-notice-guide = Coordinator guide: azami skills read coordinator
formation-notice-assign = Assign work: azami task create --team { $team } { $member } --summary "Review the changes" --acceptance "Summarize findings in a Result"
formation-notice-role-changed = Your role changed to { $role } in Team { $team }. Use azami skills read { $guide }.
formation-message-start-unconfirmed = Message { $id }: The conversation accepted this Message, but its process exited before Azami could confirm it started reading. Check azami message list and look for the original Message in the recipient’s conversation before resending. (Delivery { $delivery })
formation-task-start-unconfirmed = Task { $id }: The conversation accepted this Task, but its process exited before Azami could confirm it started reading. Check azami task list and look for the original Task in the assignee’s conversation before sending it again. (Delivery { $delivery })
formation-report-start-unconfirmed = Your Report for Task { $id } is saved in Task history. The coordinator’s conversation accepted it, but its process exited before Azami could confirm it started reading. Check the original conversation with the coordinator before sending again. (Delivery { $delivery })
formation-notice-closure = Team { $team } has closed. Your seat was removed, and this conversation stays open. No reply needed.

cli-message-notice-awaiting-first-turn = Seat assigned. Waiting for the conversation to start.
cli-message-notice-short-awaiting-first-turn = Seat assigned. Waiting for the conversation to start.

direct-report-progress = Task { $task } | { $member } | Progress
direct-report-result = Task { $task } | { $member } | Result | { $close }

formation-delivery-notice =
    Azami · { $kind } · { $status } · { $time }
    { $sender } → { $recipient } · { $preview }
    { $reason } { $action }
formation-delivery-kind-message = Message
formation-delivery-kind-report = Report
formation-delivery-preview-empty = No preview
formation-delivery-reason-window-missing = The recipient's seated window is no longer available. The Message is still pending.
formation-delivery-reason-window = Azami could not verify the recipient's window.
formation-delivery-reason-checking = Azami is still checking the recipient's window.
formation-delivery-reason-codex-awaiting-pickup = Codex queued the delivery, but Azami has not confirmed that the conversation started reading it.
formation-delivery-reason-codex-hold-expired = The Message expired before Azami could verify the recipient’s Codex conversation.
formation-delivery-reason-body-expired = The body expired while delivery was pending.
formation-delivery-action-expired = If the recipient still needs this information, contact them again.
formation-delivery-reason-legacy-timeout = The previous route timed out before confirming delivery.
formation-delivery-reason-waiting-for-window = The Message has not reached the recipient’s window yet.
formation-delivery-reason-size = The previous route could not accept the Message size.
formation-delivery-reason-unconfirmed = Delivery could not be confirmed.
formation-delivery-reason-unavailable = The recipient's window could not accept the delivery. If this keeps happening, run /exit in that window and reopen the same conversation.
formation-delivery-action-wait = No action now. Azami keeps the original pending.
formation-delivery-action-codex-awaiting-pickup = Ask the recipient to reopen the original Codex conversation. Check delivery before resending.
formation-delivery-action-wait-for-window = Azami will deliver it when the recipient’s window reconnects. There’s no need to resend. If it’s urgent, contact the recipient another way.
formation-delivery-action-window = Ask the recipient to check their seat. Leave the original pending.
formation-delivery-action-confirm = Ask the recipient whether it arrived. Do not resend yet.
formation-delivery-action-message-status = Check azami message list for the latest status.
formation-delivery-action-shorter = Send a shorter Message only after confirming the original did not arrive and is no longer pending.
formation-delivery-action-resolved = The original has since reached the window. No action needed.

formation-notice-member-window-missing = Azami: The seated window for { $member } could not be found. Remaining Tasks ({ $count }): { $tasks }{ $more }. To continue: { $command }
formation-notice-member-window-missing-more = , and { $remaining } more


cli-service-adapter-no-endpoint = none
cli-service-adapter-last-observed = Last adapter observation
cli-service-adapter-absent = The Worker will start without a terminal adapter.
cli-setup-plugin = Plugin
cli-setup-integration-skill = Integration and agent skill
cli-setup-plugin-registration = Registration
cli-setup-registration-still-enabled = The existing registration is enabled.
cli-setup-registration-still-disabled = The existing registration is disabled.
cli-setup-plugin-skill-installation = Skill installation
cli-setup-removed = removed
cli-setup-skill-preserved = local skill preserved
cli-setup-getting-started = Getting started
cli-error-setup-plugin-failed = The plugin setup operation failed.
cli-error-setup-plugin-config = Could not save the plugin configuration.
cli-error-setup-plugin-skill-cleanup = Some plugin skills could not be removed.
cli-error-setup-plugin-timeout = The integration did not respond within { $detail } seconds.
cli-error-setup-plugin-exit = The integration returned { $detail }.
cli-error-setup-plugin-connection = The integration could not connect to its service ({ $detail }).
cli-error-setup-plugin-status = The integration returned invalid plugin status JSON at { $detail }.
cli-error-setup-plugin-io = The integration could not access the target: { $detail }.
cli-error-setup-plugin-version = The integration requires version { $detail } or later.
cli-error-plugin-worker-stop-unconfirmed = Azami could not confirm that the Worker stopped. Stop the Worker from the terminal where it was started, then run the same plugin uninstall command again.
cli-error-unknown-plugin = Azami has no bundled plugin with this ID.
cli-error-plugin-unavailable = The plugin executable or bundled files are unavailable.
cli-error-plugin-worker-config-mismatch = The managed Worker configuration and this command's configuration differ. Use the Worker's configuration (shown first).
cli-service-adapter = Terminal adapter
cli-service-adapter-pending = Worker adapter settings are pending. Apply them with azami worker restart, then check azami node show.
cli-service-adapter-applied = The running Worker confirmed its adapter settings.
cli-service-adapter-start-pending = The Worker started without a terminal adapter. To apply the pending settings, run azami worker restart, then azami node show.
cli-error-service-adapter-restart-required = The Worker service adapter settings require an update. Apply them with azami worker restart, then check azami node show.
cli-error-service-adapter-start-failed = The Worker did not start with the updated adapter settings. The previous definition is retained for recovery. Retry with azami worker restart.
cli-error-service-adapter-approval-unsafe = Check the directory containing { $path } and the file if it exists. Both must belong to you and be writable only by you. If this happened during registration, run the same azami node add command again after fixing the permissions.
cli-message-prepare-timed-out-unsent = The Message was not sent. No Command ID was received.

cli-member-observation-stage =
    { $stage ->
        [local_observation] The local observation could not be read. Check the active Worker and agent session.
        [server_prepare] The Server could not verify the observation while preparing the command.
       *[server_execute] The Server could not verify the observation when executing the prepared command.
    }

cli-error-command-outcome-unknown = Command ID "{ $command }". Check the outcome before resending.


cli-option-agent-create-team = Choose the Team by ID for this Codex conversation.

cli-option-agent-create-member = Choose the Member by ID within the selected Team.

cli-owned-console-waiting = Waiting | Enter to type | Ctrl+D to exit

cli-owned-console-typing = Typing | Enter to send | Ctrl+C to cancel

cli-owned-console-prompt-waiting = Prompt waiting | Enter to type a command | Ctrl+C to cancel prompt

cli-owned-console-typing-command = Typing command | Enter to run | Ctrl+C to cancel draft

cli-owned-console-task-waiting = Task waiting

cli-owned-console-invalid-draft = Input is too long or contains a control key.

cli-owned-console-draft-kept = Draft kept.

cli-owned-console-draft-waiting = Another prompt is waiting. This draft is still open.

cli-setup-review-continue = ↑/↓ Scroll   Enter Continue   Backspace Edit   Esc Cancel

cli-service-member-reconnect-recorded = Member seat restored.

cli-service-member-reconnect-list-tasks = List open Tasks with

cli-error-reconnect-worker-unavailable = The local Worker could not accept the request. Check its status before reconnecting.

cli-error-reconnect-unsupported = This provider or Worker cannot reconnect a seat. Ask the current coordinator to move a Member to an explicit pane. To restore the coordinator, use the new enrolled window.
cli-error-reconnect-coordinator-team-id-required = To restore the coordinator from the new enrolled window, use the full Team ID starting with run: in --team. For a Member seat, ask the coordinator to specify the destination pane.

cli-error-reconnect-caller-unverified = The Worker could not verify this caller as the current foreground Claude conversation. Use the command inside that conversation once it is visible to the Worker.

cli-error-reconnect-destination-pending = The Server does not yet have a current observation of the replacement binding. Retry once the Worker has verified it.

cli-error-reconnect-source-alive = A Claude process for the old binding is still alive. Exit that process before trying again.

cli-error-reconnect-source-unknown = The Worker could not confirm that every old launch exited. Ask the current coordinator to move a Member to an explicit pane. To restore the coordinator, use the new enrolled window.

cli-error-reconnect-missing-history = The Worker lacks the original launch observation. Ask the current coordinator to move a Member to an explicit pane. To restore the coordinator, use the new enrolled window.

cli-error-reconnect-different-terminal = The original and current terminal instances could not be matched. Ask the coordinator to move the seat to an explicit pane, or use the new enrolled window to restore the coordinator.

cli-error-reconnect-no-placement = There is no unique recoverable placement in this pane for the selection. Check the Team ID. Ask the current coordinator to move a Member to an explicit pane. To restore the coordinator, use the new enrolled window.

cli-error-reconnect-ambiguous = More than one Team qualifies. Select the intended Team from the commands below.

cli-error-reconnect-cannot-confirm = The result could not be confirmed. Inspect the original Command ID without repeating the write.

cli-error-reconnect-no-response = The Worker closed the connection without a reply. Check the Worker, then inspect the original Command ID before attempting another move.

cli-window-loss-notice = Window loss notice: { $state ->
    [waiting_for_coordinator] waiting for a coordinator
    [waiting_for_placement] waiting for the coordinator's seat
    [waiting_for_route] waiting for a verified delivery route
    [expired_before_address] expired before a recipient was available
    [expired_before_input] expired before input
    [in_flight] awaiting input confirmation
    [input_outcome_unknown] input outcome unknown
    [unavailable] delivery unavailable
    [team_ended] Team ended before a recipient was available
    [handed_off] handed off
   *[other] outcome unavailable
}
cli-window-loss-pending-work = Member { $member }, open Tasks: { $count } ({ $tasks })

cli-service-coordinator-recovery-recorded = Coordinator restored.
cli-error-coordinator-recovery-ineligible = The old session has not been confirmed ended, or this window is ineligible. To restore the same conversation, retry after the old window is gone and only this window reports it.
cli-error-coordinator-recovery-changed = The placement or observation changed. Check the coordinator and window and try again.
cli-error-coordinator-recovery-unknown = The coordinator recovery could not be confirmed. Check the original Command ID.

cli-error-task-close-target-id-required = No closure was confirmed for this Command ID. Check the original Team and specify the original Task ID before repeating the command.
cli-error-no-task-ready-to-close = No open Task in the selected Team has a Result from its current assignee.
cli-error-task-close-candidates =
    More than one open Task has a current Result. Specify its Task ID.
    { $candidates }
cli-option-task-cancel-target = Task ID or eight-digit reference.
cli-option-task-close-target = Task ID or eight-digit reference. Omit it when one open Task has a current Result. With a Command ID, omission only looks up a recorded closure.
cli-error-member-add-no-window = No eligible unseated window was found.
cli-error-member-add-role-candidates = Choose one vacant Role: { $candidates }.
cli-error-member-add-window-candidates =
    More than one window can be seated. Find the intended Node and pane below. If its label is shared, give that window a unique label, then specify ROLE@LABEL.
    { $candidates }

cli-option-team-write-target = Select the Team by name, eight-digit reference, or ID.
cli-option-executable = Use this Worker executable for the login service.
cli-option-working-directory = Set the Worker login service's starting directory.
cli-option-member-show-target = Select a visible Member by ID, Role, or eight digits.
cli-error-member-display-target-not-found = No visible Member matches that target. Check the Member list.
cli-error-report-task-required = The Report was not submitted. Specify its Task ID or eight-digit reference when using --command-id.

cli-message-waiting-inbox = { $count ->
    [one] Receipt is unconfirmed for 1 Message. Use { $command } to read it.
   *[other] Receipt is unconfirmed for { $count } Messages. Use { $command } to read them.
    }
cli-message-history-reference = If a Message with the same number enters the conversation later, it is the same Message.

cli-setup-agy-shared-server = Enable the shared server on next agy launch (allows notice delivery)
cli-setup-agy-title = Add a silent Antigravity title callback and delivery hooks
cli-setup-group-agy = Antigravity CLI
cli-setup-agy-reopen = Reopen Antigravity with agy to connect the window to the shared server.
cli-setup-agy-title-missing = To seat an agy window, you also need the title setting and the delivery hook. Run azami setup --agent agy again and select the option to add the title callback and delivery hook.
cli-setup-agy-hook-missing = The delivery hook is missing. Run azami hooks install --agent agy to restore it.
cli-setup-agy-shared-preserved = Kept the existing shared server setting. To open a shared window explicitly, run agy agentview.
cli-setup-agy-title-preserved = Kept the existing title and status line. If the title is custom, back up the Antigravity settings and remove title before running azami setup --agent agy again.
cli-hook-agy-settings-removed = Antigravity CLI: Removed the settings added by Azami.
