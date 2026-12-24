# Loopback integration test timeouts

2026-12-24, macOS. This review compares existing logs from separate development
branches. No new load or workspace check was started for the review.

## Findings

- Several runs lost progress at loopback transport boundaries. Initial Worker
  connection failed before publishing observations in some cases. Others
  reached an authenticated generation, then timed out reading the Picker
  view or crossing a Worker or Server replacement. The same symptom also
  occurs in the owned MCP fixture, which does not require Herdr or a Worker
  subprocess.
- Source-port exhaustion was observed during the 12-way
  `message_reads_and_lookup_use_shared_entry` stress run. At 12:25:12,
  `net.inet.tcp.pcbcount` was 451. It reached 17,527 at 12:25:33
  and plateaued around 17,400. The source port range was 49152–65535
  (16,384 ports), and TIME_WAIT was 30 seconds
  (`net.inet.tcp.msl=15000`). The host-wide PCB total includes listener
  and peer entries as well as outbound connections. It measures socket
  pressure alongside the plateau and address allocation error. The
  shared check queue allowed six concurrent jobs, with two or three full
  workspace checks overlapping.
- Only one individual failure can be tied to address allocation. The
  Report fixture's upstream [loopback TCP connect](../../apps/azami/tests/cli_smoke.rs)
  returned Darwin errno 49 (`EADDRNOTAVAIL`) before writing request
  headers. The listener fixture retains the server port across startup
  and replacement. For the other failures, the host snapshots did not
  identify which connection or phase exhausted its budget.
- Simultaneous work is a plausible amplifier. The failures move between
  tests and stages, a related full run passed all 1,823 tests, and all 26
  failures selected from two later workspace runs passed at lower
  concurrency on the same built revision. The queue's one-minute load at
  admission was 11.47 for the green run, 8.73 for a later default run with eight failures, and 13.98 for
  the eight-thread run with 18 failures. These are admission snapshots,
  not measurements at the failed requests. The available records do not
  distinguish CPU scheduling, socket allocation, storage wait, and process
  startup for the timeout-only cases. HTTPS failures reported
  `Unavailable`, while plain loopback and in-process tests failed too.
  There is no captured certificate rejection, signing delay, file-open
  failure, bind collision, or process-limit error linking these failures.
- The two integrated Message read failures had a different diagnosis.
  Both returned `client_member_credential_rejected` with
  `member_binding_rejected` after a Worker generation change. That confirms
  the reported authority boundary and leaves the origin of the stale or
  missing binding unresolved. The PostgreSQL-labelled run passed its
  selection preflight and stopped in the ordinary SQLite suite.
- One run separately returned HTTP 503 where the retired RPC fixture
  expected 404. Three earlier failures were wording assertions. Those four
  failures provide no timing evidence.

## Wait boundaries

Seconds marked “total” are nextest's elapsed time for the complete test.
A budget is the configured upper bound for the particular wait when the
source identifies one. A recorded reconnect duration is an observed
substage. A dash means the logs cannot isolate an elapsed substage.

Run labels identify the Codex check (`6b580ccc7`), leftovers checks
(final `78cf0a167`), Delivery check, integrated PostgreSQL-labelled check,
and Worker/CLI checks. The log line
numbers point to the first failure header in each input log.

