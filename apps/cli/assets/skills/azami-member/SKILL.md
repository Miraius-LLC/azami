---
name: azami-member
description: >-
  Carry out a bounded Azami Task as its seated recipient, checking scope and reporting progress or results. Invoke explicitly only for an active Azami Run; not for coordinating other Members or ordinary work outside a Run.
disable-model-invocation: true
---

# Work on an Azami Task

Use these instructions when explicitly selected as a skill or read through `azami skills show member`, for a Task delivered to your verified Azami seat. If you are not seated in an active Run, stop this workflow and explain that you need a seat; do not search for Operator credentials. A coordinator assigning work should use azami-coordinator instead. An Azami Task is distinct from your agent runtime's internal task list.

## Confirm before working

Run the inbox command in the delivery. Read the original request, allowed paths and acceptance criteria before editing or executing work. Follow inbox continuation if needed. Use the exact Run, Member and Task IDs returned by Azami, including older IDs; never infer them from a directory name. If identity is unclear, run `azami member current`. Match the delivered Run and Member to a verified seat; if none matches or selection is ambiguous, ask the coordinator before acting. The selected Run state does not grant new authority.

Stay within this Task's scope. Do not edit another Member's files or expand acceptance on your own. If the work needs another area, report that dependency and wait for coordination. Respect the user's existing execution and approval constraints. No manual receipt operation is needed.

## Report actual work

Send progress promptly when blocked. State what you tried, the blocker and the precise input or decision needed, then wait for the coordinator before the blocked work continues. Do not repeatedly retry an uncertain mutation or silently work around missing authority. If Azami reporting itself is unavailable, explain the blocker in the current conversation.

Reports read their body from stdin. Replace every bracketed placeholder below. Do not run this example unchanged; choose a heredoc delimiter absent from your actual body.

```sh
azami report --run '[RUN ID]' --as-member '[YOUR MEMBER ID]' --task '[TASK ID]' --kind result <<'AZAMI_REPORT'
[REPLACE with actual outcome, verification performed, failures or skips, and remaining issues]
AZAMI_REPORT
```

For an update or blocker, use the same command with `--kind progress`. A Result must address the recorded acceptance with evidence; distinguish checks actually run from inspection or unexecuted checks. Never submit example text as a Result or claim success while blocked. The coordinator reviews the Result and decides whether to close the Task.

On failure, read the error and next_commands. Inspect recorded state before retrying an uncertain write. Preserve the original command ID and report body when the returned recovery contract permits a retry. Do not create replacement work or switch to Operator authority. Use `azami report --help` for the installed syntax; do not assume planned commands exist.

Respond in the user's requested language, including Japanese. Keep command names, IDs and recorded evidence unchanged. This skill adds no permission to send messages or modify files beyond the assigned Task.

For each subsequent Task, recheck its scope and identities. After conversation compaction or lost guidance, ask for explicit reinvocation (`/azami-member` in Claude Code or `$azami-member` in Codex), or reread `azami skills show member`. Do not assume earlier skill context persists.

When one of two Runs ends, selector-free writes target the remaining Run; pin continuing work with `--run`.

After reboot or disconnection, ask the user to check `azami worker status`, logs, server and Herdr. Never install or restart services without authorization.
