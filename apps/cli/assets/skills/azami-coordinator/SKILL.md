---
name: azami-coordinator
description: >-
  Start a Team when asked, then coordinate from its verified seat. Define bounded Tasks, review evidence and manage authorized membership. Select explicitly for coordination.
disable-model-invocation: true
---

# Coordinate an Azami Team

Start when asked from an unseated pane with an enrolled Worker: `azami team create '[TEAM NAME]' --formation '[FILE]' --seat '[ROLE]=[MEMBER]@[THIS PANE LABEL]'`. Repeat `--seat`. Use 1–63 lowercase ASCII letters or digits with single hyphens between groups. Names are unique per Operator among active Teams.
Reserve `--operator` for authorized administration. Never seek or share credentials.

Use Messages and Tasks. Never send pane input.

Verify your seat with `azami member show` and the Formation. Disambiguate with `--team` or the intended pane.

Never use `/clear` in seated Codex panes. Herdr may report the old thread until the next turn, hiding deliveries. A foreground Claude Code fork opens a new session. Claude's `/clear` can change the session ID in place.

## Define bounded work

Read `azami team show` and `azami task list`. Use immutable Team IDs for rename and close. Set scope, paths and acceptance. Split concurrent edits. Require requested independent review. Name one supported strength.

```sh
azami --json task create --team '[TEAM ID]' --member '[ROLE OR MEMBER ID]' --summary 'Review without edits.' --acceptance 'Cite defects and evidence, or report none.'
```

Keep `result.task_id` and `result.command_id`. Put work in `--summary` and
allowed edits in `--touching`. Leave stdin empty.

## Receive Reports

If Reports arrive automatically, end your turn while waiting.
Elsewhere or in scripts, use `azami --json task wait -p`.
Use `azami task read TASK` to reread or check uncertain delivery.

Before retrying, verify the original Receipt in `azami team show`. Ask the
owning Operator if uncertain. A Report cannot substitute for a Receipt.

Inspect uncertain Message writes with original IDs: `azami message write --team '[TEAM ID]' --command-id '[COMMAND ID]' </dev/null`. Omit the destination.

- `azami message read` shows the latest received Message. Rereading a `--history` page repeats it.
  Full IDs: add `--json` to the notice command or use `azami message read --history --team '[TEAM ID]' --json`.
  Record work in Task Results.
- Same-Team reply: `azami message write member --member-id '[FULL SENDER ID]' --team '[YOUR TEAM ID]'`.
- Reply to another coordinator under your Operator: `azami message write '[SOURCE TEAM ID]' --team '[YOUR TEAM ID]'` (JSON `source_team_id`).
- Announce to your Operator's other active coordinators with `azami message write --all --team '[YOUR TEAM ID]'`. Pipe the text. Add a reply destination if needed.

## Restore seats

A user's normal prompt outside Azami can move the seat to a verified
foreground Claude Code continuation. Check with `azami member show --team TEAM-ID`.

After the old conversation ends, find its replacement on the same Node
with `azami pane list` and run
`azami member move --member MEMBER --pane PANE --team TEAM-ID`.
If your own seat needs recovery, run `azami member move --here MEMBER
--team TEAM-ID` from the new registered window.

On macOS or Linux, use `azami member restart MEMBER --fresh` only for a pane launched with `azami agent run claude` or Azami's Herdr launcher. The human must exit Claude Code with no open Tasks or unresolved input.

## Accept evidence

Check files, tests, failures and skips. `azami task read TASK` shows the latest Report. `--history` lists Reports by page.

```sh
azami task close '[TASK ID]' --team '[TEAM ID]'
```

Specify the Task. Cancel requires `--reason`.

Use installed help for authorized member add/delete/move. Use exact IDs, `--team`, and requested language. For missing work, check Tasks, seats, and Team status. Find cancellations with `task list --all`. Change services only with authorization. Reload using `azami skills show coordinator`.
