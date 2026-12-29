# v0.0.3 acceptance evidence reconciliation

This review reconciles the original acceptance inventory with recorded
checks. Installed-build, cross-machine, and publication requirements
apply to the exact release candidate.

| OpenSpec change | Verified checks and evidence | Rows |
| --- | --- | ---: |
| `add-server-client` | `sends_seating_preconditions_and_does_not_retry_a_command_conflict`, `message_write_recovers_pre_dispatch_gate_and_uncertain_submit` and `task_writes_keep_their_dispatch_and_reconciliation_boundaries` cover preconditions, conflict refusal, and reconciliation after dispatch. | 1 |
| `add-team-messages` | `message_write_explains_a_command_id_conflicting_with_send_input` and `message_lookup_distinguishes_missing_submission_and_discarded_replies` assert body-free rejection, including captured Server logs. The two-node delivery check and `expired_queue_acceptance_has_the_same_label_in_lookup_and_list` cover lookup of the original Command ID without a second input, and agreement of status evidence. | 2 |
| `converge-local-installations` | The isolated Linux installation rehearsal verified byte-for-byte hook settings preservation on a preflight refusal. `a_conflict_on_codex_keeps_its_settings_and_reports_the_claude_update` verifies that the partial update reports the successful and refused providers separately. `receipt_host_keeps_one_receipt_and_one_input_after_lost_reply_and_child_replacement`, `late_reconnect_write_reply_does_not_answer_the_same_command_lookup` and `mixed_claude_host_confirms_only_the_closed_windows` check durable intake and reject stale or mismatched confirmation. `retirement_pause_at_begin_input_recovers_on_the_same_worker` and its PostgreSQL counterpart, `retirement_pause_is_scoped_to_transition_and_generation` and `worker_retirement_rejects_unfenced_reservations_even_after_event_activation` cover the current retirement gate and recovery. | 3 |
| `define-central-server-deployment` | The disposable backup and restore rehearsal verifies matching build and Ledger recovery. `fresh_sqlite_expiry_rolls_back_before_the_first_schema_write`, `fresh_sqlite_expiry_rolls_back_after_the_first_schema_write`, `postgres_baseline_waits_for_lock_and_rolls_back_after_ddl_timeout` and `postgres_ledger_missing_database_is_redacted` cover initialization failures and redaction. | 1 |
| `deliver-directly` | The real-agent seat recovery check reopened the same Claude conversation in another Herdr window and observed the original pending Message enter once before manual input. | 1 |
| `deliver-task-cancellation` | The [ordinary-terminal fixture](../experiments/worker/cancellation-notice-pty.md) preregisters route selection and the body and outcome checks. The installed cancellation walkthrough remains open. | 1 |
| `isolate-terminal-host-boundary` | `native_seats_complete_task_and_recover_message_reply_without_terminal_plugin` verifies the standalone Unix workflow. `sqlite_owned_seating_orders_withdrawal_and_commit` verifies atomic withdrawal and seating. Installed host-neutral qualification remains open. | 1 |
| `notify-member-turn-ended` | `sqlite_window_loss_waits_for_a_coordinator_and_moves_only_proven_notices` and its PostgreSQL counterpart verify addressing after coordinator placement, preserving the known reason, and moving only notices proven not to have entered input. | 1 |
| `rebind-member-session` | The live seat workflow and `sqlite_owned_window_rebind_moves_only_the_confirmed_ended_launch` and `sqlite_window_follow_requires_the_ended_window_identity` verify that an ended launch can be replaced and that the old window identity is required. | 1 |
| `recover-commands-during-server-replacement` | `successive_phases_cannot_extend_the_original_invocation_deadline`, `unauthorized_prepared_operations_are_refused_during_worker_replacement`, the prepared-view revocation tests, `lost_short_report_reply_recovers_the_original_task_once`, `expiry_and_interruption_cancel_pending_reads`, and `slow_server_response_notices_once_and_idle_wait_has_no_notice` cover the original deadline, scope, reply loss and typed final diagnostics. | 5 |
| `seated-run-commands` | The coordinator and assignee command contract is exercised from verified seats. In the live workflow the added Member picked up a Task, produced a Receipt and Result, and the coordinator closed the same Task. | 2 |
| `use-enrolled-nodes-for-daily-operations` | `team_directory_preserves_owner_node_and_lifecycle_scope` tests ownership and lifecycle scope. Named seat transfer keeps the stable destination identity. The revoked-coordinator replacement checks test denial of a live old authority and recovery after retirement. The recorded platform checks retain failures and skips. | 4 |

