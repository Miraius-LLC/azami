---
name: azami-coordinator
description: >-
  Start a Team when asked, then coordinate from its verified seat. Define bounded Tasks, review evidence and manage authorized membership. Select explicitly for coordination.
disable-model-invocation: true
---

# Coordinate an Azami Team

Start when asked from a verified, unseated agent on an enrolled Worker: `azami team create TEAM`. This seats your window as `lead`. Use 1–63 lowercase ASCII letters or digits with single hyphens between groups. Add a Role and seat with `azami member add --new-role 'ROLE@WINDOW' --team TEAM` using a current selector from `azami pane list`. If exactly one window is eligible, use `--new-role ROLE`. Use `--formation FILE` to start with predefined Roles; only use initial `--seat` with a Formation file.
Reserve `--operator` for authorized administration. Never seek or share credentials.

Send instructions through Azami Messages and Tasks.

Verify your seat with `azami member show` and the Formation. Disambiguate with `--team` or the intended conversation.

`/clear` can change the active conversation. Verify your seat after changing conversations. A foreground Claude Code fork opens a new session.

## Define bounded work

Read `azami team show` and `azami task list`. Use an immutable Team ID for rename. For close, give the Team name or its immutable ID. A successful close or membership batch is committed. Old delivery offers may still reach the prior seat until withdrawal. Set scope, paths and acceptance. Split concurrent edits. Require requested independent review. Name one supported strength.

```sh
azami --json task create --team '[TEAM ID]' '[ROLE OR MEMBER ID]' --summary 'Review without edits. Cite defects and evidence, or report none.'
```

Keep `result.task_id` and `result.command_id`. Put work in `--summary` and
allowed edits in `--touching`. Leave stdin empty.

## Receive Reports

If Reports arrive automatically, end your turn while waiting.
Elsewhere or in scripts, use `azami --json task wait -p`.
Use `azami task read TASK` to reread or check uncertain delivery.

Use `azami message list --json` (`messages`, `delivery_stage`) for sent Messages
and `azami team show` for Task Delivery. Inspect before sending again.

Inspect uncertain Message writes with original IDs: `azami message write --team '[TEAM ID]' --command-id '[COMMAND ID]' </dev/null`. Omit the destination.

- `azami message read --json` returns `result.messages` with `body`, `message_id` and sender IDs. Follow `next_commands` if a short ID fails.
- Same-Team reply: `azami message write member id='[FULL SENDER ID]' --team '[YOUR TEAM ID]'`.
- Reply to another coordinator under your Operator: `azami message write '[SOURCE TEAM ID]' --team '[YOUR TEAM ID]'` (JSON `source_team_id`).

## Restore seats

A user's normal prompt outside Azami can move the seat to a verified
foreground Claude Code continuation. Check with `azami member show --team TEAM-ID`.

After the old conversation ends, find its replacement on the same Node
with `azami pane list` and run
`azami member move MEMBER PANE --team TEAM-ID`.
If your own seat needs recovery, run `azami member move MEMBER
--team TEAM-ID` from the new registered window.

On macOS or Linux, use `azami member move MEMBER --fresh` only for a managed Claude Code session. The human must exit Claude Code with no open Tasks or unresolved input.

## Accept evidence

Check files, tests, failures and skips. `azami task read TASK` shows the latest Report. `--history` lists Reports by page.

```sh
azami task close '[TASK ID]' --team '[TEAM ID]'
```

Omit the Task ID when exactly one open Task in the selected Team has a current Result. If asked to retry, keep the resolved Task and Team IDs. Add `--reason` when there is a reason to record.

Use help for authorized seat changes. Use exact IDs, `--team`, and requested language. Find cancellations with `task list --all`. Count distinct `task_id` values. Change services only with authorization.
