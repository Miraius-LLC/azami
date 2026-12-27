---
name: azami-coordinator
description: >-
  Start or coordinate an Azami Team when explicitly asked. Assign bounded Tasks, review evidence, and manage authorized membership.
disable-model-invocation: true
---

# Coordinate an Azami Team

From a verified unseated window, run `azami team create TEAM` to become `lead`. Names use 1–63 lowercase letters or digits with single hyphens between groups. Find ready windows with `azami --json pane list` and seat one with `azami member add --new-role 'ROLE@WINDOW'`. A ready window can join before its conversation starts. Windows Codex needs Herdr. Use `--new-role ROLE` for a sole eligible window, or `azami member add` with one vacancy and one eligible window. Use `--formation FILE` for predefined Roles. Initial `--seat` requires a Formation file.
Use your verified coordinator seat. Verify it with `azami member show` and the Formation after every conversation change, including `/clear`. Select the intended conversation or use `--team`. Never seek or share credentials.

## Define bounded work

Read `azami team show` and `azami task list`. Rename with `azami team rename --name NAME`. Close with `azami team close TEAM` (name or eight-digit reference). Success confirms commit. Old offers may arrive until withdrawn. Set scope, paths and acceptance. Split concurrent edits. Require independent review when requested. Name one supported strength.

```sh
azami --json task create '[ROLE OR MEMBER ID]' --summary 'Review without edits. Cite defects and evidence, or report none.'
```

Omit the recipient with one other seated Member. Name yourself explicitly.
Keep `result.task_id` and `result.command_id`. Put work in `--summary` and
allowed edits in `--touching`. Leave stdin empty.

## Receive Reports

End your turn when waiting for automatic Reports. Elsewhere or in scripts, run
`azami --json task wait -p`. Reread or check uncertain delivery with `azami task read TASK`.

Sent Messages: `azami message list --json`. Use `azami team show`
for current Task delivery and JSON for Receipts. Inspect before resending.

Use short lookups after success. If uncertain, keep original IDs: `azami message write --team TEAM -c COMMAND </dev/null`. In PowerShell, use @() | azami ... . Omit the destination.

- `azami message read --json` returns `result.messages` with `body`, `message_id` and sender IDs. Follow `next_commands` if a short ID fails.
- Same-Team reply: `azami message write member id='[FULL SENDER ID]'`.
- Reply to another coordinator: `azami message write '[SOURCE TEAM ID]' --team '[YOUR TEAM ID]'` (JSON `source_team_id`).

## Restore seats

A user's normal prompt outside Azami can move the seat to a verified
foreground Claude Code continuation. Check with `azami member show`.

Once the old conversation ends, find its replacement on the same Node with
`azami pane list` and run `azami member move MEMBER PANE`. For your lost coordinator
seat, run `azami member move MEMBER --team TEAM-ID` in the new window.

On macOS or Linux, use `azami member move MEMBER --fresh` for Claude Code started with `azami agent create claude`. The human must exit Claude Code with no open Tasks or unresolved input.

## Accept evidence

Check files, tests, failures and skips. `azami task read TASK` shows the latest Report. `--history` lists Reports by page.

```sh
azami task close TASK
```

For close or cancel, use the Task name or a unique eight-digit reference. Add `--team` when several seats match. Omit TASK for close when exactly one open Task has a current Result. On retry, keep the original IDs.

Match the requested language. Find cancellations with `task list --all`. Count distinct `task_id` values. Change services only with authorization.
