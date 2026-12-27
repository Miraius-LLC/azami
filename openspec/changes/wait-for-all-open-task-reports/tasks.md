## 1. Integrate with the shared read path

## 2. Verify the wait contract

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

## Consolidated acceptance

- [ ] Verify bounded explicit-Task page groups under the current prepared authority, including consumed-page positions, mixed body and item failures, continuation fairness, and bounded idle backoff. Record SQL and response-size bounds in the existing wait qualification.
