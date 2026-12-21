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
cli-command-explain = Show effective public settings and their sources.
    This command explains local CLI settings and repository policy. To trace a Worker or Member provider socket, check AZAMI_WORKER_PROVIDER_SOCKET and the Worker's deployment file. See the configuration guide for the socket lookup order.
    Set client.unary_deadline_ms in the user or system configuration to override the unary deadline. Defaults are 30 seconds for replayable calls and 10 seconds for other calls.
cli-command-server = Start the central server.
cli-command-worker = Start the enrolled Node Worker.
cli-command-join =
    Code approval: run azami worker join SERVER --code in a terminal if the HTTPS server supports approval codes. Ask an Operator who can approve registrations to approve your request. JSON mode is unavailable. Use --replace to replace an existing enrollment.

    Legacy pairing: supply the single-use registration string (pairing input) on standard input. Terminal input is hidden. Pipes and files supply the first line. JSON mode suppresses prompts. Confirm an existing enrollment's replacement in the terminal or use --replace.
cli-command-pairing = Issue a one-time Worker pairing input as an Operator. Read the Client token from stdin; display labeled Node ID and pairing input on terminal stdout, with the next join command on stderr.
cli-command-revoke = Revoke a Worker registration as an Operator.
cli-command-trust-export = Export the server's CA certificate and HTTPS origin (scheme, host, and port).
cli-option-trust-export-origin = HTTPS origin used by the Worker and Operator. Specify the scheme and host, and include any nondefault port, for example https://server.example.com:7420. Omit the path.
cli-command-trust-import = Import the CA certificate and server address from a trusted export file. The address includes the HTTPS scheme, host, and port.
cli-option-trust-import-file = Trust export file received from the Server administrator.
cli-command-recover = Verify the saved Worker credential and restore its Server origin.
cli-option-recover-origin = Original server address for the saved Worker credential. Include the scheme, host, and any nondefault port, with no path.
cli-command-migrate = Apply pending ledger migrations using the server's database settings.
cli-command-server-admin = Administer this Server through its private local socket.
cli-command-server-admin-approve = Review and approve a registration from a verified device.
cli-command-server-admin-client-status = Read the enrolled Client's current status.
cli-command-server-admin-revoke-client = Revoke a Client credential belonging to this deployment.
cli-command-server-admin-revoke-worker = Revoke a Worker Node belonging to this deployment.
cli-command-server-admin-cancel = Cancel a pending or approved enrollment attempt.
cli-command-server-admin-reset = Reset the enrollment registry while the Server is in backup recovery mode.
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
cli-option-page-size = Set the maximum reports per page. Zero uses the server default.
cli-option-team-page-size = Entries per page (1–100, default 50).
cli-task-reports-empty = No reports recorded.
cli-task-report-kind-progress = progress
cli-task-report-kind-result = result
cli-task-report-kind-unknown = unknown type
cli-task-report-no-body = Report body is unavailable.
cli-task-reports-more = Continue with --page-token={ $token }.
cli-option-close-command-id = Choose a command ID, for example --command-id close-review-1. { -cli-command-id-recovery }
cli-task-closed = Closed Task { $id } (command { $command }).
cli-option-cancel-command-id = Choose a command ID. { -cli-command-id-recovery }
cli-option-cancel-reason = Record why the Task is canceled.
cli-task-cancellation = Task { $id } canceled. Reason: { $reason }
cli-task-canceled = Canceled Task { $id } (command { $command }).
cli-error-ledger-contains-secret = Remove credentials from the input before writing it to the ledger.
cli-error-task-already-closed = This Task is already closed.
cli-error-task-not-found = This Task was not found in the selected Team.
cli-error-task-id-prefix-required = Include the task: prefix in the Task ID, for example task:example.
cli-error-task-result-required = The assigned Member must record a result before the coordinator can close this Task.
cli-option-as-member = Select the Member context verified by the local Worker.
cli-option-member = Select the target Member, not the acting seat.
cli-option-summary = Describe the work the receiving Member should do.
cli-option-touching = Allow edits to this repository-relative path. Repeat to add paths.
cli-option-acceptance = State what must be true before accepting the result. Repeat --acceptance for each condition.
cli-option-task = Select the Task by its ID.
cli-option-task-reference = Select the Task by its full ID or eight hexadecimal digits.
cli-option-kind = Select progress or result. The report text is read from standard input.
cli-option-task-wait-after = Resume a Result or Progress wait from next_cursor. With Task IDs omitted, already returned Results are skipped.
cli-option-task-wait-timeout = Set the overall deadline in seconds. Canceled Tasks without Reports can time out.
cli-option-task-wait-progress = Also return on unseen Progress. Task completion is separate.
cli-option-task-read-history = Read Report history in Ledger order.
cli-option-worker-join-code = Register the Worker with a live approval code.
cli-option-after = Continue after the sequence returned by the previous page.
cli-option-task-list-after = Continue with the cursor returned by the previous page for the same seat.
cli-option-task-list-all = Include closed and canceled Tasks with cancellation and Delivery history.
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
cli-task-create-queued = Delivery was queued for the Worker. Check Team status for a Receipt.
cli-task-create-deferred = The Task has not been delivered yet: { cli-delivery-reason }.
cli-task-create-worker-ended = Delivery not confirmed: the reserved Worker connection ended.
cli-task-create-deferral-unconfirmed = Delivery not confirmed: { cli-delivery-reason }, and the Server could not confirm recording the deferral.
cli-task-create-reoffer-unconfirmed = Delivery not confirmed: the Server could not confirm a new reservation for this recorded Task.
cli-task-create-not-confirmed = This reply does not confirm Delivery. Check Team status for current evidence.
cli-task-create-retry-guidance = Inspect the existing Task before retrying. The same Command ID and inputs refer to this Task and may reoffer eligible Delivery.
cli-reported = Recorded Report { $id } (command { $command }).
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
cli-command-abandon-input = Record an unknown Delivery input outcome after its input reservation and grace period expire.
cli-option-delivery = Select the Delivery by its ID or eight-character reference.
cli-option-reason = Record why the input outcome remains unknown.
cli-option-abandon-input-command-id = Use a caller-chosen command ID.
cli-delivery-input-abandoned = Recorded an unknown input outcome for Delivery { $id } (command { $command }).
cli-next-delivery-input-retry-in = Wait about { $seconds } s, then run the same command again.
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
    [handoff_outcome_unknown] the handoff outcome is unknown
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
    Check Receipts for this Delivery. Do not resend based on silence.
    If the outcome is still unresolved, the Team coordinator can record the reason with azami team abandon-input after the input reservation and grace period expire.
    Before starting work manually, check whether it has already started in the target pane. If work is still needed, the Assignee can read the same Task with azami task list, do the work manually, and submit azami task write.
cli-delivery-deferred = Delivery { $delivery } for Task { $assignment } was deferred: { cli-delivery-reason }.
cli-delivery-check-native-route = Use { $command } to check the target pane and the agent conversation open there. Check the Worker log to learn why input could not be sent.
cli-delivery-check-observation = Check the Worker observation and the target pane with { $command }. If the observation is missing or stale, check the Worker and Herdr connection.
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
cli-option-task-create-command-id = { cli-option-command-id } Without --team, this only looks up the command and creates no Task.
cli-heading-usage = Usage
cli-heading-commands = Commands
cli-heading-arguments = Arguments
cli-heading-options = Options
cli-example =
    Getting started (help shows required settings and arguments):
      azami server start --help
      azami worker pairing --help
      azami worker join --help
      azami worker start --help
      azami pane list --help
      azami team create --help
      azami task create --help
    For Herdr and hooks preparation, see docs/getting-started.md.
cli-example-task-create =
    Examples:
      azami task create --team team-id --member member-2 \
        --summary "Review the patch" --acceptance "Review every changed file" \
        --acceptance "Report findings" --command-id assign-review-1
cli-example-status = Example: azami team show --team team-id

picker-new-run = Start { $formation }
picker-active-run = { $formation } · { $time }
picker-unassigned = Unassigned
picker-controls = ↑ ↓ Select pane   ← → Choose Role   Enter Apply   Esc Discard

