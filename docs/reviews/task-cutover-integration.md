# Task command cutover integration checks

Verification revision: `9f2de4b3`, including `25af583`. Scope: integration of
the [Team and Task CLI changes](../../openspec/changes/archive/2026-12-24-rename-run-to-team/proposal.md).

## Integrated changes

- `6371dba`: Task identifiers, Formation defaults and Worker delivery text.
- `a14074c`: Worker login services, with explicit `worker start` arguments.
- `c4985f0`: Task waiting and bundled role skills; all bundled commands are
  checked by the real parser without an ignored-test exception.
- `cef2d8b`: public command and upgrade documentation.
- `875d6e3`: generated Task IDs in integrated lifecycle fixtures.
- `ac0f480`: latest rollback guidance (`a2ae365`), Task help placeholders,
  setup reference, and execution of the unchanged delivered report command.

The integration retains frozen wire fields and older stored identifiers.
The service definition conflict diagnostic directs users who replaced the
binary before removing an old registration to uninstall using the previous
binary, then install using the new binary. No live registration was changed.

## Executed verification

- Initial `mise run check`: exit 1; 185 passed, 2 failed, 36 skipped and 537
  not executed due to fail-fast. Failures were the ended-Run creation replay
  contract and integrated fixtures using old IDs for newly created Tasks.
- The disposable SQLite server, Worker connection and fake Herdr lifecycle
  test passed after fixture correction. It covers create, delivery, reports,
  wait and close. It also executes the exact report command extracted from
  the Worker-rendered delivery through `/bin/sh`, with stdin body and an
  isolated environment, then verifies the body in Task reports.
- English and Japanese executable help passed checks for the setup reference
  and the three `<TASK>` positional placeholders.
- Service unit tests: 21 passed, 3 ignored real-LaunchAgent cases.
- Skill unit tests: 14 passed, including every bundled command's parser check.
- `mise exec -- cargo nextest run --workspace --locked --profile ci
  --no-fail-fast`: 724 executed, 722 passed, 2 failed, 36 skipped. The added
  failure was an outdated `<ASSIGNMENT>` expectation in the nested help test.
- After correcting that expectation, the same no-fail-fast command completed
  with exit 100: 724 executed, 723 passed, 1 failed, 36 skipped. Only
  `late_evidence_is_read_only_and_does_not_change_command_replays` remains
  failing with `Ledger(RunEnded)`; the owning change is correcting it to
  preserve recorded creation replay after Run end. No expectation was relaxed.

## Intermittent hook lock investigation

The initial ordinary `cargo test -p azami-cli` run failed at the immediate
post-`drop(lock)` installation in `competing_hook_writers_preserve_settings`
with `HookInstallConflict`. A separate skill-length failure in that run was
corrected by shortening the new guidance, without increasing the budget.

The hook implementation and test are byte-identical to integration base
`2368e20` (SHA-256
`c2b18207c82c0ddb757f96ce19b210673719d73b15672cdb9c17bbbab6e56413`).
The lock test originated in `5c422f1`. It uses a unique temporary directory;
inspection found no shared fixture path or global environment mutation.
Another existing test starts a shell concurrently, so inherited descriptor
lifetime was considered but not established as the cause.

The isolated hook test passed. A subsequent diagnostic run of the complete
CLI library with its normal parallel test runner (`cargo test -p azami-cli
--lib --no-fail-fast`) passed all 95 tests. Both full nextest runs also passed
the hook test. A standalone temporary-directory probe of immediate lock
reacquisition concurrent with shell spawning observed no conflicts, either
with drop-only release or explicit unlock (5,000 attempts each).

These diagnostic successes do not resolve or erase the original failure.
There is no evidence yet to justify changing lock semantics, extending waits,
serializing unrelated tests, or accepting retries as verification. The
intermittent failure is recorded as unresolved in pre-existing code; it was
not reproduced on a historical checkout, so its historical occurrence is
not claimed.

## Final verification after the replay correction

Merged `25af583` without changing the ended-Run replay test expectation.
`mise run check` completed with exit 0: 724 tests passed, 36 skipped; doc
tests also passed. The previously failing ended-Run replay, lifecycle test,
hook lock test and bundled-command parser test passed. OpenSpec strict
validation passed all 42 items. `git diff --check` passed.

A search for `azami assign`, top-level `azami status`, `azami run panes`,
`azami install hooks`, `azami uninstall hooks`, `--assignment`,
`assignment_defaults` and `Azami Assignment` found no matches in the current
README, CLI conventions, agent integration architecture, configuration,
server operations, getting-started, task-wait and worker-service guides,
bundled skills, locales, GitHub workflows, Dockerfile and Compose file.
The broader documentation search retains intentionally labeled old-version
upgrade steps, the old-table rename instruction, historical experiments and
release/review records. Bare `azami worker` in the service guide is explicitly
the obsolete registration being removed, not a current startup instruction.
`member current` does not occur in bundled skills or their source drafts.

## Not executed and remaining observations

- The earlier intermittent hook lock failure remains unexplained; final
  success does not establish its cause or constitute a fix.
- PostgreSQL, actual LaunchAgent registration, OS login/reboot, containers,
  and other operating systems were not exercised in these checks.
- No push (including dry-run), live service operation, or user configuration
  change was performed.
