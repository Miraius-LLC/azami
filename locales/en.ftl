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