cli-option-json = Write command results and diagnostics as JSON.
cli-error-invalid-arguments = Invalid command-line arguments.
cli-error-invalid-task-list-cursor = Use a Task list cursor from this seat with an explicit --team, or read again from the beginning.
cli-error-invalid-task-report-page-token = Cannot continue reading reports. The page token is invalid for this Task. Use the command below to read the first page.
cli-error-invalid-task-command-id = The Task command ID must contain a non-whitespace character and must not contain control characters.
cli-error-server-failed = The server command failed. Check the server log and reuse the same server settings when following the next command.
-cli-server-repeat-environment = Execute it from the same working directory with the original server environment, including AZAMI_DATABASE_URL if it was set.
-cli-server-check-ready-location = Have the Operator run azami server check-ready where the target server is running (inside its container, if applicable), using the server’s effective configuration and health port.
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
cli-error-ledger-migration-required = The Ledger requires an explicit migration. Back it up, then run the migration with the same server settings. { -cli-server-repeat-environment }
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
cli-service-connection-log-evidence = Check the Worker logs for worker_connection_lost and worker_reconnected. Match events to the same process and incident.
cli-error-readiness-starting = The server is starting. Wait for Server listening in the server log, then retry with the same settings.
cli-error-worker-credential-store = The Worker credential store could not be accessed. Check the Worker account's HOME or XDG_DATA_HOME and ensure that the credential file and directory are owner-only.
cli-error-worker-enrollment-missing = No saved Worker enrollment is available for startup. Check the configured Server and this account's HOME or XDG_DATA_HOME. For HTTPS code enrollment, run azami worker join SERVER --code and ask an Operator who can approve registrations to approve it. For legacy enrollment, get a single-use registration string (pairing input) and run azami worker join SERVER.
cli-error-worker-saved-credential-rejected = The server rejected this Worker's saved credential. Check the server address and the settings used to start the Worker, especially after switching servers. If the credential was revoked, ask an Operator to issue a fresh single-use pairing input with azami worker pairing SERVER. Review azami worker join --help before using it with azami worker join SERVER.
cli-error-worker-credential-store-windows = The Worker credential store could not be accessed. Use the Windows account that enrolled the Worker, and check access to Windows Credential Manager and the protected directory under LOCALAPPDATA.
cli-error-worker-enrollment-missing-windows = No saved Worker enrollment is available for startup. Use azami worker join SERVER --code under this Windows account and ask an Operator who can approve registrations to approve it.
cli-error-worker-saved-credential-rejected-windows = The Server rejected this Worker's saved credential. Check that the configured Server is the one used for enrollment. If the credential was revoked, use azami worker join SERVER --code to request approval for a new enrollment.
cli-error-worker-credential-save-failed = The server enrolled Node { $node_id }, but this machine could not save its new Worker credential. The pairing input has been used. Fix the local credential store and have an Operator revoke that Node with their token on standard input before issuing fresh pairing input.
cli-error-worker-enrollment-origin-save-failed = The server enrolled Node { $node_id } and its Worker credential was saved, but this machine could not save its server origin. Fix the Worker configuration directory and use the recovery command for the same server.
cli-error-worker-origin-save-failed = The Worker credential is saved, but its server origin could not be saved. Fix the Worker configuration directory and run azami worker recover with the same server.
cli-error-worker-receipt-socket-path-too-long = The Worker receipt socket path exceeds the Unix socket limit: { $path }. Use a shorter XDG_RUNTIME_DIR or unset it to use the default.
cli-error-service-receipt-socket-path-too-long = The saved Worker service receipt socket path exceeds the Unix socket limit: { $path }. Changing XDG_RUNTIME_DIR in this shell leaves the saved setting in place. Use azami worker uninstall, then azami worker install with a shorter XDG_RUNTIME_DIR.
cli-error-output-failed = The result could not be written. Check the output destination and inspect the command's effects before retrying.
cli-error-recorded-output = Result output failed. Use the command below to inspect the recorded change.
cli-error-invalid-team-directory-cursor = This Team page token is invalid for the current selection or filters. Repeat the same team list command without --page-token to start from the first page.
cli-error-report-body-too-large = The Report exceeds the 64 KiB limit. Shorten the text before submitting with the same Command ID.
cli-error-report-body-size = The Report is { $bytes } bytes. The limit is 64 KiB. Shorten the text before submitting with the same Command ID.
cli-error-ledger-invalid-command = The Ledger rejected this Command as invalid. Check the command arguments and input before submitting again.
cli-error-ledger-invalid-event = The Ledger rejected an invalid Event. Inspect the current Team state and report the failure to the Operator before retrying.
cli-error-check-failed = The check finished with a failing result.
cli-error-timeout = Work timed out.
cli-error-resource-exhausted = Work stopped because resources were exhausted.
cli-error-invalid-configuration = The client settings are invalid.
cli-error-missing-formation-server-origin = Set server_url to the Formation server origin.
cli-error-member-preparation-timeout = Verifying the Member seat timed out before the binding could be confirmed. Check the local Herdr session and Worker connection, then run azami member show.
cli-member-no-pane = This terminal has no pane context for a Member seat, so verification stopped before observation. If you already have a seat, move to your seated agent pane before trying again. To join an existing Team, ask its coordinator to seat your agent.
cli-read-unseated-operator = This terminal has no verified Member seat for this read. Use a seated agent pane, or specify --operator from a terminal configured with the Operator credential.
cli-read-unseated-operator-team = This terminal has no verified Member seat for this read. Use a seated agent pane, or specify --operator and an explicit Team from a terminal configured with the Operator credential.
cli-read-unseated-operator-member = This terminal has no verified Member seat for this read. Use a seated agent pane, or specify --operator, an explicit Team, and a Member other than self from a terminal configured with the Operator credential.
cli-member-observation-unavailable = Member seat verification stopped at observation because no current pane and agent session observation is available. For a managed Worker on this machine, run azami worker status. For a manually started Worker, check its output. When observations return, retry the same command.
cli-member-observation-missing = The selected Herdr observation could not verify this pane. Compare the socket shown by azami worker status with the socket of the session containing this pane.
cli-member-binding-changed = Member seat verification stopped because the observed binding changed during the check. Interact with the agent in that pane once, then run azami member show to verify your seat.
cli-member-caller-session-mismatch = Azami could not select your seat because this Claude Code session differs from the one Herdr sees for the pane. If you are in the correct pane, wait for Herdr to update, then run azami member show in the same pane. If you are in the wrong pane, ask a person to resume the session from the correct pane.
cli-member-preparation-expired = Member credential exchange stopped because the verified preparation expired. Use azami member show to check your seat before issuing the command again.
cli-member-prepare-rpc-timeout = The client could not confirm the Member credential preparation response before the deadline. For a managed Worker, check azami worker status. For a manually started Worker, check its output. Then run azami member show.
cli-member-exchange-rpc-timeout = The client could not confirm the Member credential exchange response before the deadline. For a managed Worker, check azami worker status. For a manually started Worker, check its output. Then run azami member show.
cli-error-client-deadline-exceeded = The server call exceeded its deadline.
cli-error-client-unavailable = The server is temporarily unavailable.
cli-error-client-ledger-reader-unavailable = The server paused this request before processing because it could not confirm it can read the Ledger. Retry the same request once the server is ready. { -cli-server-check-ready-location }
cli-error-client-ledger-reader-deadline-exceeded = The server could not confirm Ledger read access before the request deadline. It refused the request before processing. Retry the same request once the server is ready. { -cli-server-check-ready-location }
cli-error-client-outcome-unknown = The server may have applied the command. Inspect its outcome.
cli-error-retry-same-command = The server may have recorded this write. Review the outcome with the inspection command. Repeat the same write with the retry command, against the original server as the same actor and with the same Command ID and inputs. The write will not be recorded twice.
cli-error-retry-same-command-stdin = The server may have recorded this write. Check the Task history with the inspection command. To repeat the write, use the retry command with the original text on standard input. Use the same server, actor, and Command ID. The write will not be recorded twice.
cli-error-report-retry-stdin = Retry from the currently seated conversation. Use the same Command ID and pass the original Report body on standard input.
cli-error-client-endpoint-rejected = The server origin was rejected.
cli-error-client-tls-failed = The server TLS connection could not be verified.
cli-error-trust-origin-invalid = Use the exact HTTPS origin, including a nondefault port.
cli-error-trust-export-failed = Set tls_ca to the PEM file containing the CA certificate and rerun trust export.
cli-error-trust-import-invalid = Read a trust export from the Server administrator and check the file.
cli-error-trust-save-failed = Check access to the local Worker configuration and import the trust file again.
cli-error-trust-load-failed = The saved CA could not be loaded. Import a verified trust export for this origin.
cli-error-local-protected-state-unsupported = This operation requires protected local state. Use a Linux or macOS environment.
cli-service-worker-trust-imported = Imported the Worker CA for
cli-error-client-authentication-failed = The Client or Worker credential could not be used.
cli-error-client-worker-pairing-invalid = Use a new Worker pairing input.
cli-error-client-worker-pairing-expired = The Worker pairing input expired. Ask an Operator for a new input.
cli-error-client-worker-pairing-revoked = The Worker pairing input was revoked. Ask an Operator for a new input.
cli-error-client-worker-pairing-scope-mismatch = The pairing input must be issued for a Worker.
cli-error-client-protocol-incompatible = The server and client could not negotiate a compatible protocol. Compare their versions and update through the original installation channel. Upgrade the Homebrew formula, replace the release archive, or rebuild from a compatible source tag.
cli-error-client-role-addition-unsupported = The connected Azami server does not support adding Roles (formation.role-addition). No seating request was sent. Ask the Operator to update the server to a version that supports Role addition, then run the original command again. The command below shows the local CLI version.
cli-error-client-server-error-unknown = The server returned an unrecognized failure.
cli-error-client-member-credential-rejected = The Member seat could not be verified. Check the Worker connection and session binding, then run azami member show again.

cli-run-status = Team { $run } ({ $formation }) — { $ended ->
    [true] ended
   *[false] active
    }; seated Roles { $seats }, open Tasks { $assignments }, ledger sequence { $sequence }.
cli-run-started = Started Team { $run } (command { $command }).
cli-run-seated = Updated seating for Team { $run } (command { $command }).
cli-error-formation-file = The Formation TOML file could not be read.
cli-error-invalid-seating-selection = Select a unique current pane label for each seat and an occupied Role for each removal.
cli-error-invalid-initial-seating-selection = Select a unique current pane label for each initial seat. From a verified seat, check labels with azami pane list. If you have no seat, ask an Operator to inspect the panes with azami pane list --operator.
cli-error-run-write-outcome-unknown = The server may have recorded command { $command }. Inspect the Team with the suggested team show command before submitting another write.
cli-error-task-create-reconcile = The server may have recorded command { $command }. To look it up, use the original inputs and Command ID without --team. That form creates no Task.
cli-error-task-create-reconcile-unscoped = { cli-error-task-create-reconcile } If several Tasks share the same assignee and summary, match command_id in azami --json task list --all. If the first page has no match and returns next_after, select its Team with --team and pass the cursor to --after to check the next page.
cli-run-ended = Ended Team { $run } (command { $command }).
cli-error-run-end-outcome-unknown = The server may have ended the Team. Check the Team with the suggested team show command before submitting another write.
cli-error-run-not-found = The Team does not exist. Verify the Team ID and server origin.
cli-error-run-actor-required = Use a credential authorized for this Team operation.
cli-error-run-ended = The Team has already ended.
cli-error-run-has-open-tasks = Resolve the Team's open Tasks before ending it.
cli-error-delivery-input-unresolved = The outcome of the Delivery is unresolved. Check Team status for a matching Receipt and retry once the input is resolved. If the outcome is still unknown after the input reservation and grace period expire, the Team coordinator can record it with azami team abandon-input.
cli-error-delivery-input-lease-active = Repeat the same command again after the Delivery input reservation and grace period expire.
cli-error-delivery-input-already-admitted = An input permit has already been issued for this Delivery.
cli-error-delivery-invalid-transition = The current Delivery state does not allow this operation.
cli-error-ledger-command-conflict = This command ID belongs to different work. Verify the original operation before choosing a new ID.
cli-error-source-formation-mismatch = Use the source Team's Formation file with --formation. A follow-on Team must use the same Formation ID.
cli-error-ledger-event-kind-unavailable = The server cannot yet record this kind of Event. { -cli-server-check-ready-location }
cli-error-seating-plan-stale = Refresh and confirm the seating plan before submitting it again.
cli-error-seat-binding-changed = The pane binding changed. Refresh and confirm the seating plan.
cli-error-seat-identity-pending = Waiting for the agent session. Do not send input to this pane. Ask a human to complete the first turn there, then refresh seating.
cli-error-selected-seat-identity-pending = Waiting for agent sessions for { $seats } (Role @ pane). Do not send input to these panes. Ask a human to complete the first turn in each pane, then rerun the same command.
cli-error-target-session-ineligible = Select a target with a current session and confirm the plan.
cli-error-role-occupant-changed = The Member seated in the Role changed. Refresh and confirm the seating plan.
cli-error-seating-plan-conflict = The seating changes conflict. Revise and confirm the plan.
cli-error-member-has-open-tasks = Resolve the Member's open Tasks before vacating the seat.
cli-error-handover-set-changed = The Tasks to hand over changed. Refresh and confirm the seating plan.
cli-error-coordinator-role-required = Keep the Coordinator Role occupied in the seating plan.

cli-error-service-manager-unavailable = The login service manager is unavailable. Execute this command in your logged-in user session with its service manager available.

cli-error-service-worker-path-empty = The invoking PATH contains no usable absolute directories. To fix this, run azami worker install from the terminal with the PATH you want the Worker to use.
cli-error-service-configuration-invalid = The service configuration is invalid. Check absolute executable, configuration, and runtime paths.

cli-error-service-definition-conflict = The service files or loaded job do not match the owned definition. Inspect them before making changes. If this service was installed with an older Worker start command, run azami worker uninstall with the old executable, then azami worker install with the new one. Do not edit the owned files to bypass this check.
cli-error-service-directory-writable = Other users can write to { $path }. Use chmod go-w on this directory before retrying.
cli-error-service-directory-not-private = The Worker state directory { $path } needs owner-only access. Set this directory to mode 0700 before retrying.
cli-error-service-configuration-ancestor-unsafe = Azami cannot trust the configuration directory ancestor { $path }. If the Worker unit is already registered, ask the administrator to check the existing path. If no unit is registered, set XDG_CONFIG_HOME to a trusted absolute directory you own.

