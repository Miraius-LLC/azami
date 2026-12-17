## Context

Herdr's unqualified status resolves the unnamed socket. Status with
`--session main` resolves `herdr/sessions/main/herdr.sock` instead.

## Decisions

Use the existing provider resolver in Worker service planning. Apply
`HERDR_SESSION` after explicit socket paths and validate it using Herdr's
session name rules. A requested session selects one endpoint. For implicit
selection, consider `main` when the unnamed path is missing, is not a socket,
or refuses a connection. Keep the unnamed path when its availability is
uncertain, and keep it for late startup when no main socket exists. Use the
existing read-only service probe, invoking-pane verification, and saved
registration behavior. Setup uses the typed failure's next command.
