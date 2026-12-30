## 1. Qualify the native boundaries

- [ ] 1.1 Check the installed Codex App Server schema and a disposable
  stdio fixture on Linux, macOS and Windows. Start a fresh thread with
  zero prompts. Cover response-before-notification and the reverse,
  including approval, interruption or completion before the start
  response. Verify exact request/thread/turn correlation and reject wrong
  IDs or either missing frame. Preserve valid human approvals.
- [ ] 1.2 Prototype the contract in a dedicated automatic pane. Before
  installed acceptance, qualify the visible explicit typing mode with OS
  line editing. Verify entry as provider writing becomes ready, keys and
  paste during the handoff, draft preservation during provider output,
  submit and cancel. Require no automatic write during typing mode.
  Verify readiness waits yield to pending terminal events, approvals
  and EOF. Qualify the same-logon Windows
  transport and a safe suspend-aware clock across two processes. Cover
  sleep after Begin and while waiting to write.

## 2. Stage A: connect the existing Delivery lifecycle

The Server, Worker, and owner paths are integrated for Linux and macOS.
The isolated checks cover offer recovery after reader retirement, provider
write ordering, and Receipt replay. Installed qualification is still open,
and Windows stays manual.

- [ ] 2.1 Negotiate Worker and exact live owner capability. Share the
  reservation and CheckRecovery predicate, and recheck it with the exact
  placement and generation at Begin. Exercise mixed old and new launches,
  repeated native IDs and same-pane replacement. Verify ineligible
  targets retain no offer capacity. Keep stock routes available.
- [ ] 2.2 Count actual provider input frames. Assert zero when draft,
  paste, approval, EOF or an expired permit wins before the first write,
  including after suspend. Replay a permit after losing the first ACK,
  and after a verified non-submission, and verify it cannot open a
  second write. Exercise a partial frame and loss at the write boundary.
  Cover cancellation or reassignment ordered before and after Begin.
- [ ] 2.3 Persist correlated evidence through the existing Receipt spool.
  Cover loss before persistence, Worker replacement and replay after
  persistence with a lost upload ACK, duplicate evidence, and a late
  Receipt on its original Ledger. Validate current upload authentication
  separately from original admission evidence on SQLite and PostgreSQL.
  Reject both directions of a hook/owned provenance mismatch. Reoffer
  only with verified non-submission through existing recovery. With both
  evidence arrival orders, write the full frame within the permit, let
  the permit expire, and release the missing evidence before the separate
  correlation deadline. Require one Receipt, no retransmission, and the
  stream and normal human controls still available. Leave the outcome
  unknown if the missing frame arrives after the correlation deadline.
- [ ] 2.4 On installed qualified Linux, macOS and standard-user Windows
  11 x64, seat a fresh owned pane from a separate coordinator before
  its first prompt. Assign a Task and verify one automatic turn, one
  correlated Receipt, Task list and Result, then coordinator read and
  close. Verify a deferred Task starts when idle without a user nudge.
  Check stock Codex and Claude Code traffic alongside manual panes.
  On macOS also run the
  [historical fixture and successor coverage](../../../../docs/experiments/worker/retired-unix-owned-codex.md)
  with the terminal plugin excluded and a foreground Worker.

## 3. Stage B: qualify workflow parity

- [ ] 3.0 Deliver ordinary Messages through the existing owner Ready/Submit
  exchange on the existing direct Message path. Keep the exact window,
  owned session, placement and generation through offer, pre-write and
  settlement. Reuse the existing outcome and reconciliation paths. Exercise
  missing capabilities, stale or replaced windows and turns, loss before
  or during the provider write, duplicate offers and lost acknowledgments.
- [ ] 3.0.1 Use the isolated
  [historical fixture and successor coverage](../../../../docs/experiments/worker/retired-unix-owned-codex.md)
  with Codex 0.180.0. Prove failure before the change. Hold the model's
  response while a separate seat writes the Message, require an input
  attempt before releasing the response, and verify that the full body
  is consumed once in the original turn with one Receipt. Check an idle
  owned window too. Run the same acceptance on Unix and standard-user
  Windows 11 with the real provider and a local synthetic model. Verify
  shared suspend-aware deadlines and zero provider writes after expiry
  on Windows. Preserve Task and managed Codex acceptance.

- [ ] 3.1 Keep the Task open while the Member asks a question and the
  coordinator answers through existing Messages. The reply wakes the
  idle owned conversation, which reports the Result for the same Task.
  Verify normal coordinator read and close. Verify Progress guidance
  or its documented Message equivalent.
- [ ] 3.2 Verify cancellation reasons reach idle owners and remain
  visible and pending during a running turn or approval. Check
  coordinator visibility of pending, deferred and unknown outcomes.
  Verify a notice neither approves nor interrupts an active turn. In
  both cases let the pane become idle and verify the same reason is
  delivered without a prompt or nudge. Require proven non-submission
  and a current notice and placement. Exercise a stale destination and
  an unknown prior submission, with no new input in either case.
- [ ] 3.3 Restart the machine and Codex separately. Rebind a verified
  same-window successor automatically. Use existing authorized seating
  when same-window continuity cannot be proved. Recover the same open Task and
  its Messages. Continue only work proven unsent, with no replay of an
  unknown outcome. Check old-Ledger reconciliation in the cutover
  rehearsal. Include an in-flight owned Delivery in the common planned
  Worker and Server replacement checks defined by
  [owned Member stage 3](../2026-12-27-own-member-sessions/tasks.md#3-retire-the-stock-codex-path-and-qualify-the-release)
  and the [roadmap](../../../../docs/roadmap/v0-0-3.md#completion-criteria).
- [ ] 3.3a Implement Herdr owned Member Message reply, same-window
  observation rebind and surviving-owner reattachment in that order.
  In one isolated real Codex run, replace the Worker with a different
  build during a turn and verify the same provider and thread continue.
  Exit Codex and reopen it in the same window. Verify one automatic seat
  change, one Message body, one Receipt, and a reply with the existing
  Member CLI. Use focused regressions for another window, a live previous
  owner, stale caller authority and uncertain input across replacement.
  With two seats in the same window, end only B and verify only B follows C.
  Exercise both Message commit orders against withdrawal. Verify no body,
  Event or Delivery row when withdrawal wins and one original Command ID
  when commit wins. Check macOS evidence after replacing the executable
  before choosing the reattachment check. Run the workspace check against
  the resulting candidate.
- [ ] 3.4 Obtain the coordinator migration decision and qualify the
  approved workflow from Team creation and seating to Task, Messages,
  cancellation, read and close. Document the installed console mode and
  automatic/manual behavior. Land stock rejection last, within the
  approved role scope, after Stages A and B pass.
