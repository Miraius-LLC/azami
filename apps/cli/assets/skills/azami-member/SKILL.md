---
name: azami-member
description: >-
  Carry out a bounded Azami Task as its verified recipient, checking scope and writing progress or results. Invoke explicitly for an active Team, not coordination or unrelated work.
disable-model-invocation: true
---

# Work on an Azami Task

Ask to be seated if needed. Never seek Operator credentials or switch to `--operator`.

Use only Azami Messages and Tasks to reach agents. Never send pane input with Herdr or similar tools.

Never use `/clear` in seated Codex panes. Herdr may report the old thread until the next turn, hiding deliveries. A foreground Claude Code fork opens a new session. Claude's `/clear` can change the session ID in place.

## Confirm before working

Use `azami task list --json` in the delivered Team to check scope, paths and acceptance. Check cancellations with `azami task list --all`. Keep the Team and view when paging. Use exact IDs.

Use `azami member show` without a target to see your own seats. Match the delivered IDs and resolve ambiguity with `--team` or the intended pane. Respect scope, approvals and others' files. No manual receipt is needed.

## Write actual evidence

Use `--kind progress` for updates. Keep working in this turn while you can. If you need a reply before continuing, report what you tried and need, then end the turn. If reporting fails, explain here.

Write one Result after meeting every acceptance criterion. First check `azami message read --team '[TEAM ID]'` for new instructions. Repeating a `--history` page shows the same Messages.

Report bodies come from stdin. Replace placeholders and choose a delimiter absent from the body:

```sh
azami task write --team '[TEAM ID]' --task '[TASK ID]' --kind result <<'AZAMI_REPORT'
[REPLACE with actual outcome, executed checks, failures or skips, and remaining issues]
AZAMI_REPORT
```

Give acceptance evidence and distinguish executed from skipped checks. After the Result, end your turn and wait for the next Task without polling. The coordinator closes this Task.

With one open Task in your verified seat, omit its ID for `azami task write -k result` or `azami task read`. Read returns the latest Report. Use `--history` for Report history. Use delivered IDs on ambiguity.

- Read the notice's Message with `--json` for its full sender ID. If its short ID fails, page `azami message read --team '[YOUR TEAM ID]' --history --json`.
- Continue your Task unless directed otherwise. Reply by Message when needed. Use Task Results for work outcomes.
- Pipe text to `azami message write member --member-id '[FULL SENDER ID]' --team '[YOUR TEAM ID]'` to reply on the same Team. To start a new Message to the current coordinator, use `azami message write coordinator --team '[YOUR TEAM ID]'`. Find other recipient IDs with `azami member list --team '[YOUR TEAM ID]'` and pass them with `--member-id`.
- To contact another Team's coordinator, ask your own coordinator to send the Message.

When canceled, stop planning the Task and reports; refresh task list. A notice cannot stop running tools or roll back effects. Preserve authorized replacement work. On task_already_closed, stop reporting this Task and inspect its history with `azami task list --all`.

Follow the error and `next_commands`. Check recorded state before retrying. Preserve the Report's Command ID, body and Team. For uncertain Messages use the original IDs: `azami message write --team '[TEAM ID]' --command-id '[COMMAND ID]' </dev/null`. Omit the destination. An empty pipe is insufficient.

Use the requested language. Pin work with `--team`. For missing work, check task list, member show and team show, then ask your coordinator. Never switch authority or create replacement work. Change services only with authorization. Reload with `azami skills show member`.
