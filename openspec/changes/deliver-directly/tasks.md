## Direct delivery

- [ ] On the installed candidate, verify delivery during busy turns, after compaction, and after a lost acknowledgement. Verify continued delivery after a pending queue acknowledgement, one input to the intended conversation, original input evidence through verified seat recovery, and clearing the waiting display when the assignee records a Result without a new Receipt. On the installed Herdr build, also verify the Ledger records the seated coordinator as actor, the unroutable Message remains deferred, the coordinator receives one notice, and the recipient receives zero inputs.

The fixtures
`a_pending_queue_acceptance_report_does_not_block_the_same_window` and
`a_current_result_ends_the_assignee_task_waiting_display` cover these outcomes.
The [acceptance inventory](../../../docs/reviews/v0-0-3-acceptance-evidence.md#remaining-rows-for-v003)
records the remaining installed-build check. A lost acknowledgement can lead
to a notice before the recipient starts
reading. If a Worker reconnects after losing the reply to a confirmed socket
handoff, the recheck keeps its original deadline. A matching late Receipt
withdraws a failure notice that has yet to reach the sender.

See [seat recovery](../rebind-member-session/tasks.md) for work that follows the conversation and [next-release verification](../../../docs/roadmap/v0-0-3.md#next-release-verification) for delivery route consolidation.

- [x] Show the current window evidence, sender Team reference, and waiting history markers with English and Japanese output and mixed-version coverage.
