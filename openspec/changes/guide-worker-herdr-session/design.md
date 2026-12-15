## Decisions

Reuse the installer’s existing read-only provider observation. For new
registrations selecting the implicit default, require the snapshot to
contain the invoking pane when a nonblank `HERDR_PANE_ID` is present.
A pane can be verified before its agent has a session ID. Report an
unavailable provider if the snapshot could not be obtained. Report an
unverified pane only if the snapshot arrived without the pane. Explicit socket selections, installations
outside a pane, and saved registrations keep their existing checks.

Guide the missing-observation stage to the managed Worker status and
the intended session’s socket. A comparison can identify a wrong socket.
An absent observation alone cannot establish that cause. Use the current
typed Member classification and a localized service refusal for the
install guard. Keep socket selection and authentication independent.
