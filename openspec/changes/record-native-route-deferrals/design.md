## Decision

Report a route-selection deadline as `deadline_expired` on the existing
pre-admission non-submission Event. If a live Ledger reader gates that
Event, record the existing `observation_unavailable` deferral. Send the
report under the existing RPC budget after the route probe ends. The
Worker logs the selection diagnosis. A timed-out macOS foreground
reobservation records the deadline and keeps the earlier foreground counts
in its diagnostic.

Map foreground-only changes and inconsistent pane observations to
`observation_unavailable` on recovery checks. Verified pane, binding, or
native session changes yield `binding_changed`. A subsequent check must
verify the original destination and the server must still authorize a
fresh admission before any input.
Existing `binding_changed` events retain their blocking semantics because
they contain no evidence about which observation failed. Codex discovery
reports its probe deadline separately from a missing or unsupported
executable.