cli-error-service-start-failed = The service did not start. Inspect its status and retained logs before retrying.

cli-error-service-stop-timeout = The Worker has not stopped within 30 seconds. No replacement was started and no force kill was sent.

cli-error-service-operation-failed = The service operation failed. Inspect its status and retained files before retrying.
cli-error-service-activation-busy = The Worker could not reach a safe point. Retry azami worker install when it is ready.
cli-error-service-activation-target-changed = The installed Worker executable changed during activation. Check worker status before retrying.
cli-error-service-activation-uncertain = The Worker replacement could not be confirmed. Inspect worker status before taking another action.
cli-error-service-activation-replacement-waiting = The previous Worker stopped sending messages. Delivery stays paused while the replacement checks that the server is ready.
cli-error-service-activation-replacement-unsupported = The server does not support safe Worker replacement. Check Worker status with azami worker status.

cli-error-service-foreground-worker = A foreground Worker is running. Stop it yourself with Ctrl+C, then install or restart the login service.

cli-error-service-provider-unavailable = The selected Herdr socket is unavailable or did not answer as Herdr. Start Herdr at that path before installing.
cli-error-service-provider-pane-unverified = Worker installation stopped before registration because the default Herdr socket could not verify the current pane. Find the socket of the Herdr session containing this pane, then run azami worker install with AZAMI_WORKER_PROVIDER_SOCKET set to that path.

cli-command-worker-install = Start the enrolled Worker at login or refresh its saved PATH.

cli-command-worker-status = Inspect the owned login service, process, and logs.

cli-command-worker-restart = Gracefully stop and restart the owned login service. Restart after changing the Worker display name.

cli-command-worker-uninstall = Remove the owned login service, retaining enrollment and logs.

cli-service-plan = Worker login service plan:

cli-service-verified = Herdr verified. This socket will be saved.

cli-service-selected = Selected build

cli-service-running = Running delivery Worker build

cli-service-supervisor-build = Supervisor build (retained until service restart)

cli-service-status = Worker status

cli-service-login = Starts after login. Does not respawn after a crash.

cli-service-absent = No login service is installed. Enrollment and logs are retained.

cli-service-unknown = unknown

cli-service-provider-wait = The configured terminal adapter is unavailable at the saved socket. Check its configuration or disable the optional integration. If the socket moved, run azami worker uninstall, then set AZAMI_WORKER_PROVIDER_SOCKET to the new socket when running azami worker install. Enrollment and receipts are retained.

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
cli-repair-local-credential = Azami found no configured Operator credential here. A Member seat does not supply Operator credentials. Ask the Operator once to run the prepared command in their configured terminal. For Team creation, include the name, Formation file and initial seats. Never look for, request, display or transfer credentials.
cli-repair-remote-credential = The server rejected the supplied credential. Ask the Operator to verify its enrollment and permissions using their configured terminal.
cli-worker-pairing-operator-rejected = The server rejected the Operator token supplied on standard input. Check that it is the Operator token for this server, then supply it on standard input.
cli-worker-pairing-operator-reference = The Operator token supplied on standard input was not sent. You passed a 1Password reference without resolving it. Resolve it and supply the token value on standard input.
cli-worker-pairing-operator-invalid = The Operator token supplied on standard input has an invalid format and was not sent. Check the token and supply it on standard input.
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
cli-pairing-node = Node ID
cli-pairing-input = Pairing input
cli-pairing-next = On the Worker machine: { $command }
    When prompted, paste only the pairing input.
cli-join-prompt = Paste the pairing input and press Enter (input is hidden):
cli-pairing-operator-prompt = Paste the Operator token and press Enter (input is hidden):
cli-operator-token-input-cancelled = Operator token entry was cancelled. No request was sent.
cli-operator-token-input-failed = Could not read the Operator token with echo disabled or restore the terminal. No request was sent. Check your terminal settings, then use hidden terminal input or redirect standard input from a private token file.
cli-error-worker-pairing-interrupted = Pairing was interrupted while awaiting confirmation from the server. { -worker-pairing-recovery }
cli-error-worker-pairing-outcome-unknown = The server did not confirm the result of Worker pairing. { -worker-pairing-recovery }
-worker-pairing-recovery = The server may have issued a pairing input. If none was displayed, run azami worker pairing again to get a fresh one. Any unseen pairing input expires on the server.

cli-error-worker-input-cancelled = Worker pairing input was cancelled. No enrollment was attempted.
cli-error-worker-input-failed = Could not read hidden Worker pairing input or restore terminal settings. Check the terminal before retrying; no enrollment was attempted.

cli-error-worker-enrollment-interrupted = The wait for Worker enrollment was interrupted. { -worker-enrollment-recovery }
cli-error-worker-enrollment-outcome-unknown = The server did not confirm the result of Worker enrollment. { -worker-enrollment-recovery }
-worker-enrollment-recovery = Enrollment may have completed on the server. No new credential was saved. Do not reuse the pairing input. Verify any previously saved credential with azami worker recover SERVER. This only checks that saved credential. Before attempting enrollment again, ask the Operator to revoke the Node ID from the pairing output with azami worker revoke SERVER NODE, then issue fresh pairing input.
cli-error-worker-revocation-interrupted = The wait for Worker revocation was interrupted. { -worker-revocation-recovery }
cli-error-worker-revocation-outcome-unknown = The server did not confirm the result of Worker revocation. { -worker-revocation-recovery }
-worker-revocation-recovery = The server may have revoked the Node. Verify the original server and Node ID, then run azami worker revoke again with that same server and Node ID. Revoking the same Node twice is safe.

cli-heading-advanced = Advanced
cli-command-pane = Inspect observed panes.
cli-command-list = List observed panes before choosing seats.
cli-command-server-start = Start the central server.
cli-command-worker-start = Start the enrolled Node Worker. The optional [worker].display_name setting labels this Node in authorized seat views.
cli-worker-display-name-invalid = Worker display name ignored. Check [worker].display_name in the selected Worker configuration.
cli-command-check-ready = Check the loopback readiness endpoint and exit.
cli-command-install-hooks = Install delivery receipt hooks for Claude Code and Codex.

cli-command-create = Give a Member a bounded Task.

cli-command-member = Show and manage Team membership.
cli-command-current = Discover active seats for the current local pane.
cli-member-current-empty = No active seat was found. Ask the Operator or coordinator to seat this agent. Confirm your seat from the agent pane after seating. Keep Operator credentials with the Operator.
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
cli-command-skills-status = Inspect skill ownership and revisions.
cli-command-skills-uninstall = Remove unchanged owned skills.
cli-command-skills-show = Read bundled role guidance offline.
cli-option-agent = Select codex or claude; both role skills are included.

cli-skills-agent-required = No supported agent detected; select --agent codex or --agent claude.
cli-skills-home = HOME must be an absolute existing directory.
cli-skills-layout = Unsupported skills layout at { $path }. Use separate standard folders or azami skills show. No layout was repaired.
cli-skills-codex-home = CODEX_HOME does not resolve to an existing directory. Set it to the Codex directory you intend to use, or unset it to use the default. Then run azami skills status.
cli-skills-codex-disabled = Codex configuration disables { $skill }. Review { $path } before installing, or read azami skills show.
cli-skills-codex-disabled-status = Disabled in Codex configuration at { $path }. Review the rule before installing for Codex.
cli-skills-codex-disabled-skipped = Skipping { $skill } for Codex. It is disabled at { $path }.
cli-skills-codex-config-ignored = Ignored invalid Codex skill settings in { $path }. Review the skills.config entries.
cli-skills-linked = The skills parent is a symbolic link: { $path }. Its target was not changed. Use separate standard folders, or read azami skills show.
cli-skills-recovery = Preserved interrupted or changed files at { $path }. Retry azami skills install. If still refused, save and move the indicated files aside before retrying.
cli-skills-duplicate = Duplicate skill discovery at { $path }; nothing was changed. Use separate standard folders or azami skills show.
cli-skills-conflict = Preserved foreign, edited or linked skill files at { $path }. To update, save and move the local files aside first.
cli-skills-busy = Another skills operation owns the lock at { $path }.
cli-skills-io = Could not complete the operation at { $path }; earlier destinations may have completed. Inspect skills status and retry skills install.
cli-skills-choose-role = Choose coordinator for coordination or member for bounded recipient work.
cli-skills-scope = Inspected standard personal folders and the current workspace, not future workspaces.
cli-skills-next = Update: azami skills install. Use a fresh session and explicitly invoke the role skill; uninstall does not clear loaded conversation context.
cli-skills-target = Install target
cli-skills-state-current = current
cli-skills-state-outdated = outdated
cli-skills-state-modified = modified
cli-skills-state-foreign = foreign
cli-skills-state-absent = absent
cli-skills-state-incomplete = incomplete

cli-skills-retained = Retained files (not loaded as skills; inspect before manual removal):

cli-skills-cross-device = Skills at { $path } are on a different filesystem from HOME backups. Cross-filesystem installation is unsupported; files were preserved. Use azami skills show.

cli-error-member-selection-no-match = No active seat matches. Use azami member show to check your seats. If retrying, confirm the original Team ID in the record and keep that Team on retry.
cli-error-member-pane-unseated = This pane has no active Member seat. Open a seated pane to act as a Member.
cli-error-member-selection-ambiguous = Several seats match. Use azami member show and choose the intended Team explicitly with --team.
cli-error-member-selection-candidates = Several seats match. Specify the intended Team with --team. Candidates include { $candidates }.

cli-member-added = Added { $count } Members.
cli-error-member-add-role-unavailable = That Role is occupied. Use team show to find a vacant Role on the selected Team.
cli-error-member-add-role-unknown = That Role is unknown on the selected Team. Use team show to find its vacant Roles.
cli-error-member-add-mixed-modes = --new-role creates a Role. --add and positional ROLE@LABEL fill existing vacant Roles. Invoke the two modes separately.
cli-error-member-add-missing-target = Provide ROLE@LABEL as a positional argument or with --add to fill a vacant Role. Use --new-role ROLE@LABEL to create a Role and seat its first Member.

cli-option-add = Add only to vacant Roles, with automatic Member IDs; repeat ROLE@LABEL entries.

cli-service-codex = Codex executable (saved service environment)
cli-service-path-restart = Saved the new PATH. To apply it to the running Worker, run azami worker restart.
cli-service-path-next-start = Saved the new PATH. It will apply the next time the Worker starts.
cli-service-saved-path = Uses the saved PATH. To change it, run azami worker install from the intended terminal.
cli-service-codex-unavailable = No usable Codex queue command was found in the saved PATH. Installation can continue, but delivery to Codex windows will not work. Make codex and its dependencies available on PATH, then run azami worker install.
cli-service-minimal-path = The saved PATH contains only system directories. To include tools installed elsewhere, run azami worker install from the intended terminal.

cli-error-team-not-found = The Team does not exist. Verify the Team ID and server origin.

