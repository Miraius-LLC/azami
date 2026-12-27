# v0.0.3 acceptance evidence reconciliation

Reviewed on 2026-12-28. This review reconciles the open acceptance rows
against the checks that were recorded. Installed-build, cross-machine,
and publication requirements still apply to the release candidate.

| OpenSpec change | Verified checks and evidence | Rows |
| --- | --- | ---: |
| `add-server-client` | `sends_seating_preconditions_and_does_not_retry_a_command_conflict`, `message_write_recovers_pre_dispatch_gate_and_uncertain_submit` and `task_writes_keep_their_dispatch_and_reconciliation_boundaries` cover preconditions, conflict refusal, and reconciliation after dispatch. | 1 |
| `add-team-messages` | `message_write_explains_a_command_id_conflicting_with_send_input` and `message_lookup_distinguishes_missing_submission_and_discarded_replies` assert body-free rejection, including captured Server logs. The two-node delivery check and `expired_queue_acceptance_has_the_same_label_in_lookup_and_list` cover lookup of the original Command ID without a second input, and agreement of status evidence. | 2 |
| `converge-local-installations` | The isolated Linux installation rehearsal verified byte-for-byte hook settings preservation on a preflight refusal. `a_conflict_on_codex_keeps_its_settings_and_reports_the_claude_update` verifies that the partial update reports the successful and refused providers separately. | 1 |
| `define-central-server-deployment` | The disposable backup and restore rehearsal verifies matching build and Ledger recovery. `fresh_sqlite_expiry_rolls_back_before_the_first_schema_write`, `fresh_sqlite_expiry_rolls_back_after_the_first_schema_write`, `postgres_baseline_waits_for_lock_and_rolls_back_after_ddl_timeout` and `postgres_ledger_missing_database_is_redacted` cover initialization failures and redaction. | 1 |
| `deliver-directly` | The real-agent seat recovery check reopened the same Claude conversation in another Herdr window and observed the original pending Message enter once before manual input. Installed delivery acceptance remains open. | 1 |
| `deliver-task-cancellation` | The [ordinary-terminal fixture](../experiments/worker/cancellation-notice-pty.md) preregisters route selection and the body and outcome checks. The execution rows remain open. | 1 |
| `isolate-terminal-host-boundary` | `native_seats_complete_task_and_recover_message_reply_without_terminal_plugin` verifies the standalone Unix workflow. `sqlite_owned_seating_orders_withdrawal_and_commit` verifies atomic withdrawal and seating. Installed host-neutral qualification remains open. | 1 |
| `notify-member-turn-ended` | `sqlite_window_loss_waits_for_a_coordinator_and_moves_only_proven_notices` and its PostgreSQL counterpart verify addressing after coordinator placement, preserving the known reason, and moving only notices proven not to have entered input. | 1 |
| `rebind-member-session` | The live seat workflow and `sqlite_owned_window_rebind_moves_only_the_confirmed_ended_launch` and `sqlite_window_follow_requires_the_ended_window_identity` verify that an ended launch can be replaced and that the old window identity is required. | 1 |
| `recover-commands-during-server-replacement` | `successive_phases_cannot_extend_the_original_invocation_deadline`, `unauthorized_prepared_operations_are_refused_during_worker_replacement`, the prepared-view revocation tests, `lost_short_report_reply_recovers_the_original_task_once`, `expiry_and_interruption_cancel_pending_reads`, and `slow_server_response_notices_once_and_idle_wait_has_no_notice` cover the original deadline, scope, reply loss and typed final diagnostics. HTTP and TLS acceptance on installed builds remains open. | 5 |
| `seated-run-commands` | The coordinator and assignee command contract is exercised from verified seats. In the live workflow the added Member picked up a Task, produced a Receipt and Result, and the coordinator closed the same Task. | 2 |
| `use-enrolled-nodes-for-daily-operations` | `team_directory_preserves_owner_node_and_lifecycle_scope` tests ownership and lifecycle scope. Named seat transfer keeps the stable destination identity. The revoked-coordinator replacement checks test denial of a live old authority and recovery after retirement. The recorded platform checks retain failures and skips. | 4 |

The platform records used in the review include 2,042 passing Mac tests,
1,976 passing Linux tests, and 139 passing PostgreSQL 19 cases. The
Windows run passed 1,241 of 1,242 tests. The same-subscription Report
wait failure was followed by 20 passing focused runs. The failed full
run remains part of the evidence. The checks above qualify the specific
claims in the table. Use the [release criteria](../roadmap/v0-0-3.md#remaining-release-work)
to qualify the installed candidate.
