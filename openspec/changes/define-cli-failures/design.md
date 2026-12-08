## Context

The executable currently writes structured server failure logs to standard
output and reports unavailable commands directly. Clap formats and exits
independently on rejected arguments.

## Decisions

- Map the CLI failure enum to its classification and next command in one
  match. Follow the [failure report contract](specs/cli-failures/spec.md#requirement-actionable-failure-reports)
  for diagnostics. Keep classification independent of the output format.
- Let the CLI parse arguments without exiting. Preserve clap's successful
  help and version output. The executable maps all command failures to their
  process statuses at its outer boundary.
- Use fixed public messages for rejected arguments and startup failures so
  rejected arguments and internal diagnostics stay out of the CLI report.
  Keep the server's structured operational logs and their listener error codes
  on standard output. Keep storage migration diagnostics in the same logs
  and carry the required migration command in the shared failure report.
  A failed probe is retry-safe after settings load. Keep command-specific
  help for invalid combinations and unavailable commands.
- Define the structured report now. Selecting the executable's JSON mode
  and implementing further commands are separate changes.
