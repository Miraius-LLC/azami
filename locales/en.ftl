cli-about = Coordinate coding agents in formations.
worker-member-guidance = Follow the instructions for your { $role } role.

cli-command-config = Inspect shared configuration.
cli-command-explain = Show effective public settings and their sources.
cli-command-server = Run the central server.
cli-command-worker = Run the enrolled Node Worker.
cli-command-join = Enroll this Worker using a one-time pairing input from standard input.
cli-command-pairing = Issue a one-time Worker pairing input as an Operator.
cli-command-revoke = Revoke a Worker registration as an Operator.
cli-command-mcp = Serve the MCP endpoint over standard input and output (planned).
cli-command-migrate = Apply pending ledger migrations using the server's database settings.
cli-command-help = Print help for a command.
cli-option-lang = Select the display language. Place this option immediately after azami.
cli-option-config = Read server settings from this TOML file.
cli-option-worker-config = Read Worker deployment settings from this TOML file.
cli-option-listen = Override the configured API listener address.
cli-option-bind-address = Override the API bind address while preserving the configured port.
cli-option-check-ready = Check the loopback readiness endpoint and exit.
cli-option-help = Print help.
cli-option-version = Print the version.
cli-option-subcommand = Command to show help for.
cli-command-assign = Give a Member work with scope and acceptance criteria.
cli-command-report = Record progress or a result for an Assignment.
cli-command-inbox = Read a page of incoming Assignment notices.
cli-option-as-member = Select the Member context verified by the local Worker.
cli-option-member = Select the Member who will receive the Assignment.
cli-option-summary = Describe the work.
cli-option-touching = Allow edits to this repository-relative path. Repeat to add paths.
cli-option-acceptance = State a condition for accepting the work. Repeat to add conditions.
cli-option-assignment = Select the Assignment by its ID.
cli-option-kind = Select progress or result. The report text is read from standard input.
cli-option-after = Continue after the sequence returned by the previous page.
cli-error-report-input = Provide non-empty UTF-8 report text on standard input.
cli-assigned = Recorded Assignment { $id } (command { $command }).
cli-reported = Recorded Report { $id } (command { $command }).
cli-inbox-more = Continue with --after={ $after }.
cli-command-status = Inspect the current state of a Run.
cli-command-run = Manage a Run.
cli-command-start = Start a Run with its initial seating.
cli-command-seat = Apply one seating plan to a Run.
cli-command-end = End a Run that satisfies the closure conditions.
cli-option-formation = Read the Formation definition from this TOML file.
cli-option-seats = Seat a Member in a Role using an exact, unique current pane label. Repeat for each addition.
cli-option-vacate = Vacate the current Member of a Role. Repeat for each removal.
cli-option-run = Select the Run by its ID.
cli-option-command-id = Use a caller-chosen command ID. When recovering Run end, reuse the original ID.
cli-heading-usage = Usage
cli-heading-commands = Commands
cli-heading-arguments = Arguments
cli-heading-options = Options
cli-example =
    Examples:
      azami --lang en server --help
      azami --lang ja server migrate --help

picker-new-run = Start { $formation }
picker-active-run = { $formation } · { $time }
picker-unassigned = Unassigned
picker-controls = ↑ ↓ Select pane   ← → Choose Role   Enter Apply   Esc Discard

