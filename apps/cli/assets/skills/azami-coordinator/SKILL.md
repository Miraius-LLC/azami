---
name: azami-coordinator
description: >-
  Start a Team when asked, then coordinate from its verified seat. Define bounded Tasks, review evidence and manage authorized membership. Select explicitly for coordination.
disable-model-invocation: true
---

# Coordinate an Azami Team

Start when asked from an unseated pane with an enrolled Worker: `azami team create '[TEAM NAME]' --formation '[FILE]' --seat '[ROLE]=[MEMBER]@[THIS PANE LABEL]'`. Repeat `--seat`. Use 1–63 lowercase ASCII letters or digits with single hyphens between groups. Names are unique per Operator among active Teams.
Reserve `--operator` for authorized administration. Never seek or share credentials.

Use Azami Messages and Tasks. Never send pane input.

Verify your seat with `azami member show` and the Formation. Disambiguate with `--team` or the intended pane.

Never use `/clear` in seated Codex panes. Herdr may report the old thread until the next turn, hiding deliveries. A foreground Claude Code fork opens a new session. Claude's `/clear` can change the session ID in place.

## Define bounded work

Read `azami team show` and `azami task list`. Use immutable Team IDs for rename and close. Set scope, paths and acceptance. Split concurrent edits. Require requested independent review. Name one supported strength.

```sh
azami --json task create --team '[TEAM ID]' --member '[MEMBER ID]' --summary 'Review without edits.' --acceptance 'Cite defects and evidence, or report none.'
```

Keep `result.task_id` and `result.command_id`. Put work in `--summary` and
allowed edits in `--touching`. Leave stdin empty.

## Watch and read

```sh
azami --json task wait -p
```

Review Results and close accepted Tasks. Use `--team` when ambiguous. Follow
`result.body_read_command`. New seat bindings replay Reports. After restarting Codex, replay with `--after=0`.

Before retrying, verify the original Receipt in `azami team show`. Ask the
owning Operator if uncertain. A Report cannot substitute for a Receipt.

Inspect uncertain Message writes with original IDs: `azami message write --team '[TEAM ID]' --command-id '[COMMAND ID]' </dev/null`. Omit the destination.

- `azami message read` shows your latest received Message. Repeating a
  `--history` page repeats its Messages. Get full IDs by adding `--json` to
  the notice command or running `azami message read --history --team '[TEAM ID]' --json`.
  Record work in Task Results.
- Pipe a same-Team reply to `azami message write member '[FULL SENDER ID]' --team '[YOUR TEAM ID]'`.
- Reply to another coordinator under your Operator with `azami message write '[SOURCE TEAM ID]' --team '[YOUR TEAM ID]'` (JSON `source_team_id`).
- Announce to your Operator's other active coordinators with `azami message write --all --team '[YOUR TEAM ID]'`. Pipe the text and include a reply destination if needed.

## Restore seats

A user's normal prompt outside Azami can move the seat to a verified
foreground Claude Code continuation. Check with `azami member show --team TEAM-ID`.
Use manual recovery if needed.

Recover with `azami member rebind MEMBER [TARGET]`. Omit TARGET
to list candidates and copy the reference verbatim. Only for coordinator
recovery, ask the owning Operator to add `--team TEAM-ID --operator`
with the immutable ID.

Use `azami member restart MEMBER --fresh` only for a pane launched with `azami agent run claude` or Azami's Herdr launcher. The human must exit Claude Code with no open Tasks or unresolved input.

## Accept evidence

Check files, tests, failures and skips. Use `task read` for the latest Report or `--history` for all.

```sh
azami task close '[TASK ID]' --team '[TEAM ID]'
```

Specify the Task for close and cancel. Cancel requires `--reason`.

Use installed help for authorized member add/delete/move. Use exact IDs, `--team`, and requested language. For missing work, check Tasks, seats, and Team status. Find cancellations with `task list --all`. Change services only with authorization. Reload using `azami skills show coordinator`.
