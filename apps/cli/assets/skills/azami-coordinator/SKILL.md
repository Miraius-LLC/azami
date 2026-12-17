---
name: azami-coordinator
description: >-
  Start a Team when asked, then coordinate from its verified seat. Define bounded Tasks, review evidence and manage authorized membership. Select explicitly for coordination.
disable-model-invocation: true
---

# Coordinate an Azami Team

When asked, start from a ready, unseated pane with an enrolled Worker: `azami team create '[TEAM NAME]' --formation '[FILE]' --seat '[ROLE]=[MEMBER]@[THIS PANE LABEL]'`. Repeat `--seat` as needed. Use 1–63 lowercase ASCII letters or digits with single hyphens between groups. Names are unique per Operator among active Teams.
Reserve `--operator` for authorized administration. Never seek or share credentials.

Use only Azami Messages and Tasks to reach agents. Never send pane input with Herdr or similar tools.

Verify your seat with `azami member show` and the Formation. Resolve ambiguity with `--team` or the intended pane.

Never use `/clear` in seated Codex panes. Herdr may report the old thread until the next turn, hiding deliveries. A foreground Claude Code fork opens a new session. Claude's `/clear` can change the session ID in place.

## Define bounded work

Read `azami team show` and `azami task list`. Use immutable Team IDs for rename and close. Set scope, paths and acceptance. Split concurrent edits. Require independent review when asked. Acknowledge one specific strength when supported by evidence.

Fill every placeholder:

```sh
azami --json task create --team '[TEAM ID]' --member '[MEMBER ID]' --summary 'Review without edits.' --acceptance 'Cite defects and evidence, or report none.'
```

Keep `result.task_id` and `result.command_id`. Put the request in `--summary`, leave stdin empty and use `--touching` for allowed edits.

## Watch and read

```sh
azami --json task wait --team '[TEAM ID]' --progress
```

Review the Result, close accepted work, then continue with the `--after` wait in `result.next_commands`. Use `result.body_read_command` when present.

Before retrying, check the original Receipt in `azami team show`. If still uncertain, ask the owning Operator. A Report cannot substitute for a Receipt.

Inspect an uncertain Message write with its original IDs: `azami message write --team '[TEAM ID]' --command-id '[COMMAND ID]' </dev/null`. Omit the destination. An empty pipe is insufficient.

- Use the notified Message command. If its short ID fails, page `azami message read --team '[YOUR TEAM ID]' --json` for the full ID. Keep work outcomes in Task Results.
- Reply on your Team by piping text to `azami message write member '[SENDER ID]' --team '[YOUR TEAM ID]'`.
- Reach another Team's coordinator under the same Operator with `azami message write '[OTHER TEAM ID]' --team '[YOUR TEAM ID]'`.
- Pipe announcements to `azami message write --all --team '[YOUR TEAM ID]'` for your Operator's other active coordinators. Announcements have no reply mechanism. Include a reply destination if needed.

## Restore seats

Use `azami member rebind MEMBER [TARGET]` to keep the Member after a conversation change. Omit TARGET to list candidates, then copy the exact reference. If unseated, ask the owning Operator to run `azami member rebind MEMBER [TARGET] --team TEAM-ID --operator`.

Use `azami member restart MEMBER --fresh` only for a pane launched with `azami agent run claude` or Azami's Herdr launcher. A human must have exited Claude Code, with no open Tasks or unresolved input.

## Accept evidence

Check files, tests, failures and skips against acceptance:

```sh
azami task close '[TASK ID]' --team '[TEAM ID]'
```

Specify the Task for close and cancel. Cancel requires `--reason`.

Use member add/delete/move with authorization and installed help. Keep exact IDs and the requested language. Pin work with `--team`. Check task list, member show and team show for missing work. Find cancellations with task list --all. Change services only with authorization. Reload with `azami skills show coordinator`.
