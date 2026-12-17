## Compatibility check

The deployed CLI revisions in the compatibility window are the current
`62b732ddaab4d93ca66a5127816a9fd44dd53564` and the preceding
`4b566e7054bf23ee41db3b4ae390e6499b19f3fb`. The executable version output
identifies the clean source revision in each build. Both executables passed
Pane list, Task close and cancel, and Team rename and close against the
integrated SQLite Server and Worker. The `task_completion_uses_shared_entry`
and `team_mutations_use_shared_entry` process tests selected each executable
in turn with `AZAMI_TEST_RETIREMENT_CLI` and checked the Prepare and Execute
routes. A Team name
on a mutation triggers read-only inspection. Explicit Operator cancel,
rename, and close still use their standalone RPCs.

The two retired method declarations have no field numbers. Reserve field 1 and the name `run_id` in `ListMemberPanesRequest`, which carried a Team only for the standalone RPC. Preserve the shared-entry command and result tags and the other message fields. The retired capability identifier will no longer be advertised.

The production router keeps rejection handlers at the two retired paths
behind the normal authentication and API admission middleware. A ready
Server returns a Connect `unimplemented` error with HTTP 501. Admission
continues returning `unavailable` with HTTP 503 during startup and drain.
