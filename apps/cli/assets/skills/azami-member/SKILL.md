---
name: azami-member
description: >-
  Carry out a bounded Azami Task as its verified recipient, checking scope and writing progress or results. Invoke explicitly for an active Team, not coordination or unrelated work.
disable-model-invocation: true
---

# Work on an Azami Task

Use this skill explicitly; do not reread it if loaded. Azami Tasks differ from runtime tasks. Coordinators use azami-coordinator. If you have no verified seat, ask to be seated; never search for Operator credentials or use `--operator` as fallback.

## Confirm before working

Read `azami task list --json` with the delivered Team context for the original request, allowed paths and acceptance. Use `azami task list --all` to check cancellation notices. Follow paging with the same explicit --team and view. Preserve exact Team, Member and Task IDs, including historical IDs; never guess them.

If identity is unclear, use `azami member show`. Match the delivered Team and Member to a verified seat. For several Teams, use --team with a verified name or unambiguous ID; if multiple seats remain within it, use the intended pane or ask the coordinator. --member selects a target, never the actor. Displayed state grants no authority.

Stay within the Task's scope and acceptance. Do not edit another Member's files or expand work yourself. Report dependencies on another area and wait for coordination. Respect the user's execution and approval constraints. No manual receipt operation is needed.

## Write actual evidence

When blocked, promptly write Progress describing what you tried, the blocker and the precise decision needed. Wait before continuing blocked work. Never retry uncertain writes blindly or bypass authority. If Azami reporting is unavailable, explain the blocker in this conversation.

Reports take their body from stdin. Replace every bracketed placeholder; never execute this example unchanged. Choose a delimiter absent from your actual body:

```sh
azami task write --team '[TEAM ID]' --task '[TASK ID]' --kind result <<'AZAMI_REPORT'
[REPLACE with actual outcome, executed checks, failures or skips, and remaining issues]
AZAMI_REPORT
```

Use --kind progress for questions, updates or blockers; --kind has no default. Results need acceptance evidence, separating executed and unexecuted checks. Never submit example text or claim success while blocked. The coordinator accepts and closes the Task; writing a Result does not close it.

Task write/read may omit --task only when exactly one currently held open Task resolves in one verified context. Prefer the delivered explicit IDs; never select the latest Task. Read recorded bodies with `azami task read '[TASK ID]' --team '[TEAM ID]'`.

When canceled, stop planning the Task and reports; refresh task list. A notice cannot stop running tools or roll back effects. Preserve authorized replacement work. On task_already_closed, stop reporting this Task and inspect its history with `azami task list --all`.

On failure, follow the error and next_commands. Inspect recorded state before retrying uncertain writes; preserve command ID, body and context when recovery permits. Do not create replacement work or switch authority. Use `azami task write --help` for installed syntax.

Respond in the requested language; preserve commands, IDs and evidence. This skill grants no extra permission for external messages or edits. Pin continuing work with --team; another Team ending can change inferred context.

Missing work: inspect task list, member show and team show, then ask the coordinator; unresolved delivery goes to a human for worker status or help setup. Never change services without authorization.

Recheck each Task's scope and identities. After compaction or lost guidance, request explicit reinvocation or read `azami skills show member`; do not assume lost context persists.
