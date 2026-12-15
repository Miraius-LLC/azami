---
name: azami-member
description: >-
  Carry out a bounded Azami Task as its verified recipient, checking scope and writing progress or results. Invoke explicitly for an active Team, not coordination or unrelated work.
disable-model-invocation: true
---

# Work on an Azami Task

Use this skill for Azami Tasks. If you have no verified seat, ask to be seated. Never seek Operator credentials or switch to `--operator`.

## Confirm before working

Read `azami task list --json` with the delivered Team context for the original request, allowed paths and acceptance. Check cancellations with `azami task list --all`. Page in the same Team and view. Use the exact Team, Member and Task IDs from Azami.

If identity is unclear, use `azami member show` and match the delivered IDs to a verified seat. Use `--team` if needed, then the intended pane if still ambiguous. `--member` selects a target. Keep to scope and approval limits; leave other Members' files alone. Report dependencies and wait for coordination. No manual receipt is needed.

## Write actual evidence

When blocked, promptly write Progress with what you tried and what is needed, then wait. If Azami reporting is unavailable, explain the blocker in this conversation.

Before writing a Result, run `azami message read --team '[TEAM ID]'` and incorporate any new instructions.

Reports take their body from stdin. Replace every bracketed placeholder; never execute this example unchanged. Choose a delimiter absent from your actual body:

```sh
azami task write --team '[TEAM ID]' --task '[TASK ID]' --kind result <<'AZAMI_REPORT'
[REPLACE with actual outcome, executed checks, failures or skips, and remaining issues]
AZAMI_REPORT
```

Use `--kind progress` for questions, updates or blockers. Provide acceptance evidence in Results and distinguish checks you ran from checks you skipped. The coordinator accepts and closes the Task.

Task write/read may omit --task only when exactly one currently held open Task resolves in one verified context. Prefer the delivered explicit IDs; never select the latest Task. Read recorded bodies with `azami task read '[TASK ID]' --team '[TEAM ID]'`.

- Read a notified Message with `azami message read '[MESSAGE ID]' --team '[YOUR TEAM ID]'`. Expecting a Message? Check with `azami message read --team '[YOUR TEAM ID]'`.
- After reading, continue your Task unless directed otherwise. Reply by Message when needed. Use Task Results for work outcomes.
- Pipe text to `azami message write coordinator --team '[YOUR TEAM ID]'` or to `azami message write member --member '[RECIPIENT ID]' --team '[YOUR TEAM ID]'` for another seated Member on your active Team. Find recipient IDs with `azami member list --team '[YOUR TEAM ID]'`. For a reply, use the sender ID shown by `message read`.
- To contact another Team's coordinator, ask your own coordinator to send the Message.

When canceled, stop planning the Task and reports; refresh task list. A notice cannot stop running tools or roll back effects. Preserve authorized replacement work. On task_already_closed, stop reporting this Task and inspect its history with `azami task list --all`.

On failure, follow the error and next_commands. Inspect recorded state before retrying uncertain writes; preserve command ID, body and context when recovery permits. Do not create replacement work or switch authority. Use `azami task write --help` for installed syntax.

Use the requested language. This skill grants no extra permission to send Messages or edit files. Pin continuing work with `--team`. For missing work inspect task list, member show and team show, then ask your coordinator. Refer unresolved delivery to a human; change services only with authorization. After losing guidance, reload with `azami skills show member`.
