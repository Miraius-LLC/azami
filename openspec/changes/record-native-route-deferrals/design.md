## Decision

Report a route-selection deadline as `deadline_expired` on the existing
pre-admission non-submission Event. If a live Ledger reader gates that
Event, record the existing `observation_unavailable` deferral. Send the
report under the existing RPC budget after the route probe ends. The
Worker logs the selection diagnosis.

Map foreground-only changes to `observation_unavailable` on recovery
checks. Actual pane, binding, or native session mismatches still yield
`binding_changed`. A subsequent check must verify the original destination
and the server must still authorize a fresh admission before any input.
Existing `binding_changed` events retain their blocking semantics because
they contain no evidence about which foreground check failed.