The earlier platform records include 2,042 passing Mac tests,
1,976 passing Linux tests, and 139 passing PostgreSQL 19 cases. The
Windows run passed 1,241 of 1,242 tests. The same-subscription Report
wait failure was followed by 20 passing focused runs. The failed full
run remains part of the evidence. The checks above qualify the specific
claims in the table. Use the [release criteria](../roadmap/v0-0-3.md#remaining-release-work)
to qualify the installed candidate.

## Remaining rows for v0.0.3

The 105 rows use the original inventory's task line numbers. C03 is
included in the closed count. The
[installed Linux and Server rehearsal](../experiments/server/operational-replacement-acceptance.md#installed-linux-and-server-rehearsal)
and its follow-up provide partial evidence for the open rows below. The
candidate container readiness probe has its own closed row. The
[release criteria](../roadmap/v0-0-3.md#completion-criteria) apply to the
exact release build.

| Disposition | Rows |
| --- | ---: |
| Closed | 39 |
| Wait for candidate checks | 4 |
| Close with the Windows overnight checks alone | 0 |
| Wait for the isolated Mac installed run | 15 |
| Wait for the standard-user Windows GUI run | 13 |
| Close at publication | 3 |
| Next release | 31 |
| **Total** | **105** |

The development build `e6013402c59cd669f01d6db4aec118197e040f7e`
passed 2,064 macOS tests, 1,997 Linux tests, 1,249 native Windows tests,
141 PostgreSQL 19 tests, and 56 substitute end-to-end scenes. The real-agent run passed 14 of
15 trials. Herdr Team creation timed out in the first run before
Task read and passed a separate run on the same build. The installed
runs still have login, provider, and deployment conditions beyond those
trials. Native Windows automated checks and the standard-user GUI
walkthrough provide separate evidence.
Cross-platform rows are counted once. The Linux rehearsal and follow-up
covered enrollment, cleanup, and the rejected writes. Candidate deployment,
replacement, and installed Mac and Windows GUI checks remain before publication.

| Original task row | Disposition | Evidence or remaining check |
| --- | --- | --- |
| `add-server-client:3` | Closed | Previously accepted in the evidence table above. |
| `add-shared-config:5` | Mac installed run | Match one failure notice to the original pending Message and confirm zero recipient input in the installed Herdr run. |
| `add-shared-config:10` | Closed | SQLite Picker and PostgreSQL enrollment tests keep destination, input authority, and count unchanged when an unsupported recorded language falls back to English. |
| `add-team-messages:5` | Closed | C03: CLI and Server rejection checks each passed five times with no rejected body in the human or JSON output, Server reply, or captured trace. |
| `add-team-messages:8` | Closed | Previously accepted in the evidence table above. |
| `add-team-messages:6` | Closed | The Ledger tests retain rejection of a retired preparation across restart, without another body or delivery. |
| `autostart-services:5` | Mac installed run | Reboot a clean Mac installation and verify the new Worker PID and the same Node. |
| `autostart-services:9` | Candidate checks | The [Linux rehearsal](../experiments/server/operational-replacement-acceptance.md#installed-linux-and-server-rehearsal) recorded relogin on the same Nodes, late Task delivery once with a start Receipt, uninstall, and cleanup. Service restart and journal-failure handling remain open under [Linux service acceptance](../../openspec/changes/autostart-services/tasks.md#2-linux-worker). |
| `autostart-services:13` | Next release | Deferred in [next-release verification](../roadmap/v0-0-3.md#next-release-verification). |
| `autostart-services:17` | Next release | Deferred in [next-release verification](../roadmap/v0-0-3.md#next-release-verification). |
| `converge-local-installations:12` | Closed | Previously accepted in the evidence table above. |
| `converge-local-installations:13` | Closed | Previously accepted in the evidence table above. |
| `converge-local-installations:24` | Closed | Previously accepted in the evidence table above. |
| `converge-local-installations:11` | Mac installed run | Check one parent, child, and listener on fresh installation and bootstrap, including the incompatible-child refusal and Linux control. |
| `converge-local-installations:14` | Mac installed run | Verify installed child replacement preserves the listener and delivers the waiting Receipt once without repeating input. |
| `converge-local-installations:23` | Mac installed run | Verify repair and upgrade preserve enrollment and foreign settings. Share the Windows installation and removal result. |
| `converge-local-installations:30` | Next release | Deferred in [next-release verification](../roadmap/v0-0-3.md#next-release-verification). |
| `converge-local-installations:31` | Next release | Deferred in [next-release verification](../roadmap/v0-0-3.md#next-release-verification). |
| `converge-local-installations:32` | Next release | Deferred in [next-release verification](../roadmap/v0-0-3.md#next-release-verification). |
| `converge-local-installations:18` | Mac installed run | Qualify the installed Unix provider round trips and share the Linux and Windows manual workflow evidence. |
| `define-central-server-deployment:6` | Closed | Previously accepted in the evidence table above. |
| `define-central-server-deployment:5` | Candidate checks | The [earlier Linux rehearsal](../experiments/server/operational-replacement-acceptance.md#installed-linux-and-server-rehearsal) covered effective ports, shutdown, request recovery, and zero Ready results with an unavailable Ledger. Repeat the deployment checks with the release image and the directly installed non-root service. |
| `define-central-server-deployment:10` | Closed | Linux rehearsal: digest-pinned image, non-root service, read-only mounts, authenticated HTTP/2, and isolated health. |
| `define-central-server-deployment:16` | Candidate checks | The [earlier Linux rehearsal](../experiments/server/operational-replacement-acceptance.md#installed-linux-and-server-rehearsal) reconciled original Messages, Tasks, and Results on both deployments. Verify replacement reads and writes on both documented deployments with the release build. |
| `define-central-server-deployment:15` | Next release | Deferred in [next-release verification](../roadmap/v0-0-3.md#next-release-verification). |
| `define-central-server-deployment:11` | Publication | Check that the public image tag resolves to the approved digest and can be pulled anonymously. |
| `deliver-directly:3` | Closed | Previously accepted in the evidence table above. |
| `deliver-directly:4` | Mac installed run | The fixtures `a_pending_queue_acceptance_report_does_not_block_the_same_window` and `a_current_result_ends_the_assignee_task_waiting_display` cover continued delivery without repeated input and clearing the waiting display without a new Receipt. The [installed delivery check](../roadmap/v0-0-3.md#remaining-release-work) remains open. |
| `deliver-directly:13` | Next release | Deferred in [next-release verification](../roadmap/v0-0-3.md#next-release-verification). |
| `deliver-task-cancellation:3` | Closed | Previously accepted in the evidence table above. |
| `deliver-task-cancellation:7` | Closed | The 25th build adds evidence for one cancellation and notice commit, rollback, and competing writes. |
| `deliver-task-cancellation:8` | Closed | SQLite and PostgreSQL reader-gate tests prove rollback without partial cancellation or retroactive notices. |
| `deliver-task-cancellation:10` | Mac installed run | Cancel in the installed CLI and verify one notice and Receipt in the original conversation and zero input in the reused window. |
| `explain-ledger-reader-shutdown:9` | Closed | Candidate image: the in-container probe returned Ready and exit 0 on the overridden port. The file-configured port returned exit 4 without the override. The same-build Linux suite covered typed readiness and recovery. |
| `explain-ledger-reader-shutdown:5` | Next release | Deferred in [next-release verification](../roadmap/v0-0-3.md#next-release-verification). |
| `fence-claude-conversation-attachments:3` | Next release | Deferred in [next-release verification](../roadmap/v0-0-3.md#next-release-verification). |
| `fence-claude-conversation-attachments:7` | Next release | Deferred in [next-release verification](../roadmap/v0-0-3.md#next-release-verification). |
| `fence-claude-conversation-attachments:8` | Next release | Deferred in [next-release verification](../roadmap/v0-0-3.md#next-release-verification). |
| `fence-claude-conversation-attachments:9` | Next release | Deferred in [next-release verification](../roadmap/v0-0-3.md#next-release-verification). |
| `fence-claude-conversation-attachments:13` | Next release | Deferred in [next-release verification](../roadmap/v0-0-3.md#next-release-verification). |
| `fence-claude-conversation-attachments:14` | Next release | Deferred in [next-release verification](../roadmap/v0-0-3.md#next-release-verification). |
| `fence-claude-conversation-attachments:15` | Next release | Deferred in [next-release verification](../roadmap/v0-0-3.md#next-release-verification). |
| `guide-seated-agents:7` | Next release | Deferred in [next-release verification](../roadmap/v0-0-3.md#next-release-verification). |
| `guide-seated-agents:13` | Next release | Deferred in [next-release verification](../roadmap/v0-0-3.md#next-release-verification). |
| `guide-seated-agents:17` | Next release | Deferred in [next-release verification](../roadmap/v0-0-3.md#next-release-verification). |
| `guide-seated-agents:19` | Next release | Deferred in [next-release verification](../roadmap/v0-0-3.md#next-release-verification). |
| `install-agent-skills:14` | Next release | Deferred in [next-release verification](../roadmap/v0-0-3.md#next-release-verification). |
| `install-agent-skills:15` | Next release | Deferred in [next-release verification](../roadmap/v0-0-3.md#next-release-verification). |
| `install-agent-skills:28` | Next release | Deferred in [next-release verification](../roadmap/v0-0-3.md#next-release-verification). |
| `isolate-terminal-host-boundary:9` | Closed | Previously accepted in the evidence table above. |
| `isolate-terminal-host-boundary:5` | Windows GUI run | Complete two-logon Windows caller-proof negatives and the supported manual positive. Reuse the Unix control. |
| `isolate-terminal-host-boundary:13` | Mac installed run | Lose a Picker confirmation reply and reconcile from the display with the original ID and no input in another seat. |
| `isolate-terminal-host-boundary:14` | Mac installed run | Unregister during observation without changing foreign integration. Verify independent input and zero disabled-plugin input, including the Windows control. |
| `isolate-terminal-host-boundary:18` | Mac installed run | C08: the 25th build adds both-Ledger delivery and Receipt contrasts. Verify the neutral window selector and shipped core skill with the installed candidate and share the Windows result. |
| `isolate-terminal-host-boundary:19` | Mac installed run | Run the installed hook without the plugin, then compare the same candidate's bundled and standalone assets. Share the Windows result. |
| `notify-member-turn-ended:5` | Closed | Previously accepted in the evidence table above. |
| `notify-member-turn-ended:72` | Next release | Deferred in [next-release verification](../roadmap/v0-0-3.md#next-release-verification). |
| `notify-member-turn-ended:78` | Next release | Deferred in [next-release verification](../roadmap/v0-0-3.md#next-release-verification). |
| `notify-member-turn-ended:83` | Next release | Deferred in [next-release verification](../roadmap/v0-0-3.md#next-release-verification). |
| `notify-member-turn-ended:52` | Closed | SQLite and PostgreSQL recovery fixtures release unanswered expired slots once and preserve slots held by an in-progress response. |
| `notify-member-turn-ended:60` | Closed | Both Ledgers refuse unarmed, unsubscribed, retired, and superseded checks without input permission or a missed-check notice. |
| `rebind-member-session:6` | Closed | Previously accepted in the evidence table above. |
| `rebind-member-session:5` | Closed | Seat writer tests pair authority checks with original-ID reconciliation after a lost reply. |
| `rebind-member-session:10` | Closed | Both Ledgers grant zero open Tasks to an unverified or ambiguous successor and preserve the verified-success control. |
| `rebind-member-session:11` | Closed | Revoked-coordinator recovery tests preserve work, reject retired authority, and reconcile the original ID after a lost reply. |
| `rebind-member-session:15` | Mac installed run | Switch a real Claude conversation during input. Require zero remaining bytes in the new conversation and a late Receipt attached only to the old attempt. |
| `rebind-member-session:16` | Mac installed run | Earlier real Herdr resumes retained the seat, pending Message and Task, and Report authority. The same-terminal repair (`53ff7ee00`, exercised on development build `ea94ecfff`) passed the real Claude Code Member and coordinator controls. The Member received the pending Message once. The coordinator received the pending Result once and could read the earlier Report. `member/show` passed all four ordinary-terminal and all four Herdr substitute pairings on `cac707c2e`. Repeat the installed workflow and old-seat checks on the exact candidate. |
| `rebind-member-session:20` | Closed | The existing Worker tests refuse a changed Claude conversation after connecting and write zero bytes under the old observation. |
| `record-runtime-quota-notices:5` | Next release | Deferred in [next-release verification](../roadmap/v0-0-3.md#next-release-verification). |
| `record-runtime-quota-notices:12` | Next release | Deferred in [next-release verification](../roadmap/v0-0-3.md#next-release-verification). |
| `recover-commands-during-server-replacement:7` | Closed | Previously accepted in the evidence table above. |
| `recover-commands-during-server-replacement:8` | Closed | Previously accepted in the evidence table above. |
| `recover-commands-during-server-replacement:9` | Closed | Previously accepted in the evidence table above. |
| `recover-commands-during-server-replacement:10` | Closed | Previously accepted in the evidence table above. |
| `recover-commands-during-server-replacement:28` | Closed | Previously accepted in the evidence table above. |
| `recover-commands-during-server-replacement:12` | Candidate checks | The [Linux follow-up](../experiments/server/operational-replacement-acceptance.md#linux-follow-up) records one loopback HTTP Server swap and one HTTP Worker child swap, plus earlier separate-Node TLS evidence. Earlier passing subsets include three [old-to-new HTTP swaps](../experiments/server/develop-server-swap-stage-one.md#revised-candidate-results) and one HTTP and three HTTPS [same-build swaps](../experiments/server/develop-server-swap-stage-one.md#ordered-drain-results). The [Stage 1 matrix](../../openspec/changes/recover-commands-during-server-replacement/design.md#stage-1-acceptance) still requires five same-build Server swaps per transport and the separate negative cases. No qualifying same-build matrix runs on the release candidate are recorded here. The approved old-to-new cohort moved to [next-release verification](../roadmap/v0-0-3.md#next-release-verification) because v0.0.3 starts with a fresh Ledger and matching builds. |
| `recover-commands-during-server-replacement:24` | Windows GUI run | Keep the Windows Member, Status, Report and original subscription across replacement. Share both Ledger restores and verify old-authority refusal. |
| `recover-commands-during-server-replacement:17` | Next release | Deferred in [next-release verification](../roadmap/v0-0-3.md#next-release-verification). |
| `recover-commands-during-server-replacement:18` | Next release | Deferred in [next-release verification](../roadmap/v0-0-3.md#next-release-verification). |
| `recover-commands-during-server-replacement:19` | Next release | Deferred in [next-release verification](../roadmap/v0-0-3.md#next-release-verification). |
| `recover-commands-during-server-replacement:11` | Closed | The [Linux follow-up](../experiments/server/operational-replacement-acceptance.md#linux-follow-up) records a local hook acknowledgement and one matching Ledger Receipt at each interruption boundary. All four Server and Worker child swaps recorded zero permits from the old generation and one from the new generation. |
| `recover-commands-during-server-replacement:20` | Closed | The Linux follow-up restored the SQLite copy using SQLite CLI 3.38.0. Three original Command IDs and one start Receipt matched with zero repeat input, complementing the same-build PostgreSQL restore. |
| `seated-run-commands:5` | Closed | Previously accepted in the evidence table above. |
| `seated-run-commands:20` | Closed | Previously accepted in the evidence table above. |
| `seated-run-commands:16` | Closed | The added active-Team test rejects Role creation by an ordinary Member and records zero Events. |
| `support-native-windows-worker:5` | Windows GUI run | Approve enrollment from a standard Windows login and check the same Node after signing in again. |
| `support-native-windows-worker:9` | Windows GUI run | Use real Codex in the dedicated Herdr window and verify the pre-prompt thread and correct window authority. |
| `support-native-windows-worker:14` | Windows GUI run | Verify input refusal from another user or logon, a neighboring window, and an old generation. |
| `support-native-windows-worker:21` | Windows GUI run | Manually pick up one Task, report one Result, and close it from the coordinator, with zero automatic permits or start Receipts. |
| `support-native-windows-worker:28` | Windows GUI run | Use the approved CI ZIP with its provenance, digest, and signing decision for fresh installation, upgrade, and real Codex. |
| `support-native-windows-worker:39` | Windows GUI run | Install, reboot, complete the manual workflow, and remove the same candidate. Match the artifact identities across OSes. |
| `support-native-windows-worker:51` | Windows GUI run | Keep one console-free login Worker and owned scheduled entry through setup and sign-in. Remove only the owned registration. |
| `support-native-windows-worker:43` | Next release | Deferred in [next-release verification](../roadmap/v0-0-3.md#next-release-verification). |
| `support-native-windows-worker:34` | Publication | Check the published tag against the approved digest and provenance. |
| `support-native-windows-worker:47` | Publication | Verify the package through the published channel after listing. |
| `use-code-enrollment-only:7` | Windows GUI run | Check Windows credentials in a standard interactive login before and after interrupted enrollment. |
| `use-code-enrollment-only:11` | Mac installed run | Verify the same Node, new Worker generation, old-generation refusal, and original Receipt after the Mac login or reboot. |
| `use-code-enrollment-only:15` | Windows GUI run | Linux accepted the trusted name and rejected both an untrusted CA and a name absent from the certificate with zero registrations. Complete the Mac and Windows login controls. |
| `use-enrolled-nodes-for-daily-operations:3` | Closed | Previously accepted in the evidence table above. |
| `use-enrolled-nodes-for-daily-operations:8` | Closed | Previously accepted in the evidence table above. |
| `use-enrolled-nodes-for-daily-operations:14` | Closed | Previously accepted in the evidence table above. |
| `use-enrolled-nodes-for-daily-operations:16` | Closed | Previously accepted in the evidence table above. |
| `use-enrolled-nodes-for-daily-operations:6` | Windows GUI run | The [Linux rehearsal](../experiments/server/operational-replacement-acceptance.md#installed-linux-and-server-rehearsal) covered enrollment and cleanup. The [Linux follow-up](../experiments/server/operational-replacement-acceptance.md#linux-follow-up) verified the other-user and revoked-credential refusals with zero writes or input. Complete the Windows same-logon control. |
| `use-enrolled-nodes-for-daily-operations:15` | Closed | Linux rehearsal: all services stopped before backup. The matching build restored original PostgreSQL IDs, Report, and Receipt without rewriting. |
| `use-enrolled-nodes-for-daily-operations:10` | Windows GUI run | Create a Team from an eligible unlabeled Herdr window and check refusal for foreign, occupied, and Member-only cases. |