cli-error-team-actor-required = Use a credential authorized for this Team operation.
cli-error-task-read-actor-required = This seat cannot read the requested Task Reports. Ask the Task assignee or Team coordinator to run the command below from their seat and share the Report.

cli-error-team-ended = The Team has already ended.
cli-error-ledger-read = The server could not read the Team Ledger. Ask the Operator to check the storage connection. { -cli-server-check-ready-location }
cli-error-ledger-history-unreadable = The server could not reconstruct the Team from its recorded history. Ask the Operator to check the server logs before trying again. { -cli-server-check-ready-location }
cli-error-target-member-not-seated = The target has no usable seat. Check the Team before selecting a target again.
cli-error-target-seat-unavailable = The selected window has no usable seat. Refresh the available windows before choosing a target.
cli-error-target-observation-stale = The window status has not refreshed yet. Wait for the Worker to refresh it before confirming a new selection.
cli-error-target-selection-changed = The selected window or session changed after it was observed. Refresh the Team and select the target again.
cli-error-worker-retirement-unsupported = The server or Worker generation cannot confirm safe retirement. Inspect Worker status before attempting replacement.
cli-error-worker-retirement-stale = The retirement request no longer matches the current Worker generation or pause. Inspect Worker status before attempting replacement.
cli-error-worker-retirement-pending = The server still has unresolved Delivery evidence, such as a pending Receipt. Inspect Worker status before attempting replacement.
cli-worker-retirement-not-paused = Could not confirm that the previous Worker paused delivery.
cli-worker-retirement-released = The previous Worker resumed delivery.

cli-error-team-has-open-tasks = Resolve the Team's open Tasks before ending it.