| Run and line | Test | Total (s) | Observed failure boundary | Wait evidence |
| --- | --- | ---: | --- | --- |
| Codex 244 | `coordinator_assigns_and_assignee_reads_and_reports_from_verified_panes` | 25.414 | CLI Task Report RPC | — |
| Codex 263 | `joined_worker_and_server_deliver_to_native_claude_and_codex` | 6.049 | Picker-view RPC while waiting for Worker observations | 4 s RPC budget |
| Codex 307 | `busy_codex_window_does_not_delay_a_message_to_another_window` | 10.156 | Both current Worker observations did not arrive | 10 s fixture budget. Worker disconnected 4.508 s |
| Codex 341 | `task_writes_keep_their_dispatch_and_reconciliation_boundaries` | 0.845 | Task create at the Execute admission fault. Unavailable | — |
| Codex 385 | `automatic_delivery_uses_the_mcp_placement_even_when_the_pane_has_other_seats` | 0.010 | Owned MCP placement selection. Unavailable | — |
| Codex 404 | `running_worker_resubscribes_after_server_replacement` | 6.787 | Replacement Worker reconnected. The following fixture check failed | 1.203 s disconnected |
| Codex 423 | `foreground_loss_after_execute_withholds_the_buffered_reply` | 5.009 | Owned MCP relay/adapter exchange did not finish | 5 s combined budget |
| Codex 442 | `foreground_loss_after_prepare_prevents_result_execute` | 5.010 | Owned MCP relay/adapter exchange did not finish | 5 s combined budget |
| Codex 461 | `foreground_loss_after_task_list_prepare_prevents_execute` | 5.010 | Owned MCP relay/adapter exchange did not finish | 5 s combined budget |
| Codex 480 | `foreground_loss_withholds_the_buffered_task_list` | 5.011 | Owned MCP relay/adapter exchange did not finish | 5 s combined budget |
| Codex 499 | `worker_history_confirmation_with_lost_commit_ack_withdraws_remote_notice` | 13.197 | Picker-view RPC during the Worker observation wait | 4 s RPC budget |
| Leftovers initial 601 | `production_api_distinguishes_retired_rpcs_from_unavailable_admission` | 0.048 | Retired RPC returned 503 instead of 404 | — |
| Leftovers final 145 | `foreground_notices_use_both_output_terminals_and_preserve_diagnostics_and_json` | 1.646 | An RPC in the foreground Worker notice fixture. Unavailable | — |
| Leftovers final 192 | `unscoped_create_reconciliation_requires_the_original_delivery` | 0.034 | Initial Worker handshake, then panic stack overflow | — |
| Leftovers final 207 | `worker_observations_are_accepted_and_resynchronized_over_the_connection` | 0.030 | Initial Worker observation connection. Unavailable | — |
| Leftovers final 226 | `task_create_retry_keeps_recorded_id_if_reoffer_reservation_fails` | 1.752 | Replacement Worker handshake, then panic stack overflow | — |
| Leftovers final 241 | `coordinator_creates_four_roles_while_work_is_active` | 18.048 | Operator CLI server call in the role-add fixture | — |
| Leftovers final 260 | `coordinator_assigns_and_assignee_reads_and_reports_from_verified_panes` | 19.748 | Member Task list RPC | — |
| Delivery 450 | `message_reads_and_lookup_use_shared_entry` | 1.913 | Command-ID lookup rejected the Member binding after Worker replacement | — |
| Integrated 176 | `message_reads_and_lookup_use_shared_entry` | 1.167 | Message read rejected the Member binding after Worker replacement | — |
| Worker/CLI initial 224 | `coordinator_creates_four_roles_while_work_is_active` | 17.240 | Localized wording assertion | — |
| Worker/CLI initial 290 | `coordinator_assigns_and_assignee_reads_and_reports_from_verified_panes` | 18.768 | Localized wording assertion | — |
| Worker/CLI initial 356 | `uncertain_team_close_guides_the_operator_to_team_show` | 0.010 | Localized wording assertion | — |
| Worker/CLI 239302eb7 185 | `report_read_tolerates_a_missing_session_but_refuses_a_different_session` | 4.760 | Picker-view RPC after simulated disappearance/change of a session | 4 s RPC budget |
| Worker/CLI 239302eb7 222 | `sqlite_enrolled_window_moves_coordinator` | 2.248 | Coordinator recovery could not confirm its outcome | — |
| Worker/CLI 239302eb7 266 | `pending_open_wait_survives_worker_observation_gap_and_server_replacement` | 15.345 | No new Prepare seen after Server replacement | up to 5 s at this step |
| Worker/CLI 239302eb7 319 | `shared_reads_distinguish_an_unseated_pane_from_a_seat_on_another_team` | 10.065 | Both current Worker observations did not arrive | 10 s fixture budget |
| Worker/CLI 239302eb7 354 | `accepted_hook_receipt_recovers_after_server_and_worker_replacement` | 0.214 | BindDeliverySession during Receipt recovery setup. Unavailable | — |
| Worker/CLI a3ac632d7 default 145 | `open_task_wait_follows_reports_and_preserves_continuation` | 4.935 | Task wait deadline expired before checking the open Tasks | 1 s CLI budget |
| Worker/CLI a3ac632d7 default 195 | `message_notice_session_change_is_visible_to_the_sender` | 8.871 | Picker-view RPC while polling for the changed session | 4 s RPC budget |
| Worker/CLI a3ac632d7 default 227 | `explicit_coordinator_messages_use_shared_entry` | 16.364 | Proxy did not receive the gated Execute | 5 s wait |
| Worker/CLI a3ac632d7 default 271 | `pending_result_wait_survives_worker_observation_gap_and_server_replacement` | 10.095 | Both current Worker observations did not arrive | 10 s fixture budget |
| Worker/CLI a3ac632d7 default 307 | `pending_wait_refuses_a_seat_changed_after_renewal` | 10.048 | Both current Worker observations did not arrive | 10 s fixture budget |
| Worker/CLI a3ac632d7 default 346 | `pending_wait_renews_reader_twice_and_prints_one_result` | 10.066 | Both current Worker observations did not arrive | 10 s fixture budget |
| Worker/CLI a3ac632d7 default 382 | `prepare_short_task_hides_another_assignees_full_id` | 10.053 | Both current Worker observations did not arrive | 10 s fixture budget |
| Worker/CLI a3ac632d7 default 418 | `prepared_report_reads_finish_while_the_worker_is_disconnected` | 4.153 | Picker-view RPC during the Worker observation wait | 4 s RPC budget |
| Worker/CLI a3ac632d7 8 threads 136 | `coordinator_assigns_and_assignee_reads_and_reports_from_verified_panes` | 0.035 | Initial Worker handshake. Unavailable | — |
| Worker/CLI a3ac632d7 8 threads 155 | `picker_rejects_a_replaced_seat_before_confirmation_without_announcing` | 0.124 | Picker fixture Worker connection. Unavailable | — |
| Worker/CLI a3ac632d7 8 threads 174 | `picker_sends_only_the_localized_first_turn_to_a_pending_window` | 0.208 | Picker fixture Worker connection. Unavailable | — |
| Worker/CLI a3ac632d7 8 threads 193 | `picker_requires_fresh_confirmation_when_a_seat_is_added` | 0.241 | Picker fixture Worker connection. Unavailable | — |
| Worker/CLI a3ac632d7 8 threads 212 | `picker_withdraws_the_notice_if_work_arrives_during_disband` | 0.431 | Picker fixture Worker connection. Unavailable | — |
| Worker/CLI a3ac632d7 8 threads 231 | `repeated_setup_registration_reuses_the_same_node_credential_without_a_client` | 0.096 | Repeated Node enrollment RPC. Unavailable | — |
| Worker/CLI a3ac632d7 8 threads 250 | `system_roots_authenticate_handshake_and_enrollment` | 0.046 | HTTPS Node enrollment returned Unavailable | — |
| Worker/CLI a3ac632d7 8 threads 274 | `pending_worker_registration_refuses_before_redisplaying_the_code_after_changing_server` | 0.193 | Registration exited before showing the approval prompt | — |
| Worker/CLI a3ac632d7 8 threads 299 | `coordinator_creates_four_roles_while_work_is_active` | 10.258 | Report proxy upstream loopback TCP connect returned EADDRNOTAVAIL | — |
| Worker/CLI a3ac632d7 8 threads 321 | `enrolled_team_create_uses_saved_origin` | 10.188 | Enrolled Team creation fixture returned Unavailable | — |
| Worker/CLI a3ac632d7 8 threads 340 | `setup_guides_to_registration_and_saved_private_tls_credential_starts_worker` | 0.129 | HTTPS registration exited before showing the approval prompt | — |
| Worker/CLI a3ac632d7 8 threads 365 | `task_create_retry_keeps_recorded_id_if_reoffer_reservation_fails` | 0.031 | Initial Worker handshake, then panic stack overflow | — |
| Worker/CLI a3ac632d7 8 threads 380 | `unscoped_create_reconciliation_requires_the_original_delivery` | 0.030 | Initial Worker handshake, then panic stack overflow | — |
| Worker/CLI a3ac632d7 8 threads 395 | `worker_observations_are_accepted_and_resynchronized_over_the_connection` | 0.031 | Initial Worker observation connection. Unavailable | — |
| Worker/CLI a3ac632d7 8 threads 414 | `foreground_notices_use_both_output_terminals_and_preserve_diagnostics_and_json` | 0.389 | An RPC in the foreground Worker notice fixture. Unavailable | — |
| Worker/CLI a3ac632d7 8 threads 434 | `worker_recovers_origin_with_a_registered_credential` | 2.892 | Worker origin recovery returned Unavailable | — |
| Worker/CLI a3ac632d7 8 threads 453 | `a_retained_client_can_read_teams_over_private_tls_until_revoked` | 5.355 | Member credential exchange failed during the retained-client fixture | — |
| Worker/CLI a3ac632d7 8 threads 472 | `enrolled_popup_creates_with_the_reviewed_seats_in_english` | 11.990 | Operator role-add CLI exited unsuccessfully before notice collection | — |

