## Context

Herdr's unqualified status resolves the unnamed socket. Status with
`--session main` resolves `herdr/sessions/main/herdr.sock` instead.

## Decisions

Use the existing provider resolver in Worker service planning. Explicit
socket paths override `HERDR_SESSION`. A valid session name fixes a path
without requiring a listener. In implicit mode, prefer the unnamed
listener, then the named main listener, then the unnamed path. Keep the
unnamed path when its availability is uncertain.

Setup and service registration use the existing read-only service probe
and invoking-pane verification. Workers keep their selected path for
the existing observation retries. Setup uses the typed failure's next
command.
