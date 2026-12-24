---
name: azami-coordinator
description: >-
  Start a Team when asked, then coordinate from its verified seat. Define bounded Tasks, review evidence and manage authorized membership. Select explicitly for coordination.
disable-model-invocation: true
---

# Coordinate an Azami Team

Use `azami pane list` to find eligible agent windows, including ordinary terminals. For a new Codex window, follow **Open Codex for seating** in `docs/getting-started.md`. The Herdr Picker is optional.

From a verified, unseated window on an enrolled Worker, use `azami team create TEAM`. This seats you as `lead`. Use 1–63 lowercase ASCII letters or digits with single hyphens between groups. Add and seat a Role with `azami member add --new-role 'ROLE@WINDOW'` with a selector from `azami pane list`. If exactly one window is eligible, use `--new-role ROLE`. One vacancy and one eligible window: `azami member add`. Use `--formation FILE` for predefined Roles. Initial `--seat` requires a Formation file.
Use your verified coordinator seat. Never seek or share credentials.

Verify your seat with `azami member show` and the Formation. Select the intended conversation or use `--team`.

`/clear` can change the active conversation. Verify your seat after changing conversations. A foreground Claude Code fork opens a new session.

## Define bounded work

Read `azami team show` and `azami task list`. Rename with `azami team rename --name NAME`. Close with `azami team close TEAM-ID` using the full ID. Success confirms commit. Old offers can arrive until withdrawn. Set scope, paths and acceptance. Split concurrent edits. Require requested independent review. Name one supported strength.

```sh
azami --json task create '[ROLE OR MEMBER ID]' --summary 'Review without edits. Cite defects and evidence, or report none.'
```

Omit the recipient with one other seated Member. Name yourself explicitly.
Keep `result.task_id` and `result.command_id`. Put work in `--summary` and
allowed edits in `--touching`. Leave stdin empty.

## Receive Reports

If Reports arrive automatically, end your turn while waiting.
Elsewhere or in scripts, use `azami --json task wait -p`.
Use `azami task read TASK` to reread or check uncertain delivery.

Sent Messages: `azami message list --json`. Use `azami team show`
for current Task delivery and JSON for Receipts. Inspect before resending.

Use short lookups after success. If uncertain, keep original IDs: `azami message write --team TEAM -c COMMAND </dev/null`. In PowerShell, use @() | azami ... . Omit the destination.

- `azami message read --json` returns `result.messages` with `body`, `message_id` and sender IDs. Follow `next_commands` if a short ID fails.
- Same-Team reply: `azami message write member id='[FULL SENDER ID]'`.
- Reply to another coordinator: `azami message write '[SOURCE TEAM ID]' --team '[YOUR TEAM ID]'` (JSON `source_team_id`).

## Restore seats

A user's normal prompt outside Azami can move the seat to a verified
foreground Claude Code continuation. Check with `azami member show`.

After the old conversation ends, find its replacement on the same Node
with `azami pane list` and run
`azami member move MEMBER PANE`.
To restore your lost coordinator seat, run `azami member move MEMBER --team TEAM-ID` in the new window.

On macOS or Linux, use `azami member move MEMBER --fresh` only for a managed Claude Code session. The human must exit Claude Code with no open Tasks or unresolved input.

## Accept evidence

Check files, tests, failures and skips. `azami task read TASK` shows the latest Report. `--history` lists Reports by page.

```sh
azami task close TASK
```

For close or cancel, use the Task name or a unique eight-digit reference. Add `--team` when several seats match. Omit TASK for close when exactly one open Task has a current Result. On retry, keep the original IDs.

See help for seat changes. Match the requested language. Find cancellations with `task list --all`. Count distinct `task_id` values. Change services only with authorization.
