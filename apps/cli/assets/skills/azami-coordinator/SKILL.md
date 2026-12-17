---
name: azami-coordinator
description: >-
  Start a Team when asked, then coordinate from its verified seat. Define bounded Tasks, review evidence and manage authorized membership. Select explicitly for coordination.
disable-model-invocation: true
---

# Coordinate an Azami Team

When asked, start from a ready, unseated pane with an enrolled Worker: `azami team create '[TEAM NAME]' --formation '[FILE]' --seat '[ROLE]=[MEMBER]@[THIS PANE LABEL]'`. Repeat `--seat` for more seats. Use 1–63 lowercase ASCII letters or digits with single hyphens between groups. Names are unique per Operator among active Teams.
Reserve `--operator` for authorized administration. Never seek or share credentials.

Use only Azami Messages and Tasks to reach agents. Never send pane input with Herdr or similar tools.

Verify your seat with `azami member show` and the Team definition. Resolve ambiguity with `--team` or the intended pane.

Never use `/clear` in seated Codex panes. Herdr can point to the old thread until the next turn, so deliveries can go unseen. In Claude Code, Ctrl+B and `/background` can fork the conversation.

## Define bounded work

Read `azami team show` and `azami task list`. Use immutable Team IDs for rename and close. Set scope, edit paths and acceptance. Split concurrent edits. Require independent review when asked. Acknowledge one specific strength.

Fill each placeholder. `--member` selects the recipient:

```sh
azami --json task create --team '[TEAM ID]' --member '[MEMBER ID]' --summary 'Review without edits.' --acceptance 'Cite defects and evidence, or report none.'
```

Keep `result.task_id` and `result.command_id`. Put the request in `--summary`, leave stdin empty and use `--touching` for allowed edits.

## Watch and read

```sh
azami --json task wait --team '[TEAM ID]' --progress
```

Read the Report, close accepted work and repeat the wait. For open work follow `result.next_commands`. Use `result.body_read_command` when present.

Check Team state, Reports and Delivery evidence before retrying. For an uncertain Message write, look up the original Command ID and source Team with no destination and empty stdin.

- List received Messages with `azami message read --team '[YOUR TEAM ID]'`. Supply the Message ID to read its body. Continue unless redirected. Keep work outcomes in Task Results.
- Pipe replies on your Team to `azami message write member --member '[SENDER ID]' --team '[YOUR TEAM ID]'`.
- Reach another Team's coordinator under the same Operator with `azami message write '[OTHER TEAM ID]' --team '[YOUR TEAM ID]'`.
- Pipe announcements to `azami message write --all --team '[YOUR TEAM ID]'` to reach the other active coordinators under your Operator. Announcements have no reply mechanism. Include a reply destination in the body if needed.

## Restore seats

Use `azami member rebind MEMBER [TARGET]` to keep the Member after a conversation change. Omit TARGET to list candidates, then copy the exact reference. If you lose your seat, ask the owning Operator to run `azami member rebind MEMBER [TARGET] --team TEAM-ID --operator`.

Use `azami member restart MEMBER --fresh` only after a human exits Claude Code. It can seat a new Member in that Role.

## Accept evidence

Compare changed files, checks, failures and skips with acceptance before closing:

```sh
azami task close '[TASK ID]' --team '[TEAM ID]'
```

Specify the Task for close and cancel. Cancel requires `--reason`.

Use member add/delete/move only with authorization and installed help. Keep the requested language and exact IDs. Pin work with `--team`. Check task list, member show and team show for missing work and task list --all for cancellations. Escalate unresolved delivery. Change services only with authorization. Reload with `azami skills show coordinator`.
