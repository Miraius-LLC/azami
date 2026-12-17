## Context

Herdr's unqualified status resolves the unnamed socket. Status with
`--session main` resolves `herdr/sessions/main/herdr.sock` instead.

## Decisions

Use the existing provider resolver in Worker service planning. Keep the
unnamed path as the fallback when the named socket is absent, check the
selected endpoint through the existing read-only service probe, and keep
the existing invoking-pane verification and saved registration behavior.