## Existing stress evidence

The harness ran 240 trials per revision with 12 processes in parallel.
It ran the candidate block first and the base block second. The base
(`b80655942`) failed 2/240, and the integrated candidate
(`506ff7a6e`) failed 10/240. Both had failures late in the block. The
different run windows and absent resource measurements prevent attributing
the difference to the candidate.

| Revision | Trial numbers | Total range (s) | Observed failure boundary |
| --- | --- | ---: | --- |
| Base | 220 | 10.74 | No current observations within the 10 s fixture budget |
| Base | 225 | 13.22 | Command-ID lookup child did not exit within 10 s |
| Candidate | 208, 210, 212, 213, 214 | 10.97–12.23 | Member delete child did not exit within 10 s |
| Candidate | 215, 219 | 10.06–10.53 | No current observations within the 10 s fixture budget |
| Candidate | 216 | 5.83 | Picker-view RPC deadline while waiting for observations |
| Candidate | 218, 220 | 10.49–12.09 | Proxy did not see the expected request during Worker replacement |

For another occurrence, correlate the first failing request's phase and
underlying I/O error with source port allocation and TCP socket states,
scheduler run queue, and filesystem latency at that time. The current
capture establishes host-wide source-port exhaustion during the stress run.
Only the observed EADDRNOTAVAIL can be linked to a particular failure.
For the Message cases, trace the prepared binding revision and Worker
generation across the replacement independently. A follow-up serial count
found 78 TCP connections per test, including 39 upstream proxy connections.
[Message read fixture connection count](../experiments/check/message-read-fixture-connections.md).

## Panic stack overflow

The macOS crash reports for both smoke tests show the guard-page fault
inside libunwind's unwind phase, above `run_member_report_contract` and
the default Tokio test runtime. Their preceding panic was the
`Unavailable` handshake result. One happened while replacing a Worker.
The boxed fixture Future still has a large generated poll frame in the
debug build. The two tests were calling it directly from Tokio's test
thread, whereas the other callers use the existing named fixture thread
with an 8 MiB stack and forward the original panic to the test harness.

Use the same [fixture runner](../../apps/azami/tests/cli_smoke.rs) for
both cases. The connection and its assertion still fail normally when
the Worker is unavailable. The fix changes only the test's execution
boundary and leaves timeouts and recovery behavior intact.

A temporary fault returned `ClientError::Unavailable` at the initial
handshake in each test, one test process at a time. After the change
both surfaced the original assertion failure and Cargo exited 101,
with no stack overflow or SIGABRT. The injected fault was removed
before running the ordinary cases. Both then passed individually (1.75 s
and 0.66 s, exit 0). No full workspace check was run for this change.
