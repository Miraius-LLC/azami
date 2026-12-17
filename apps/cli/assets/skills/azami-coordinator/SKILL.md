---
name: azami-coordinator
description: >-
  Start a Team when asked, then coordinate from its verified seat. Define bounded Tasks, review evidence and manage authorized membership. Select explicitly for coordination.
disable-model-invocation: true
---

# Coordinate an Azami Team

Start when asked from an unseated pane with an enrolled Worker: `azami team create '[TEAM NAME]' --formation '[FILE]' --seat '[ROLE]=[MEMBER]@[THIS PANE LABEL]'`. Repeat `--seat` as needed. Use 1–63 lowercase ASCII letters or digits with single hyphens between groups. Names are unique per Operator among active Teams.
Reserve `--operator` for authorized administration. Never seek or share credentials.

Use Azami Messages and Tasks. Never send pane input.

Verify your seat with `azami member show` and the Formation. Disambiguate with `--team` or the intended pane.

Never use `/clear` in seated Codex panes. Herdr may report the old thread until the next turn, hiding deliveries. A foreground Claude Code fork opens a new session. Claude's `/clear` can change the session ID in place.

## Define bounded work

Read `azami team show` and `azami task list`. Use immutable Team IDs for rename and close. Set scope, paths and acceptance. Split concurrent edits. Require independent review when asked. Name one specific, supported strength.

```sh
azami --json task create --team '[TEAM ID]' --member '[MEMBER ID]' --summary 'Review without edits.' --acceptance 'Cite defects and evidence, or report none.'
```

Keep `result.task_id` and `result.command_id`. Put the request in `--summary`, leave stdin empty and use `--touching` for allowed edits.

## Watch and read

```sh
azami --json task wait -p
```

Review Results and close accepted Tasks. Use `--team` when ambiguous. Follow
`result.body_read_command`. New seat bindings replay Reports. After restarting Codex, replay with `--after=0`.

Before retrying, verify the original Receipt in `azami team show`. Ask the owning Operator if uncertain. A Report cannot substitute for a Receipt.

Inspect uncertain Message writes with original IDs: `azami message write --team '[TEAM ID]' --command-id '[COMMAND ID]' </dev/null`. Omit the destination.

- `azami message read` shows the latest received Message. Reopening a `--history` page repeats it. Get full IDs by adding `--json` to the notice command or scoped history. Record work in Task Results.
- Same-Team Member reply: `azami message write member '[FULL SENDER ID]' --team '[YOUR TEAM ID]'`.
- Other-Team coordinator reply: `azami message write '[SOURCE TEAM ID]' --team '[YOUR TEAM ID]'` (JSON `source_team_id`).
- Announce to your Operator's other active coordinators with `azami message write --all --team '[YOUR TEAM ID]'`. Pipe the text and include a reply destination if needed.

## Restore seats

Verified foreground Claude Code continuations move seats on qualifying,
unmarked prompts. Verify with `azami member show --team TEAM-ID`.

For manual recovery, run `azami member rebind MEMBER [TARGET]`. Omit TARGET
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

Use installed help for authorized member add/delete/move. Use exact IDs, `--team`, and the requested language. For missing work, check task list, member show and team show. Find cancellations with `task list --all`. Change services only with authorization. Reload with `azami skills show coordinator`.
