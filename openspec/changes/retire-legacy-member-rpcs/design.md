## Compatibility check

The CLI dispatches seated operations through Prepare and Execute in both `a74fad89` and `05595980`. The early dispatches in `apps/azami/src/main.rs` and `formation_entry.rs` handle Task close and Member cancel, and Team rename and close. A Team name on a mutation triggers read-only inspection. Pane list uses the shared entry context read. Explicit Operator cancel, rename, and close still use the standalone RPCs.

The two retired method declarations have no field numbers. Reserve field 1 and the name `run_id` in `ListMemberPanesRequest`, which carried a Team only for the standalone RPC. Preserve the shared-entry command and result tags and the other message fields. The retired capability identifier will no longer be advertised.
