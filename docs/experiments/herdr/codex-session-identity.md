# Codex session identity before seating

## Question and conditions

Does a newly opened, idle Codex pane expose a native session identity
that the Worker can verify? The acceptance criterion is a current pane
whose Herdr session ID matches the server observation and has a binding
revision. The Worker must leave a pane without a reported session
unbound.

The rehearsal used Linux x86-64, Herdr 0.9.5, Codex CLI 0.175.0, and
Claude Code 2.1.340. The end-to-end observation used revision
`c0f9c63`, a development build, a loopback server, and a disposable
SQLite Ledger. The provider, runtime catalog, and Worker host mapping
are identical at `9550a38`. Native session IDs and credentials were
omitted from the record.

## Observation

Two new Codex panes in separate Herdr sessions showed the same
transition. Each was ready for input with no `agent_session` in
`session.snapshot`. After one harmless completed turn in each pane,
Herdr returned the Codex session with `kind = "id"`. One Herdr server
was started with the parent thread environment present and one with
`CODEX_THREAD_ID` unset. The Claude Code comparison pane already
reported an ID while idle before its first turn.

With the paired Worker connected, the Operator's `ReadPickerView`
returned HTTP 200. The initialized Codex pane was current, its
observed session matched the native Herdr session, and the server
returned a binding revision. No session value was inferred from the
pane label, a process, or the filesystem.

## Upstream proposal

Keep interactive readiness and session identity readiness separate
in the Herdr API. Expose an explicit pending identity state for a
recognized agent whose first turn has yet to publish an ID, and
document which pane update is emitted when the real ID arrives.
Consumers can give the operator a specific action and refresh the
observation without assuming that a ready pane is already seatable.
