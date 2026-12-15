## 1. Integrate with the shared read path

- [ ] 1.1 Wait for the single Execute snapshot and Message shared-entry
  integration. Use the landed typed preparation, retry and observation checks.
  Apply this delta after `wait-for-task-reports`, `batch-task-wait-reads` and
  `return-task-reports-from-held-waits` when consolidating the specs.
- [ ] 1.2 Add the targetless wait mode to the existing prepared wait and
  regenerate protocol bindings. Require the selected coordinator's current
  authority, select their original issues that are still open, and return the
  earliest eligible Report with its authorized body or availability outcome.
  Reuse the held RPC, Team notification, capacity and shutdown handling.
- [ ] 1.3 Add the scoped sequence cursor and the localized, shell-quoted
  continuation command. Preserve the existing JSON cursor and body conventions
  and the typed failure for an unauthorized Member. Keep explicit Task waits,
  including their cursor and Result redisplay.

## 2. Verify the wait contract

- [ ] 2.1 Cover zero open Tasks followed by creation and a Report, commits
  before and after subscription, a lost notification, idle timeout with no
  Reports, and a match beyond sixteen open Tasks. Exercise capacity fallback,
  interruption and Server replacement using the original cursor and deadline.
- [ ] 2.2 Reproduce an unclosed Result that repeats without a cursor. Confirm
  that using the returned cursor surfaces the next Task's Report and still
  observes a later Result for the first Task. Cover Progress mode, mismatched
  cursor scope or filter, oversized body and expired body boundaries, and
  body-read errors without advancing the cursor.
- [ ] 2.3 Check regular Member refusal, different issuers across coordinator
  replacement, assignee handover, closed or canceled Task races and lost
  authority between match and body. Exercise SQLite and disposable PostgreSQL
  at the normal CLI entry point. Run the explicit wait regressions and verify
  generated bindings.
- [ ] 2.4 Use the existing held-wait fixture to compare commit-to-body latency,
  RPCs, SQL and decoded rows under idle, large-history and mixed-Report load.
  Confirm that omitted targets add no ID refresh RPC or per-Task RPC and that
  explicit waits retain their fast path and drain budget. Preregister any
  timing trial and ship its result and generated index with the decision.

## 3. Update help and instructions

- [ ] 3.1 Update `task wait --help` and its English and Japanese messages.
  Show both invocations, the acting coordinator requirement, the behavior
  with no work and the next command with the cursor. Check rendered help.
- [ ] 3.2 Update `docs/task-wait.md`.
  Show the targetless flow through the
  next Report, the repeated-Result case, and separate explicit-wait cursor
  semantics. Include text and JSON continuation and timeout recovery.
- [ ] 3.3 Update the wait block of
  `apps/cli/assets/skills/azami-coordinator/SKILL.md` and its OpenSpec skill
  draft if still maintained. Teach how to carry the returned cursor for the
  same Team and mode and when to name an explicit Task. Keep the Member
  skill focused on assigned work.
- [ ] 3.4 Run OpenSpec strict, tracked documentation and the command surface
  check after the implementation and documentation updates.
