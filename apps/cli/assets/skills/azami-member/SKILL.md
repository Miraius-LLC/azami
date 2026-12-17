---
name: azami-member
description: >-
  Carry out a bounded Azami Task as its verified recipient, checking scope and writing progress or results. Invoke explicitly for an active Team, not coordination or unrelated work.
disable-model-invocation: true
---

# Work on an Azami Task

Ask to be seated if needed. Never seek Operator credentials or switch to `--operator`.

Use only Azami Messages and Tasks to reach agents. Never send pane input with Herdr or similar tools.

Never use `/clear` in seated Codex panes. Herdr can point to the old thread until the next turn, so deliveries can go unseen. In Claude Code, Ctrl+B and `/background` can fork the conversation.

## Confirm before working

Use `azami task list --json` in the delivered Team to check scope, paths and acceptance. Check cancellations with `azami task list --all`. Keep the Team and view when paging. Use exact IDs.

Match the delivered IDs to your verified seat with `azami member show`. Resolve ambiguity with `--team` or the intended pane. `--member` selects a target. Respect scope, approvals and others' files. Report dependencies and wait for coordination. No manual receipt is needed.

## Write actual evidence

When blocked, promptly write Progress with what you tried and what is needed, then wait. If Azami reporting is unavailable, explain the blocker in this conversation.

Before writing a Result, list received Messages with `azami message read --team '[TEAM ID]'`. Read new instructions by Message ID and incorporate them.

Reports take their body from stdin. Replace every bracketed placeholder; never execute this example unchanged. Choose a delimiter absent from your actual body:

```sh
azami task write --team '[TEAM ID]' --task '[TASK ID]' --kind result <<'AZAMI_REPORT'
[REPLACE with actual outcome, executed checks, failures or skips, and remaining issues]
AZAMI_REPORT
```

Use `--kind progress` for questions, updates or blockers. Provide acceptance evidence and distinguish executed from skipped checks. The coordinator closes the Task.

Task write/read may omit --task only when exactly one currently held open Task resolves in one verified context. Prefer the delivered explicit IDs; never select the latest Task. Read recorded bodies with `azami task read '[TASK ID]' --team '[TEAM ID]'`.

- Read a notified Message with `azami message read '[MESSAGE ID]' --team '[YOUR TEAM ID]'`. Continue unless redirected. Reply by Message and record work outcomes in Task Results.
- Pipe text to `azami message write coordinator --team '[YOUR TEAM ID]'` or to `azami message write member --member '[RECIPIENT ID]' --team '[YOUR TEAM ID]'` for another seated Member on your active Team. Find recipient IDs with `azami member list --team '[YOUR TEAM ID]'`. For a reply, use the sender ID shown by `message read`.
- To contact another Team's coordinator, ask your own coordinator to send the Message.

When canceled, stop planning the Task and reports; refresh task list. A notice cannot stop running tools or roll back effects. Preserve authorized replacement work. On task_already_closed, stop reporting this Task and inspect its history with `azami task list --all`.

Follow the error and `next_commands`. Inspect recorded state before retrying. Retry a Report only when permitted, preserving its Command ID, body and Team. Look up uncertain Message writes by original Command ID and Team with no destination and empty stdin. Never switch authority or create replacement work. Check `azami task write --help`.

Use the requested language. Stay within Message and edit permissions. Pin work with `--team`. If work is missing, check task list, member show and team show, then ask your coordinator. Refer unresolved delivery to a human. Change services only with authorization. Reload guidance with `azami skills show member`.
