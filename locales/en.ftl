cli-about = Coordinate coding agents in formations.
worker-member-guidance = Follow the instructions for your { $role } role.

cli-command-server = Run the central server.
cli-command-worker = Start the Node Worker (planned).
cli-command-mcp = Serve the MCP endpoint over standard input and output (planned).
cli-command-migrate = Apply pending ledger migrations using the server's database settings.
cli-command-help = Print help for a command.
cli-option-lang = Select the display language. Place this option immediately after azami.
cli-option-config = Read server settings from this TOML file.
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