cli-run-members-self = Below: your own details only (summary scope is unchanged)
cli-run-members-all = Below: all seated Members in this Team
cli-run-members-unavailable = Member overview unavailable
cli-run-members-role = Role
cli-run-members-window = Window
cli-run-members-open = Open Task
cli-run-members-closed = closed
cli-run-members-canceled = canceled
cli-run-members-report = Last authored report
cli-run-members-cancellation = Last canceled
cli-run-members-observation = Observation
cli-run-members-codex-thread-missing = Delivery deferred. Check that the pane and Worker use the same Codex store.
cli-run-members-current = continuous
cli-run-members-stale = stale
cli-run-members-unknown = unknown
cli-run-members-no-observation = no observation
cli-run-members-received = receipt age
cli-run-members-guidance = Observations do not establish Task progress or stopping. Receipt age is not sample age. No report does not mean no question. Inspect the named window if reports do not explain it.
cli-run-members-template = Report template: replace TASK_ID with a complete ID above.
cli-run-members-state-open = open
cli-delivery-recovery = Task { $task }: Delivery { $delivery }, attempt { $attempt }: { $state ->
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
cli-task-list-reported-input-unconfirmed = Task { $task }: Delivery { $delivery }, attempt { $attempt }: Report recorded (automatic input unconfirmed). Do not resend or enter the Task again.
cli-recovery-more-in-task-list = See { $command } and follow its pagination cursor for more recovery details.

worker-task-cancellation = Canceled Task { $task }{ $scope }
    This Task is canceled. No further work or Report is requested for it. Authorized replacement work is unaffected. Read cancellation history: { $task_list } --all
    This notice does not stop running tools or roll back their effects. Reason:

cli-cancellation-notice = Cancellation notice { $delivery } for { $task }: { $state }. This does not confirm that prior work stopped.

cli-cancellation-worker-unsupported = This Worker does not support cancellation notices. Update the Worker for future notices. This deferred notice will not be resent automatically. Check azami task list --all.

cli-error-task-selection-no-match = No open Task is assigned to this Member. Use azami task list and specify --task.
cli-error-task-selection-ambiguous = Several open Tasks are assigned to this Member. Use azami task list and specify --task.
cli-error-task-selection-candidates = Several open Tasks are assigned to you. Specify --task for the intended Task. Candidates include { $candidates }.
cli-error-task-full-id-required = The short Task reference is unavailable. Select the original Team or ask the sender which Team to use. Open its history with azami task list --team TEAM --all --json, and use the full Task ID.

cli-self-default = Omit selectors to use your own seat. For multiple seats, use --team; team list and pane list are exceptions.

cli-command-team = Manage a Team.

cli-command-team-create = Create a named Team with initial seating.
cli-example-team-create =
    To start a Team, run this from a ready agent pane with no seat on an enrolled Worker. Enrollment supplies access.
    Example: azami team create example --formation formation.toml --seat lead=lead@lead
    Seat the Formation's coordinator in the pane running the command, using its unique label. Repeat --seat for other Roles.
    Use 1–63 lowercase ASCII letters or digits with single hyphens between groups. Choose a name unique among the Operator's active Teams.

cli-command-team-show = Inspect Team state, including open Task IDs for each visible Member. Member seats show their Node IDs and any configured Worker display names.

cli-command-team-rename = Rename a Team using its immutable Team ID.
cli-command-team-close = Close an explicit Team that satisfies its closure conditions.

cli-command-team-list = List active same-owner Teams across machines.

cli-command-team-abandon-input = Record an unknown Delivery input outcome after its input reservation and grace period expire.

cli-command-member-show = Use azami member show without a target to list your verified seats. Use coordinator to inspect the coordinator seat. Each visible seat shows its Node ID and any configured Worker display name.

cli-command-member-list = List Members. From a seated pane, use --team to list Message recipient IDs in that active Team.
cli-member-message-recipients = Message recipients (Member | Role | Window)
cli-message-recipient-candidates = Available recipients (Member | Role)

cli-command-member-add = Fill vacant Roles or create Roles with --new-role. Use team show for vacant Roles from the Formation and later additions. Use pane list for window labels.

cli-command-member-delete = Remove explicit seats atomically and retain all records. Unfinished Tasks block removal. Never reuse retired Member IDs.

cli-command-member-move = Move Members and their sessions atomically using ROLE=MEMBER. Unfinished Tasks block moving; this does not transfer Tasks or recover conversations.

cli-command-task-create = Give a Member a bounded Task. State the recipient explicitly. Put request details in --summary and leave standard input empty.

cli-command-task-write = Write --kind progress|result from standard input. With one open Task assigned to you, use task write -k result without a Task ID.

cli-command-task-read = Read the latest Report for a Task. With one open Task assigned to you, omit its ID. Use --history to page through all Reports.

cli-command-task-list =
    List open Tasks. Use --json for allowed paths and acceptance criteria.
    Result submitted means a Result has arrived and the Task is still open.
    Use --all for closed and canceled Tasks, cancellation notices, and Delivery history.

cli-command-task-close = Accept the result and close an explicit Task.

cli-command-task-cancel = Cancel an explicit Task and record the reason.

cli-command-task-wait =
    If Reports arrive in your conversation, end your turn while waiting. Use azami task wait -p from a coordinator seat without direct delivery, or to wait in a script. It includes Tasks added while waiting. Add --team if needed.
    Name Task IDs to narrow the wait. Without -p, wait returns Results only. Repeat to resume when Azami can verify the last Report for the same seat and filter. Use --after=0 to replay after a restart that restores the seat.
    Use task read to reread Reports or check uncertain delivery.

cli-example-member-add = Use azami pane list for window labels (no --operator from a seat). For identity_pending, ask the person in that pane to complete one turn, then inspect again.
cli-examples-member-add =
    Fill a vacant Role
      azami member add --add review@review-pane
    Create a Role and seat its first Member
      azami member add --new-role docs@docs-pane

cli-root-short =
    Human setup and maintenance: azami help setup
    Detailed help: azami --help
    Version: -v, --version

    For agents
      Coordinator: azami skills show coordinator
      Member: azami skills show member
      Seat unknown: azami member show
      Already loaded the relevant skill? You do not need to read it again.

cli-root-long =
    Use azami <object> --help for verb descriptions, targets and defaults.
    Human setup and maintenance: azami help setup

    Task reports
      task write requires --kind progress or --kind result; the body comes from stdin.
      Use progress for questions and blockers.
      task read reads report bodies. task list --json shows scope and acceptance. Use task list --all for cancellations.
    Work missing?
      Check task list → member show → team show for unread work and the seat.
      If a check is blocked, ask the coordinator; do not seek Operator credentials.
      If delivery remains unclear, ask a human for worker status (help setup if unavailable).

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
      Worker logs: azami worker status shows the platform's log command;
          macOS: ~/Library/Application Support/azami/org.azami.worker; Linux: user journal.
      Environment variables: docs/configuration.md and the shared-config key registry;
          use azami config explain for effective public settings and sources. Never print tokens.

    For agents
      Coordinator: azami skills show coordinator
      Member: azami skills show member
      Seat unknown: azami member show
      Already loaded the relevant skill? You do not need to read it again.

cli-agent-footer =
    For agents
      Coordinator: azami skills show coordinator
      Member: azami skills show member
      Seat unknown: azami member show
      Already loaded the relevant skill? You do not need to read it again.

cli-error-explicit-team-seat-unavailable = No active seat matches. If the source Team ended, ask its administrator to inspect the record with { $command }. Keep the original Team on retry.

cli-error-member-reconnect-required = Your seat still refers to the old window. Reconnect from this conversation, then repeat the original command.

cli-error-missing-target = Provide a nonempty target using { $flag }.

cli-error-conflicting-target = The targets specified by position and { $flag } disagree.

cli-error-task-create-stdin-not-supported = Put Task details in --summary and leave standard input empty.

cli-option-team = Select an active Team by its exact name or select a Team by its immutable ID.

cli-option-move-entry = Move a Member to the destination Role using ROLE=MEMBER.

cli-error-reserved-member-id = Member IDs self and coordinator are reserved in any letter case. Choose another Member ID.

cli-option-operator = Use explicit Operator authority.
cli-option-machine = Filter by immutable machine ID.
cli-repair-missing-subcommand = Choose a verb listed in this command’s help.

cli-root-shape = azami <object> <verb>
cli-details-team = Targets and authority: --team accepts an active name or an immutable ID. Member commands default to your verified seat. Rename, close, and abandon-input require an immutable Team ID. Use --operator only for commands that support it. List spans authorized Teams and can filter by machine.
cli-details-member = Targets and authority: --member selects the person, not the acting seat. Show defaults to your verified seats. --team narrows to one Team. Add, delete and move require explicit entries.
cli-details-task =
    Targets and authority: --team selects your verified seat's Team. List shows your assigned work. From a coordinator seat, list shows the Team's open Tasks, and wait without Task IDs watches all of them. Write and read can omit --task only for one currently held open Task. Create requires a recipient. Close and cancel require explicit Task IDs.

    To read a Report that has already arrived, find its Task ID in the list, then use it as TASK:
      azami task list --team TEAM
      azami task read TASK --team TEAM
cli-details-message = Targets and authority: --team selects your verified sending or reading seat. Cross-Team writes address the other Team’s coordinator. Read is limited to Messages you sent or received.
cli-details-pane = Targets and authority: list uses authorized panes across your verified seats. --machine filters by machine ID. Use --operator to inspect as the Operator.
cli-details-skills = Targets and authority: show accepts a role and works offline. Installation, status and removal apply to local skill files; see azami help setup.
cli-error-hook-ownership-conflict = Azami could not verify the existing receipt hook in { $path }. Review the entries there. Remove a stale entry only after confirming its purpose, then run azami hooks install again.
cli-error-service-executable-unavailable = The saved Worker executable is unavailable at { $path }. Restore an executable at that exact path, then retry azami worker install. The registration and process were left as found.

cli-service-delivery-child = Worker delivery process PID
cli-service-activation-pending = A committed Worker activation is pending.
cli-service-receipt-intake-fault = The Worker host could not save a hook receipt.

cli-option-new-role = Create one new Role and seat its first Member. Repeat --new-role ROLE@LABEL for each pair.
cli-error-member-add-role-exists = That Role already exists. Choose a new Role ID, or use member add without --new-role for an existing vacant Role.
cli-team-added-roles = Added Roles: { $roles }
cli-team-vacant-roles = Vacant Roles: { $roles }
picker-role-added = (added Role)

cli-join-existing-node = Previous Worker enrollment on { $origin }, Node { $node }.
cli-join-no-active-seats = This Node has no active Team seats.
cli-join-active-team = Team { $team }, seats on this Node: { $count }.
cli-join-impact-unknown = Existing enrollment on { $origin }. Its Node and active seats could not be verified. Ask an Operator to check before replacing it.
cli-error-worker-replacement-required = Settle Tasks and remove or move seats as needed before replacing this enrollment. Keep the same identity with azami worker recover SERVER. To intentionally replace it without a prompt, rerun join with --replace.
cli-join-confirm-replacement = Replace the existing enrollment? Type yes and press Enter to continue, or press Enter to keep it (input is hidden).
cli-join-replacement-completed = Worker enrollment saved. After settling existing work and seats, ask the Operator to revoke the previous Node.
cli-join-revoke-old-node = On the previous server, run { $command } with the Operator token on standard input.
cli-join-revoke-unknown-node = Identify the previous Node on { $origin }, then run azami worker revoke SERVER NODE with the Operator token on standard input.
cli-error-worker-enrollment-busy = Another local enrollment or recovery is in progress. Wait for it to finish before trying again.
cli-option-replace = Explicitly replace an existing local Worker enrollment.
cli-error-worker-input-empty = The input is empty. Supply the pairing input or Operator token on standard input as described in the command help.
cli-error-worker-stdin-unreadable = Could not read the Worker input from standard input. Check that the input file or pipe is readable and try again.
cli-error-worker-input-encoding = The Worker input on standard input is not valid UTF-8. Copy the original pairing input or Operator token again and supply only its first line.
cli-error-worker-input-too-long = The first line of Worker input exceeds the 4 KiB limit. Supply only the pairing input or Operator token on standard input.
cli-error-worker-pairing-terminal = Worker pairing needs terminal standard output to display the one-time secret. In a terminal, repeat the command without redirecting standard output and without --json.
cli-error-worker-node-id = The Node ID must be nonempty and contain only hexadecimal digits. Use the Node ID from the pairing output or Worker status.
cli-worker-enrolled = Enrolled Worker Node { $node } for { $origin }.
cli-worker-recovered = Verified the Worker enrollment and saved server origin { $origin }.
cli-worker-revoked = No active Worker registration remains for Node { $node } on { $origin }.
cli-hook-settings-updated = Installed the receipt hook in { $path }.
cli-hook-settings-current = The receipt hook is already configured in { $path }.

cli-service-admission-awaiting-child = Delivery is paused while the Worker starts.
cli-service-admission-connecting = Delivery is paused while the Worker connects to the server.
cli-service-admission-server-unavailable = Waiting for the server connection. Delivery stays paused while the Worker reconnects.
cli-service-admission-server-incompatible = Delivery is paused because the Worker and server do not share the required delivery or pane monitoring features. Check their versions and the Worker logs below.
cli-service-admission-preparing-observations = Delivery is paused while the Worker checks the available panes.
cli-service-admission-observation-failed = The Worker could not check the available panes, so delivery remains paused. Check that Herdr is running and inspect the Worker logs below.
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
cli-command-message-list = List Messages you sent and their latest recorded delivery status.
cli-option-message-list-sent = List sent Messages.
cli-option-message-list-undelivered = Show only Messages still waiting or with an unknown delivery outcome.
cli-command-message-read = Read the latest received Message. Use --history to browse received Messages or give a Message ID for an exact read. Output may remain in transcripts and saved files after the server deletes the body.
cli-example-message-write =
    Coordinators can find other Team coordinators using the team_name or team_id column of azami team list.
    Pass the recipient Team name or ID as the positional argument. --team selects your own source Team.
    Send: azami message write target < message.txt
    Use a Team ID for a saved address or a Team named coordinator or member: azami message write run:target < message.txt
    All coordinators except yourself: azami message write --all < notice.txt (add --operator to include every coordinator).
    Send a new Message to a Role on the same Team: azami message write member lead --team TEAM < message.txt
    Reply to the sender shown by azami message read: azami message write member --member-id MEMBER_ID --team TEAM < reply.txt
    Use azami member list --team TEAM to find other recipient Roles and Member IDs.
    Check a previous write: azami message write --team run:source -c COMMAND </dev/null
cli-example-message-read =
    Read from your seat: azami message read 1a2b3c4d
    To reply across Teams, pass the source Team ID shown on the left as the destination:
    azami message write run:original-source < reply.txt
    This addresses the Team's coordinator. For a same-Team reply, use the shown source Member ID with azami message write member --member-id MEMBER_ID --team TEAM < reply.txt.
cli-example-team-list-message =
    The team_name and team_id columns supply destinations for azami message write.
    An empty coordinator_node_id means the Team has no seated coordinator to receive a Message.
cli-option-message-page-size = Return 1 to 50 Messages per history page. The default history page size is 20.
cli-option-message-destination = Choose a recipient Team name or ID, coordinator, or member followed by a Role or Member ID.
cli-option-message-member = Choose a recipient by exact Role or Member ID.
cli-option-message-id = Read one full Message ID or eight hex digits. Omit it to read the latest received Message.
cli-option-message-command-id = Look up an earlier write using its original Command ID and sender scope. For a recorded send, the original sender can also use eight hex digits. Use </dev/null and omit the destination. To send a new Message, omit --command-id.
cli-message-lookup-with-write-input =
    The Message was not sent. --command-id is only for looking up an earlier write and cannot be combined with a destination or body input.
    To send the body, omit --command-id.
        azami message write DESTINATION --team=TEAM < message.txt
    To look up the earlier write, use its original Team and Command ID.
        azami message write --team=TEAM --command-id=COMMAND </dev/null
cli-message-invalid-destination = Use a Team name or Team ID as the destination. To address a Member, use member followed by the role, or member with --member-id.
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
cli-message-lookup-full-id-required = The short reference cannot identify a recorded send. Use the full Command ID from the send result with the original Team or Operator mode.
cli-message-full-id-required = The short Message reference is unavailable. Select the original Team or ask the sender which Team to use. Open azami message read --team TEAM --history --json. Follow the page token if needed and use the full Message ID.
cli-message-page-invalid = This page token cannot be used for the current mailbox. Start again from the first page.
cli-message-rate-after = The write rate limit was reached before recording. Wait at least { $seconds } seconds before deciding whether to send again.
cli-message-rate = The write rate limit was reached before recording. Wait before deciding whether to send again.
cli-message-capacity = Capacity was exhausted before recording. Maintenance can free capacity for a new send.
cli-message-pending = The outcome is pending. The preparation has at most { $seconds } seconds remaining. Repeat the lookup.
cli-message-incompatible = This server does not support the Message operation. Check that the client and server releases match.
cli-message-exact-recipient-unsupported = The connected Azami Server does not support --member-id. Ask the Operator to update the Server to a release that supports exact Message recipients, then run the original command again. The command below shows the local CLI version.
cli-message-lookup-connection = The lookup could not obtain a server reply. The write outcome is still unknown.
cli-message-connection = The operation could not obtain a valid server reply. Check the connection and command help.
cli-message-recorded = Recorded Message
cli-message-notice = Pane notice
cli-message-delivery-waiting = Waiting
cli-message-delivery-handed-off = Handed off to the window
cli-message-delivery-codex-queued = Accepted into the Codex queue
cli-message-delivery-codex-awaiting-pickup = Waiting for the conversation to start reading it
cli-message-delivery-codex-queued-reason = Codex reads queued messages in order after its current work
cli-message-delivery-started = Started reading
cli-message-delivery-unknown = Unknown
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
cli-message-announcement-read = Recipients can use azami message read from their verified seat.
cli-message-notice-binding-changed = Held because the observed pane or session differs from the recipient’s seat.
cli-message-notice-observation-unavailable = Held while the recipient’s pane and session observation is unavailable.
cli-message-notice-retrying = Held until the Worker can retry the notice.
cli-message-notice-short-binding-changed = Held: seat changed
cli-message-notice-short-observation-unavailable = Held: observation unavailable
cli-message-notice-short-retrying = Held: retry pending
cli-message-notice-follow-up = Contact the recipient another way or ask their Operator to use azami team show --operator --team { $team } to check the seat.
cli-message-announcement-follow-up = Contact affected recipients another way or ask their Operators to check their seats.
cli-message-body-missing = The ledger contains the Message record, but its body is missing before the retention deadline. Ask the Server operator to check the ledger and its backup.
cli-message-recorded-output = The Server recorded the Message, but its receipt could not be written to standard output. Use the lookup command to recover the receipt without sending again.
cli-error-invalid-team-selector = Use an exact active Team name or an immutable Team ID beginning with run:.
cli-error-team-create-inspect-owner = If you have no verified seat in the new Team, ask its owning Operator to inspect the same Team ID in their own terminal with --operator.
cli-error-team-name-invalid = Use 1 to 63 lowercase ASCII letters or digits with single hyphens between segments.
cli-error-team-name-conflict = Another active Team owned by this Operator already uses that name. Choose a different name.
cli-error-team-name-not-found = No authorized active Team matches that name.
cli-error-team-name-ambiguous = More than one authorized Team matches. Replace the positional target or --team value with one of these IDs. If both are present, make them agree or keep one.
cli-error-team-name-ambiguous-candidates = More than one authorized Team matches. Replace the positional target or --team value with one of these IDs. If both are present, make them agree or keep one. Candidates: { $candidates }
cli-error-team-target-id-required = The write was not submitted. Inspect the Team by ID. To recover an earlier attempt, use only its original verified Team ID and Command ID. If the original ID is unknown, inspect the original records.
cli-error-team-rename-authority-lost = The original coordinator placement is no longer authorized. Ask the owning Operator to run the inspection in their own terminal.
cli-error-team-rename-unknown = The outcome of Command ID { $command } is unconfirmed. Use its original Team ID, Command ID, actor mode, and new name to reconcile. The current Team name alone does not confirm this command committed.
cli-team-name = Team name: { $name }
cli-error-operator-create-origin-required = No server address is set. To use the address saved for this machine's Worker, run the command below.
cli-run-renamed = Team { $run } renamed (command { $command }).
cli-named-team-recorded = Team { $name } ({ $run }) recorded with Command ID { $command }.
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

herdr-picker-tab-picker = Picker
herdr-picker-tab-teams = Teams
herdr-picker-tab-settings = Settings
herdr-picker-tab-controls = ←→ tabs
herdr-picker-tabs-help = q close
herdr-picker-draft-help = ↑↓ pane  e role  ↵ form  l place  r refresh  f file  n name  q close
herdr-picker-seated-help = ↑↓ pane  l place  r refresh  q close
herdr-picker-place-nearby = This workspace and repository
herdr-picker-place-elsewhere = Other locations on this machine
herdr-picker-place-remote = Other machines
herdr-picker-seat-team = Team
herdr-picker-untitled-tab = Untitled tab
herdr-picker-activity-idle = idle
herdr-picker-activity-working = working
herdr-picker-activity-blocked = waiting for human confirmation
herdr-picker-activity-unknown = unknown
herdr-picker-source-unavailable = This window is unavailable for Team creation. Refresh with R to check its seat.
herdr-picker-edit-help = ↵ apply
herdr-picker-review-help = q back
herdr-picker-review-resize = Make this window larger to review every seat.
herdr-picker-teams-help = ↑↓ select  ↵ detail  r refresh  m more  q close
herdr-picker-file = Team definition file
herdr-picker-name = Team name
herdr-picker-team-id = Team ID
herdr-picker-roles = Roles
herdr-picker-coordinator = coordinator
herdr-picker-ready = Ready
herdr-picker-identity-pending = Identity pending
herdr-picker-stale = Stale
herdr-picker-unavailable = Unavailable
herdr-picker-observed = Observed
herdr-picker-vacant = Vacant
herdr-picker-no-panes = No pane observations to display. Check the Worker connection, then press R.
herdr-picker-pending-help = Interact with the agent in this pane once, then press R.
herdr-picker-stale-help = Check the Worker connection for this pane, then press R.
herdr-picker-unavailable-help = Check the Worker and agent in this pane, then press R.
herdr-picker-incompatible = The server does not support this read. Use matching Azami builds, then press R.
herdr-picker-denied = This Operator cannot read the selected data. Check the configured account before retrying.
herdr-picker-read-error = The server did not return this view. Check the connection, then press R.
herdr-picker-read-timeout = Some Picker information could not be read in time. Press R to refresh.
herdr-picker-roles-loading = Loading
herdr-picker-roles-unread = Could not read
herdr-picker-changed = A selected binding changed. Unchanged choices were kept. Review the seating again.
herdr-picker-file-error = Cannot load a valid Team definition file. Press F and check the file and its Role definitions.
herdr-picker-required = A Team definition file and name are required. Use F and N.
herdr-picker-conflict = A Role or pane is selected more than once. Change the conflicting choices.
herdr-picker-coordinator-required = The coordinator seat is empty. Assign its Role to a ready pane.
herdr-picker-review = Review initial seating
herdr-picker-review-unseated = Unseated
herdr-picker-secret = Remove the credential from the Team name or Formation, then review again.
herdr-picker-empty-teams = No active Teams in this directory.
herdr-picker-teams-unavailable = Team directory unavailable.
herdr-picker-settings-readonly = Effective settings · read only
herdr-picker-settings-error = Cannot read Azami settings. Check azami config explain, then reopen.
herdr-picker-endpoint = Server
herdr-picker-endpoint-help = No server is configured. Set server_url and reopen.
herdr-picker-source = Server source
herdr-picker-language = Language
herdr-picker-language-en = English
herdr-picker-language-ja = Japanese
herdr-picker-shortcut = Open shortcut (Herdr config)
herdr-picker-shortcut-unknown = Cannot read the Herdr shortcut settings.
herdr-picker-authority = Connection credential
herdr-picker-operator = Operator
herdr-picker-operator-missing = Use azami operator save in a terminal, then reopen.
herdr-picker-operator-unreadable = Cannot read Operator credentials. Check the keyring or credential file.
herdr-picker-operator-endpoint = Check the server URL in Azami settings, then reopen.
herdr-picker-keyless = Open without a binding: herdr plugin action invoke azami.open
herdr-picker-binding = To add a shortcut, bind azami.open to an unused key in Herdr.
cli-error-task-close-input-unresolved =
    This Task cannot be closed yet. Azami has not confirmed that it reached the member's window. Check the Receipt with the command below, then run the same command again once it is recorded.
    If the outcome remains unknown after the input reservation and grace period expire, the Team coordinator can follow azami team abandon-input --help.
cli-error-task-close-input-active = The Result is recorded. Repeat the same task close command after the input reservation and grace period expire.
cli-delivery-deferral-history = Past deferral for Task { $assignment }, Delivery { $delivery }: { cli-delivery-reason }.
cli-service-install-unchanged = The Worker is already running the selected executable.
cli-service-install-switched = Switched the Worker to the selected executable.
cli-service-install-unconfirmed = Could not confirm the Worker switch. Check azami worker status.
cli-service-install-left-stopped = The Worker is still stopped.

formation-recovery-waiting = Waiting for the Azami server to respond.

herdr-picker-review-create-help = ↑↓ Message  c create Team  q back
herdr-picker-source-pane = This window
herdr-picker-name-invalid = The Team name is invalid. Press N and use 1–63 lowercase letters or digits with single hyphens between them.
herdr-picker-create-connect = Could not connect to this window's Worker. Check azami worker status, then press R.
herdr-picker-create-window = The launching window is unavailable. Open Picker from a vacant, ready agent window.
herdr-picker-coordinator-local = Seat the coordinator in the window marked This window, then review again.
herdr-picker-create-name-conflict = Team creation refused. The name is in use. Press N to choose another name.
herdr-picker-create-changed = Team creation refused. A selected window changed or is occupied. Press R and review the seats again.
herdr-picker-create-denied = Team creation refused. The Worker or launching window is no longer authorized. Check azami worker status, then reopen Picker.
herdr-picker-create-connection = Could not connect to the server. Check azami worker status, then press R.
herdr-picker-create-refused = The server refused this draft. Check the Formation and window choices, then review again.
herdr-picker-created = Team created
herdr-picker-prompt-unconfirmed = If the guide does not arrive, ask this agent to read azami skills show coordinator.
worker-picker-coordinator-guide =
    An enrolled Worker created Team { $run }. You are the coordinator.
    First, read `azami skills show coordinator`.
herdr-picker-unknown = Team creation is unconfirmed
herdr-picker-unknown-next = Check this Team ID before creating another Team.
herdr-picker-unknown-help = ↵ check original result  q close

cli-message-audience-limit = No Messages recorded. The audience exceeds 64 active Teams or 32 eligible coordinators. { $advice }
cli-message-announcement-recorded = Messages recorded: { $count }
cli-message-announcement-skipped-unseated = Teams skipped because no coordinator was seated: { $teams }
cli-message-announcement-no-separate-notice = Message recorded. No separate notice. Read it in this Team.
cli-message-operator = Operator
cli-message-announcement-relay = Ask a coordinator to relay it.
cli-message-announcement-individual = Send to individual Teams after checking the list.
worker-team-message-operator = Operator
worker-team-announcement = Announcement · { $address }
    { $command }
cli-message-audience-empty = No Messages recorded. No eligible coordinator is available.
cli-message-announcement-expired = No Messages recorded. The preparation expired and was closed. Check the audience before writing again.
cli-message-announcement-response-too-large = No Messages recorded. The receipt exceeds the connection limit. { $advice }

cli-command-member-rebind = Restore an existing Member's seat after its agent session changes.
cli-command-member-reconnect = Reconnect your seat after Claude Code restarts in the same pane.
cli-member-rebind-preview = The replacement session will receive this Member's seat and access to its unexpired private Messages.
cli-member-rebind-other-team-seats = Other Team seats:
cli-member-rebind-no-candidates = No verified replacement is available. Start the replacement session on the Member's Worker and run this preview again.
cli-member-rebind-restored = Restored seat
cli-member-rebind-unsent = Tasks whose input was kept without resending
cli-member-rebind-continue = From the restored Member's seat, read its Tasks with
cli-error-member-rebind-ineligible = The replacement could not be verified. The reference may have expired, the previous session may still be active, or the selected placement or observation changed.
cli-error-member-rebind-target-not-found = No seated Member matches that Member or Role ID in this Team. Check the Members and Roles, then try again.
cli-error-member-rebind-unknown = The outcome of Command ID { $command } is unconfirmed. Use the read-only reconciliation command before submitting another recovery.
cli-member-rebind-registered = Replacement Deliveries were registered. Input was unconfirmed at registration. Check the current Delivery status with
cli-option-reconcile = Inspect the original Command ID and confirmed TARGET without writing. Use the immutable Team ID.
cli-member-rebind-owner-preview = The replacement session will receive this coordinator's Team management authority and access to unexpired private Messages.
cli-member-rebind-messages = From the restored coordinator's seat, read retained private Messages with
cli-member-rebind-owner-no-candidates = No verified replacement is available on the same target. Wait for the Worker to verify the current local session, then run this preview again.
cli-error-coordinator-recovery-needs-owner = If the coordinator lost its seat, ask the Operator who owns the Team to recover it with member rebind --operator.
cli-option-rebind-target = Use the preview's eight-digit confirmation reference within five minutes. Omit TARGET to preview.
cli-option-rebind-team = Select a Team by name or immutable ID. Use the immutable ID with --operator.
cli-option-rebind-operator = Recover the coordinator as the Operator who owns the Team.
cli-option-rebind-command-id = Set the Command ID. With --operator and no TARGET, inspect that ID without writing.

cli-command-agent = Launch an interactive agent in this terminal.
cli-command-agent-run = Launch Claude Code or Codex under Azami in this terminal. Codex uses a private App Server for this launch.
cli-option-agent-run-arguments = Pass arguments following -- to Codex.
cli-command-config-plugin = Manage a bundled integration and its agent skill.
cli-command-plugin-enable = Enable or repair the named integration.
cli-command-plugin-disable = Disable the named integration and retain its registration.
cli-command-plugin-remove = Remove the named integration's managed registration.
cli-error-agent-launch-failed = Azami could not run the managed agent.
cli-error-managed-restart-pending = This seat has a pending managed restart. Inspect its outcome before giving the seat more work.
cli-service-managed-restart-reserved = Fresh restart reserved. Inspect this command to follow its progress.
cli-service-managed-restart-claimed = The terminal claimed the restart. Inspect this command to confirm the outcome. If the parent process is gone, inspect this same Command ID and use azami member delete to retire the old seat if the result is still uncertain.
cli-service-managed-restart-seated = A new conversation is seated in the original Role.
cli-service-managed-restart-unseated = Azami could not verify a new seat after the restart. Inspect the terminal and Team.
cli-service-managed-restart-closed = The reservation closed before another conversation could start.
cli-service-managed-restart-missing = No matching restart was recorded for this Member and Team.
cli-service-managed-restart-no_start = The parent confirmed that Claude Code did not start.
cli-error-managed-child-running = Claude Code is still running in this Member's terminal. Save or finish your work, exit Claude Code, then request a fresh restart.
cli-error-managed-parent-unavailable = Azami cannot verify that the managed terminal is waiting after exit. Inspect the terminal and check azami worker status.
cli-error-managed-restart-work-unresolved = This seat has open work or unresolved Delivery input. Check the Team and settle the work or Delivery before restarting.
cli-details-agent = Targets and authority: agent run starts Claude Code in your current terminal without requiring a Team seat.
cli-command-member-restart = Open a new Claude Code conversation after the person exits the old one.
cli-option-restart-command-id = Inspect the original request in the selected Team without starting another conversation.

cli-command-operator = Manage the local Operator token for the configured server.
cli-command-operator-save = Save the token from standard input for the configured server. Terminal input is hidden.
cli-command-operator-forget = Remove the saved token for the configured server.
cli-operator-saved = Saved the Operator token for { $origin } in the keyring.
cli-operator-saved-cleanup-unconfirmed = Saved the Operator token for { $origin } in the keyring. Cleanup of the old protected file is unconfirmed. An older token may be used if the saved keyring value cannot be read. Check keyring access, HOME or an absolute XDG_DATA_HOME, and the credential directory before repeating azami operator save.
cli-operator-saved-protected-file = Saved the Operator token for { $origin } in the protected file. An older keyring entry can take precedence once the keyring is available. To replace it, run azami operator save from a session with keyring access.
cli-operator-forgotten = Cleared the saved Operator token for { $origin } from the keyring and protected file.
cli-error-operator-token-invalid = Enter a token without whitespace or control characters.
cli-error-operator-credential-save-unconfirmed = The keyring did not confirm the save. Check the keyring before trying again.
cli-error-operator-credential-save-failed = The Operator token could not be saved. Check keyring access and the permissions of the local credential directory.
cli-error-operator-keyring-removal-unconfirmed = Protected file cleared. Keyring removal is unconfirmed. From a session with keyring access, repeat azami operator forget.
cli-error-operator-file-removal-unconfirmed = Keyring cleared. Protected file removal is unconfirmed. Check HOME or an absolute XDG_DATA_HOME and the credential directory, then repeat azami operator forget.
cli-error-operator-credential-forget-unconfirmed = Removal is unconfirmed in both stores. Check HOME or an absolute XDG_DATA_HOME and the credential directory, then repeat azami operator forget with keyring access.

cli-error-macos-keychain-save =
    Could not save the Operator token. Keychain failed while { $stage ->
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
       *[false] Check the selected credential with azami config explain before retrying.
    }

worker-continuation-moved = Azami moved the seat for { $address } to the Claude conversation branch in use.
worker-continuation-conflict = Azami kept the seat for { $address } in place because another Member occupies the Claude conversation branch in use.
cli-message-notice-retrying-codex-thread-missing = Held for retry. The Worker could not find the thread in its Codex store.
cli-message-notice-expired-codex-thread-missing = The retry expired. The Worker could not find the thread in its Codex store.
cli-message-notice-deferred-codex-thread-missing = The Worker could not find the thread in its Codex store.
cli-message-notice-short-retrying-codex-thread-missing = Held: Codex thread missing
cli-message-notice-short-expired-codex-thread-missing = Expired: Codex thread missing
cli-message-notice-short-deferred-codex-thread-missing = Codex thread missing

cli-command-setup = Prepare local agent integrations and the Worker service.
cli-option-setup-yes = Apply the local plan without prompting.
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
cli-setup-registration = Optional registration  ·  Next commands by role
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

cli-command-login = Register an Operator credential with a live approval code.
cli-command-approve = Review and approve a registration from a verified device.
cli-enrollment-origin = Server { $origin }
cli-enrollment-request =
    Server { $origin }
    Approval code { $code }
    Verification phrase { $phrase }
    Ask the Operator to run azami approve and compare this screen. Waiting for approval.
cli-enrollment-enter-code = Approval code:
cli-enrollment-enter-phrase = Read the phrase from the verified requester's live screen and enter it here:
cli-enrollment-confirm = Approve these changes? [y/N]
cli-enrollment-preview =
    Server { $origin }
    Device label (unverified) { $label }
    Expires at { $deadline }
cli-enrollment-operator-effect = Grant Operator Team management. Enrollment administration is excluded.
cli-enrollment-worker-effect = Register Worker Node { $node }.
cli-enrollment-replace-effect = Replace the Worker credential for Node { $node }.
cli-enrollment-credential-id = Credential { $id }
cli-enrollment-approved = Approved. The requester can finish registration.
cli-enrollment-registered = Registration is ready on { $origin }.
cli-error-enrollment-terminal-required = An interactive terminal is required for this registration command.
cli-error-enrollment-origin-mismatch = Set the effective Server origin to the exact registration origin and repeat the command.
cli-error-enrollment-https-required = Use an HTTPS Server URL for code registration. To try a local HTTP Server, follow the legacy pairing steps in “Try a local SQLite server” in docs/getting-started.md.
cli-error-enrollment-https-required-windows = Use an HTTPS Server URL and request Operator approval with azami worker join SERVER --code.
cli-error-enrollment-credential-override = Unset AZAMI_TOKEN before registering an Operator credential.
cli-error-enrollment-store-unconfirmed = Check the local credential store and repeat the same command to resume registration.
cli-error-enrollment-worker-credential-save-unconfirmed = Credential Manager could not confirm the Worker credential. Check access under this Windows account and repeat the same registration command to resume.
cli-error-enrollment-slot-busy = Wait for the other registration using this local slot.
cli-error-enrollment-pending-scope = Resume the registration with the original scopes and replacement option.
cli-error-enrollment-worker-replacement-required = Review the existing Worker registration. Use --replace to keep its Node and replace its credential.
cli-error-enrollment-worker-origin-changed = The saved Worker belongs to another Server. To replace that registration, use legacy Worker join with --replace and a pairing input.
cli-error-enrollment-worker-origin-changed-windows = The saved Worker belongs to another Server. Set the configured Server URL to the original registration origin, or clear the Server URL overrides to use the saved origin. Then start the Worker.
cli-error-enrollment-worker-identity-unconfirmed = Verify the existing Worker enrollment before replacing its credential.
cli-error-enrollment-inactive = The Server did not activate this registration.
cli-error-enrollment-code-expired = The approval code expired. To request a new code, repeat the registration command.
cli-error-enrollment-approval-pending = Approval is still pending. Check the requesting terminal.
cli-error-code-enrollment-unsupported = This Server does not support approval-code enrollment.
cli-error-code-enrollment-unsupported-windows = The Server does not support approval-code enrollment. Check the Server version with your Operator, then use azami worker join SERVER --code against a compatible HTTPS Server.
cli-error-code-enrollment-invalid-request = The Server rejected the enrollment request.
cli-error-code-enrollment-lookup-rejected = The Server could not verify this approval or enrollment attempt.
cli-error-code-enrollment-requester-proof-rejected = The Server could not verify the requester.
cli-error-code-enrollment-candidate-proof-rejected = The Server could not verify the proposed credentials.
cli-error-code-enrollment-authority-rejected = The server refused the registration request. If replacing a Worker, check the saved credential for that server. Use the original registration command again to check its status or obtain a fresh code.
cli-error-code-enrollment-approval-authority-rejected = For azami approve, set AZAMI_TOKEN to the initial Operator token configured for the server. The token must match client_token_sha256.
cli-error-code-enrollment-intent-conflict = The stored enrollment request differs from this attempt.
cli-error-code-enrollment-capacity = The Server has reached its enrollment capacity. Try again later.
cli-error-code-enrollment-slow-down = Wait before repeating this enrollment operation.
cli-error-code-enrollment-retry-allocation = The Server could not allocate a code. Repeat the same command.
cli-error-code-enrollment-registry-unavailable = The enrollment registry is unavailable. Check the Server.

cli-setup-registration-title = Register with a Server · Optional
cli-setup-register-operator = Operator login
cli-setup-register-worker = Worker registration
cli-setup-register-both = Operator and Worker · One approval
cli-setup-register-choice = Choose a number to continue, or press Enter to skip.
cli-setup-register-invalid-choice = Choose one of the listed numbers, or press Enter to skip.
cli-setup-register-origin = Server URL · Enter confirms the default, or type - to skip
cli-setup-register-origin-empty = Server HTTPS URL · Press Enter to skip
cli-setup-register-resume = Standalone registration or resume
cli-setup-register-interrupted = Registration stopped. Installed components remain available.
cli-setup-review-resize = Enlarge terminal to review. Esc cancels.
cli-setup-preserved = existing registration preserved
cli-setup-register-complete = Both roles are already registered for this Server.
cli-setup-register-resuming = Resume registration
cli-setup-not-applicable = unavailable in this environment
cli-setup-left-stopped = installed and still stopped
cli-setup-unconfirmed = Worker service status unconfirmed
cli-setup-review-language-override = This run uses the selected language and saves it in config.toml. AZAMI_LANG still takes precedence on the next run.
cli-setup-service-status = Worker service status
cli-setup-not-running = installed but not running
cli-setup-running = running; readiness unconfirmed

herdr-picker-loading = Reading windows…
herdr-picker-herdr-unavailable = Could not read the Herdr window list. Press R to try again.
herdr-picker-herdr-mismatch = This window is in a different Herdr session from the Worker. Open Picker in the Worker's session.
herdr-picker-session-changed = Session changed (R refresh)
herdr-picker-session-changed-help = The window and the Server disagree about its session. Press R to refresh.
herdr-picker-repo-unverified = Repository unverified
herdr-picker-repo-unverified-help = Could not verify some repositories. Press L to see those windows or R to refresh.

herdr-picker-add-help = ↑↓ pane  space select  e role  ↵ form  d disband  l place  r refresh  n name  t team  q close
herdr-picker-close-only-help = d disband  r refresh  t team  q close
herdr-picker-close-review = Review Team closure
herdr-picker-close-seats = Seats to remove
herdr-picker-close-keeps-windows = Windows and conversations will stay open. Only the seats will be removed.
herdr-picker-close-announce = The Members will get a notice before the Team closes.
herdr-picker-close-open-members = Members with unfinished Tasks
herdr-picker-close-open-tasks = Unfinished Tasks
herdr-picker-close-result-open = Report received, still open
herdr-picker-close-task-open = Open
herdr-picker-close-cancel-task = Close Tasks with a Result. You can cancel unnecessary Tasks with a reason.
herdr-picker-close-input = A Task delivery has an unresolved input. Review it in Team status before closing the Team.
herdr-picker-close-new-tasks = Unfinished Tasks appeared. Close them or cancel unnecessary Tasks with a reason.
herdr-picker-close-unavailable = The full list of unfinished Tasks could not be read. The Team cannot be closed here.
herdr-picker-close-finished = Team closed
herdr-picker-close-unconfirmed = Notice handoff unconfirmed for these seats
herdr-picker-close-refused = The Team did not close.
herdr-picker-close-seats-changed = The seats changed. Review the closure again.
herdr-picker-close-correction-unconfirmed = Correction notice handoff unconfirmed for these seats
herdr-picker-close-notice-replayed = The Team is closed. Individual seat notice outcomes are unknown.
herdr-picker-close-notice-unsupported = This Server does not support seat notices, so none were sent.
cli-error-closure-seats-changed = The Team seats changed. Review the closure again.
herdr-picker-close-unknown = The closure outcome is unknown. Use the same command ID to check the result.
herdr-picker-close-confirm-help = c confirm closure  q back
herdr-picker-close-refresh-help = ↑↓ scroll  r refresh  q back
herdr-picker-close-back-help = ↑↓ scroll  q back
herdr-picker-seated-teams-help = ↑↓ window  l place  r refresh  t team  q close
herdr-picker-add-planned = Add
herdr-picker-add-review = Review seats to add
herdr-picker-add-changed = A selected window or the seating plan changed. Press R and review the seats again.
herdr-picker-add-review-help = ↑↓ Message  c confirm additions  q back
herdr-picker-add-retry-help = c check the same command  q close
herdr-picker-add-committed = Seats added.
herdr-picker-add-unknown = Seating result is unconfirmed. Press C to check the same command.
herdr-picker-notice-preview = The coordinator will receive a Message in this format
herdr-picker-notice-received = The coordinator received the formation Message.
herdr-picker-notice-pending = The formation Message delivery is unconfirmed.
herdr-picker-notice-unavailable = The formation Message did not reach the coordinator.
herdr-picker-notice-result-help = r check Message delivery  q close
herdr-picker-add-role = New Role
herdr-picker-add-role-invalid = Use a new, unique Role name.

formation-notice-created = Team "{ $team }" is set up. You are the coordinator ({ $coordinator }).
herdr-picker-settings-invalid = Could not read the Team language settings. Check azami config explain, then review again.
formation-notice-added = Seats added to Team "{ $team }". You are the coordinator ({ $coordinator }).
formation-notice-idle = Idle
formation-notice-working = Working
formation-notice-blocked = Waiting for human confirmation
formation-notice-waiting = Waiting for the conversation to start
formation-notice-unknown = Status unknown
formation-notice-window = "{ $window }" window
formation-notice-window-unavailable = Window name unavailable
formation-notice-guide = Coordinator guide: azami skills show coordinator
formation-notice-assign = Assign work: azami task create --team { $team } --member { $member } --summary "Review the changes" --acceptance "Summarize findings in a Result"
formation-notice-member-joined-team = You joined Team { $team }.
formation-notice-member-joined = You joined a team.
formation-notice-member-role = Your role is { $role }.
formation-notice-member-coordinator = Your coordinator is { $coordinator }.
formation-notice-member-wait = Wait for work from the coordinator. No reply needed.
formation-notice-member-separator = { " " }
formation-notice-closure = Team { $team } will close. Your seat will be removed, and this conversation will stay open. No reply needed.
formation-notice-closure-canceled = Team { $team } will stay open. The closure was canceled. No reply needed.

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
formation-delivery-reason-window = Azami could not verify the recipient's window.
formation-delivery-reason-checking = Azami is still checking the recipient's window.
formation-delivery-reason-codex-awaiting-pickup = Codex queued the delivery, but Azami has not confirmed that the conversation started reading it.
formation-delivery-reason-codex-hold-expired = The Message expired before Azami could verify the recipient’s Codex conversation.
formation-delivery-reason-legacy-timeout = The previous route timed out before confirming delivery.
formation-delivery-reason-waiting-for-window = The Message has not reached the recipient’s window yet.
formation-delivery-reason-size = The previous route could not accept the Message size.
formation-delivery-reason-unconfirmed = Delivery could not be confirmed.
formation-delivery-reason-unavailable = The recipient's window could not accept the delivery.
formation-delivery-action-wait = No action now. Azami keeps the original pending.
formation-delivery-action-codex-awaiting-pickup = Ask the recipient to reopen the original Codex conversation. Check delivery before resending.
formation-delivery-action-wait-for-window = Azami will deliver it when the recipient’s window reconnects. There’s no need to resend. If it’s urgent, contact the recipient another way.
formation-delivery-action-window = Ask the recipient to check their seat. Leave the original pending.
formation-delivery-action-confirm = Ask the recipient whether it arrived. Do not resend yet.
formation-delivery-action-message-status = Check azami message list --sent for the latest status.
formation-delivery-action-shorter = Send a shorter Message only after confirming the original did not arrive and is no longer pending.
formation-delivery-action-resolved = The original has since reached the window. No action needed.

formation-notice-member-window-missing = Azami: The seated window for { $member } could not be found. Remaining Tasks ({ $count }): { $tasks }{ $more }. To continue: { $command }
formation-notice-member-window-missing-more = , and { $remaining } more

herdr-picker-connected = Worker connected
herdr-picker-window = Window
herdr-picker-agent = Agent
herdr-picker-state = Status
herdr-picker-window-count = { $n } windows
herdr-picker-window-position = { $shown } of { $n } windows
herdr-picker-seat-count = { $n } seats
herdr-picker-seats-more =
    { $n ->
        [one] 1 more seat
       *[other] { $n } more seats
    }
herdr-picker-planned-count = { $n } planned
herdr-picker-count = { $n } teams
herdr-picker-current-team = Current Team
herdr-picker-active-teams = Active Teams
herdr-picker-self = you
herdr-picker-settings-connection = Connection and display
herdr-picker-readonly = Read-only
herdr-picker-setting = Setting
herdr-picker-value = Current value
herdr-picker-setting-source = Source
herdr-picker-shortcuts = Launch shortcuts
herdr-picker-blocked-badge = Human approval
herdr-picker-open = Open
herdr-picker-session-badge = Session changed
herdr-picker-repo-badge = Repo unverified
herdr-picker-close-ready = Ready to close
herdr-picker-close-blocked = Cannot close yet
herdr-picker-own-team = Your Team
herdr-picker-current-seat = Current seat
herdr-picker-reading-teams = Reading active Teams…
herdr-picker-settings-context = Effective settings and launch keys
herdr-picker-shortcut-set = Configured
herdr-picker-explain-settings = Inspect settings

cli-service-adapter-no-endpoint = none
cli-service-adapter-absent = The Worker will start without a terminal adapter.
cli-setup-plugin = Plugin
cli-setup-integration-skill = Integration and agent skill
cli-setup-plugin-registration = Registration
cli-setup-registration-still-enabled = The existing registration remains enabled.
cli-setup-registration-still-disabled = The existing registration remains disabled.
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
cli-error-unknown-plugin = Azami has no bundled plugin with this ID.
cli-error-plugin-unavailable = The plugin executable or bundled files are unavailable.
cli-error-plugin-worker-config-mismatch = The managed Worker configuration and this command's configuration differ. Use the Worker's configuration (shown first).
cli-service-adapter = Terminal adapter
cli-service-adapter-pending = Worker adapter settings are pending. Apply them with azami worker restart, then check azami worker status.
cli-service-adapter-applied = The running Worker confirmed its adapter settings.
cli-service-adapter-start-pending = The Worker started without a terminal adapter. To apply the pending settings, run azami worker restart, then azami worker status.
cli-error-service-adapter-restart-required = The Worker service adapter settings require an update. Apply them with azami worker restart, then check azami worker status.
cli-error-service-adapter-start-failed = The Worker did not start with the updated adapter settings. The previous definition is retained for recovery. Retry with azami worker restart.
cli-error-service-adapter-approval-unsafe = The adapter approval configuration at { $path } must belong to you and be writable only by you. Check the configuration file and its parent directory before retrying.
cli-message-prepare-timed-out-unsent = The Message was not sent. No Command ID was received.

cli-member-observation-stage =
    { $stage ->
        [local_herdr] The local Herdr observation could not be read. Check the Herdr session.
        [server_prepare] The Server could not verify the observation while preparing the command.
       *[server_execute] The Server could not verify the observation when executing the prepared command.
    }

cli-error-command-outcome-unknown = Command ID "{ $command }". Check the outcome before resending.

cli-error-result-seat-binding-changed =
    The Server refused this Result because it could no longer verify the Member seat for the request.
    Check all pages of the Task's Report history for report:{ $command }.
    If you confirm it is absent, run { $retry } with the original Result body on standard input.
    If you cannot confirm the outcome from history, ask the coordinator to check Command ID { $command } before resubmitting.

cli-error-codex-owned-launch-required = Start Codex with azami agent run codex in a dedicated pane and select that pane in the picker.

cli-legacy-operator-token-configured = Unset AZAMI_TOKEN, then use the saved account or run azami login to enroll.

cli-option-agent-run-team = Choose the Team by ID for this Codex conversation.

cli-option-agent-run-member = Choose the Member by ID within the selected Team.

cli-owned-console-waiting = Waiting | Enter to type | Ctrl+D to exit

cli-owned-console-typing = Typing | Enter to send | Ctrl+C to cancel

cli-owned-console-prompt-waiting = Prompt waiting | Enter to type a command | Ctrl+C to cancel prompt

cli-owned-console-typing-command = Typing command | Enter to run | Ctrl+C to cancel draft

cli-owned-console-task-waiting = Task waiting

cli-owned-console-invalid-draft = Input is too long or contains a control key.

cli-owned-console-draft-kept = Draft kept.

cli-owned-console-draft-waiting = Another prompt is waiting. This draft is still open.

cli-setup-review-continue = ↑/↓ Scroll   Enter Continue   Backspace Edit   Esc Cancel

cli-error-client-self-revocation-unknown = The server may have revoked this Client credential. Ask the server administrator to inspect the credential through the local administration command.

cli-client-self-revoked = Revoked Client credential

cli-service-member-reconnect-recorded = Member seat restored.

cli-service-member-reconnect-list-tasks = List open Tasks with

cli-error-reconnect-worker-unavailable = The local Worker could not accept the request. Check its status before reconnecting.

cli-error-reconnect-unsupported = This provider or Worker cannot reconnect a seat. If you use a supported provider, update the Worker and restart its managed service. Ask the current coordinator to rebind a Member, or the owning Operator to recover the coordinator.

cli-error-reconnect-caller-unverified = The Worker could not verify this caller as the current foreground Claude conversation. Use the command inside that conversation once it is visible to the Worker.

cli-error-reconnect-destination-pending = The Server does not yet have a current observation of the replacement binding. Retry once the Worker has verified it.

cli-error-reconnect-source-alive = A Claude process for the old binding is still alive. Exit that process before trying again.

cli-error-reconnect-source-unknown = The Worker could not confirm that every old launch exited. Ask the current coordinator to recover a Member, or the owning Operator to recover the coordinator.

cli-error-reconnect-missing-history = The Worker lacks the original launch observation. Ask the current coordinator to restore a Member, or the owning Operator to recover the coordinator.

cli-error-reconnect-different-herdr = The original and current Herdr instances could not be matched. Ask the coordinator or owning Operator for recovery. A coordinator moving to a different pane needs existing seat setup.

cli-error-reconnect-no-placement = There is no unique recoverable placement in this pane for the selection. Check the Team ID or ask the coordinator or owning Operator for recovery. A coordinator moving to a different pane needs existing seat setup.

cli-error-reconnect-ambiguous = More than one Team qualifies. Select the intended Team from the commands below.

cli-error-reconnect-cannot-confirm = The result could not be confirmed. Inspect the original Command ID without repeating the write.

cli-error-reconnect-no-response = The Worker closed the connection without a reply. An older Worker or managed service may be running. Update the Worker and restart its managed service, then inspect the original Command ID without repeating the write.

cli-window-loss-notice = Window loss notice { $id } — { $state ->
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
