## 1. Integrate with the shared read path

- [x] 1.1 Wait for the single Execute snapshot and Message shared-entry
  integration. Use the landed typed preparation, retry and observation checks.
- [x] 1.2 Extend prepared wait with all-open mode and regenerate protocol
  bindings. Use current coordinator and Report-read authority and the
  existing open predicate. Reuse Team wakes, body reads, capacity and drain.
  Use the current authorized snapshot for both Report selection and empty
  versus nonempty timeout evidence.
- [x] 1.3 Add the scoped cursor and localized, shell-quoted next actions.
  Include the review-then-close action for Result and the continuation for
  both Report kinds. Retain the retry and Task list on timeout in both output
  modes. Keep explicit Task waits, their output and Result redisplay unchanged.

## 2. Verify the wait contract

- [x] 2.1 Cover zero open Tasks followed by creation and a Report, commits
  before and after subscription, a lost notification, and a match beyond
  sixteen open Tasks. Exercise capacity fallback, interruption and Server
  replacement using the original cursor and deadline.
- [x] 2.2 Reproduce three repeats of an unclosed Result without a cursor.
  Show that closing after review and repeating the same wait reaches the
  next Task. Show that keeping the Task open and passing the cursor skips the
  duplicate and still observes a later Result. Cover a lost cursor, a filter
  change, Progress without close, oversized or expired bodies, and a body
  failure without cursor advancement.
- [x] 2.3 Exercise the new coordinator observing preexisting work and the old
  seat losing authority. Cover regular Member refusal, assignee handover,
  closed or canceled Task races and loss of authority at the body read.
  Check a failure described in a Result and canceled work visible via
  `task list --all`. Exercise SQLite and disposable PostgreSQL, verify
  generated bindings and run the explicit wait regressions.
- [x] 2.4 Check Japanese and English text and JSON against the coordinator
  replacement and timeout examples in [the design](design.md#acceptance-examples).
  Cover an empty scope, a nonempty scope with no matching Report and
  timeout before the first authorized check. Assert the exact continuation
  arguments, Task list action, unchanged timeout exit and retry safety,
  and omission of `unconfirmed_task_ids` in all-open success.
- [x] 2.5 After this mode lands, use the existing held-wait fixture to compare
  commit-to-body latency, RPCs, SQL and decoded rows under long idle,
  large-history and mixed-Report load.
  Confirm that omitted targets add no ID refresh RPC or per-Task RPC and that
  explicit waits retain their fast path and drain budget. Preregister any
  timing trial and ship its result and generated index with the decision.

### Review regression coverage

The shared-entry tests assert a two-RPC initial match with a full reader
registry, separate hold-capacity fallback and interruption, confirmation
after a unary deadline, and timeout before the first snapshot. They also
cover a notification lost before a new poll, a cursor across Server
replacement, close and cancellation races, coordinator and assignee
handover, and expired and oversized bodies. The CLI unit tests fix both
languages, the text and JSON actions, and cursor preservation on refusal.

The [PostgreSQL cost comparison](../../../docs/experiments/cli/task/open-task-wait-cost.md)
records RPCs, SQL exchanges, and decoded history rows for matched and
idle workloads. The [post-integration held-wait qualification](../../../docs/experiments/cli/task/open-task-wait-qualification.md)
records the long-idle, large-history and mixed-Report comparisons, the explicit
fast path and the 32-waiter drain on SQLite.

## 3. Update help and instructions

- [x] 3.1 Update `task wait --help` and its English and Japanese messages.
  Use the help copy in the design. Show the coordinator requirement, both
  invocation forms, closing after checking the Result, and when to continue
  with a cursor. Check rendered help and the canonical command table.
- [x] 3.2 Update `docs/task-wait.md` with the ordinary close-and-repeat
  workflow, the open-Task continuation and recovery after losing the cursor.
  Document timeout actions, `task list --all` for cancellations, and how
  explicit wait differs. Include localized and JSON examples.
- [x] 3.3 Update the wait block of
  `apps/cli/assets/skills/azami-coordinator/SKILL.md` and the OpenSpec draft
  if still maintained. Teach repeating the same wait after verifying and
  closing, and use the cursor when keeping a Task open. Keep the Member
  skill focused on assigned work.
- [x] 3.4 Run OpenSpec strict, tracked documentation and the command surface
  check after the implementation and documentation updates.

- [ ] Complete the remaining held-wait measurements in task 2.5 for long idle, large histories, and mixed Reports, and record the results.

## Consolidated acceptance

- [ ] Verify bounded explicit-Task page groups under the current prepared authority, including consumed-page positions, mixed body and item failures, continuation fairness, and bounded idle backoff. Record SQL and response-size bounds in the existing wait qualification.
- [ ] Verify held waits return the matching Report and body within the original authority, cursor, and deadline. Keep explicit and all-open regressions, notification-loss and saturation checks, and record commit-to-body latency and drain under the current wait qualification.