cli-option-json = Write command results and diagnostics as JSON.
cli-error-invalid-arguments = Invalid command-line arguments.
cli-error-invalid-migrate-arguments = --check-ready cannot be used with migrate.
cli-error-server-failed = The server command failed. Check the server log and reuse the same server settings when following the next command.
cli-error-readiness-check-failed = The readiness probe failed. Check the server log and try again.
cli-error-readiness-starting = The server is starting. Wait for Server listening in the server log, then retry with the same settings.
cli-error-worker-not-implemented = The Node Worker is not implemented yet. See ADR 0007 (docs/adr/0007-phase-1-scope-and-central-server.md).
cli-error-worker-credential-store = Use an owner-only Worker credential file and directory, or enroll this Worker again.
cli-error-mcp-not-implemented = The MCP endpoint over standard input and output is not implemented yet. See ADR 0002 (docs/adr/0002-layout-and-boundaries.md).
cli-error-output-failed = The result could not be written. Check the output destination and inspect the command's effects before retrying.
cli-error-check-failed = The check finished with a failing result.
cli-error-timeout = Work timed out.
cli-error-resource-exhausted = Work stopped because resources were exhausted.
cli-error-invalid-configuration = The client settings are invalid.
cli-error-client-deadline-exceeded = The server call exceeded its deadline.
cli-error-client-unavailable = The server is temporarily unavailable.
cli-error-client-outcome-unknown = The server may have applied the command. Inspect its outcome.
cli-error-client-endpoint-rejected = The server origin was rejected.
cli-error-client-tls-failed = The server TLS connection could not be verified.
cli-error-client-authentication-failed = The server rejected the Client or Worker credential.
cli-error-client-worker-pairing-invalid = Use a new Worker pairing input.
cli-error-client-worker-pairing-expired = The Worker pairing input expired. Ask an Operator for a new input.
cli-error-client-worker-pairing-revoked = The Worker pairing input was revoked. Ask an Operator for a new input.
cli-error-client-worker-pairing-scope-mismatch = The pairing input must be issued for a Worker.
cli-error-client-protocol-incompatible = The server and client could not negotiate a compatible protocol.
cli-error-client-server-error-unknown = The server returned an unrecognized failure.
cli-error-client-member-credential-rejected = The server rejected the Member token. Ask the Worker to verify and restore the session binding.

cli-run-status = Run { $run } ({ $formation }) — { $ended ->
    [true] ended
   *[false] active
    }; seated Roles { $seats }, open Assignments { $assignments }, ledger sequence { $sequence }.
cli-run-started = Started Run { $run } (command { $command }).
cli-run-seated = Updated seating for Run { $run } (command { $command }).
cli-error-formation-file = The Formation TOML file could not be read.
cli-error-invalid-seating-selection = Select a unique current pane label for each seat and an occupied Role for each removal.
cli-error-run-write-outcome-unknown = The server may have recorded command { $command }. Inspect the Run with the suggested status command before submitting another write.
cli-run-ended = Ended Run { $run } (command { $command }).
cli-error-run-end-outcome-unknown = The server may have ended the Run. Repeat the same command with its original command ID to recover the result.
cli-error-run-not-found = The Run does not exist. Verify the Run ID and server origin.
cli-error-run-actor-required = Use a credential authorized for this Run operation.
cli-error-run-ended = The Run has already ended.
cli-error-run-has-open-assignments = Resolve the Run's open Assignments before ending it.
cli-error-ledger-command-conflict = This command ID belongs to different work. Verify the original operation before choosing a new ID.
cli-error-ledger-event-kind-unavailable = The server cannot yet record this kind of Event.
cli-error-seating-plan-stale = Refresh and confirm the seating plan before submitting it again.
cli-error-seat-binding-changed = The pane binding changed. Refresh and confirm the seating plan.
cli-error-seat-identity-pending = The agent session has not been reported yet. Start the intended agent in that pane if needed. Complete one turn there, then refresh seating.
cli-error-target-session-ineligible = Select a target with a current session and confirm the plan.
cli-error-role-occupant-changed = The Role's occupant changed. Refresh and confirm the seating plan.
cli-error-seating-plan-conflict = The seating changes conflict. Revise and confirm the plan.
cli-error-member-has-open-assignments = Resolve the Member's open Assignments before vacating the seat.
cli-error-handover-set-changed = The Assignments to hand over changed. Refresh and confirm the seating plan.
cli-error-coordinator-role-required = Keep the Coordinator Role occupied in the seating plan.
