---
name: azami-member
description: >-
  Carry out a bounded Azami Task as its verified recipient, checking scope and writing progress or results. Invoke explicitly for an active Team, not coordination or unrelated work.
disable-model-invocation: true
---

# Work on an Azami Task

Ask the coordinator to seat you if needed. Never seek or share credentials.

Use only Azami Messages and Tasks to reach agents.

`/clear` can change the active conversation. Verify your seat after changing conversations. A foreground Claude Code fork opens a new session.

## Confirm before working

The default Codex launch on macOS and Linux uses the standard Codex interface without the `task_list` or `task_result` MCP tool. The Windows owned launcher still provides those tools. Use the seated CLI for the steps below.

Use `azami task list --json` in the delivered Team to check scope, paths and acceptance. Check cancellations with `azami task list --all`. Keep the Team and view when paging. Use exact IDs.

Use `azami member show` without a target to see your own seats. Match the delivered IDs and resolve ambiguity with `--team` or the intended conversation. Respect scope, approvals and others' files. No manual receipt is needed.

## Write actual evidence

Use `--kind progress` for updates. Keep working in this turn while you can. If you need a reply before continuing, report what you tried and need, then end the turn. If reporting fails, explain here.

Read the latest update with `azami message read`. Add `--history` to review multiple updates. Write one Result when all criteria are met.

Report bodies come from stdin. Replace placeholders and choose a delimiter absent from the body:

```sh
azami task write TASK -k result <<'AZAMI_REPORT'
[REPLACE with actual outcome, executed checks, failures or skips, and remaining issues]
AZAMI_REPORT
```

Give acceptance evidence, including skipped checks. In JSON, `result.report_id` confirms recording and `result.delivery_stage` describes notification. End your turn after the Result.

With one open Task in your verified seat, omit its ID for `azami task write -k result` or `azami task read`. Read returns the latest Report. Use `--history` for Report history. Use delivered IDs on ambiguity.

- In `azami message read --json`, use `result.messages` with `body`, `message_id` and `source_member_id`. Follow `next_commands` if a short ID fails.
- Continue your Task unless directed otherwise. Reply by Message when needed. Use Task Results for work outcomes.
- Reply on the same Team with `azami message write member id='[FULL SENDER ID]'`. Address a new Message to `azami message write coordinator`. Find other IDs with `azami member list` and use `id=MEMBER_ID`.
- To contact another Team's coordinator, ask your own coordinator to send the Message.

When canceled, stop planning the Task and reports; refresh task list. A notice cannot stop running tools or roll back effects. Preserve authorized replacement work. On task_already_closed, stop reporting this Task and inspect its history with `azami task list --all`.

Follow the error and `next_commands`. Check recorded state before retrying. Preserve the Report's Command ID, body and Team. Use the short lookup after success. For uncertain Messages use the original IDs: `azami message write --team '[TEAM ID]' --command-id '[COMMAND ID]' </dev/null`. Omit the destination. In PowerShell, replace the redirection with an empty pipeline (@() | azami ...).

When a Message or Task input is awaiting confirmation, wait for the original delivery.

Use the requested language. Specify `--team` when several seats match. For missing work, check task list and your seat, then ask the coordinator. Never create replacement work or change services without authorization.
