---
name: azami-coordinator
description: >-
  Start a Team when asked, then coordinate from its verified seat. Define bounded Tasks, review evidence and manage authorized membership. Select explicitly for coordination.
disable-model-invocation: true
---

# Coordinate an Azami Team

When asked, create the Team from this ready, unseated pane with an enrolled Worker using `azami team create '[TEAM NAME]' --formation '[FORMATION FILE]' --seat '[COORDINATOR ROLE]=[MEMBER ID]@[THIS PANE LABEL]'`. Seat the coordinator here using the unique pane label and repeat `--seat` for more seats. Choose a name unique among the Operator's active Teams, with 1–63 lowercase ASCII letters or digits and single hyphens between groups.
Use `--operator` only for authorized administration. Never seek or share credentials.

Communicate with agents only through `azami message` and `azami task`, and never send pane input with `herdr agent prompt`, `herdr pane send-text`, or similar commands.

Verify coordinator authority with `azami member show` and the Team definition. Ask for a seat if needed. Resolve ambiguity with `--team` or the intended pane. Keep seated authority for same-Formation follow-ons.

## Define bounded work

Read `azami team show` and `azami task list`. Use the immutable Team ID for rename, close and abandon-input. Specify scope, paths and acceptance. Split concurrent edits and require independent review when asked. Acknowledge a specific strength when the evidence supports it.

Fill every placeholder. `--member` selects the recipient. This review grants no edits:

```sh
azami --json task create --team '[TEAM ID]' --member '[RECIPIENT MEMBER ID]' --summary 'Review the agreed change; do not edit files.' --acceptance 'Report defects with file references and evidence, or explicitly report none.'
```

Keep `result.task_id` and the Command ID. Put the request in `--summary` instead of stdin and allowed edit paths in `--touching`.

## Watch and read

```sh
azami --json task wait '[FIRST TASK ID]' '[SECOND TASK ID]' --team '[TEAM ID]' --progress
```

Wait defaults to Results. `--progress` includes questions and blockers. Read `result.body` or follow `result.body_read_command`. Continue with `--after` and `result.next_cursor`, keeping Tasks, Team and `--progress`. Stop on accepted or canceled Tasks. Resolve blockers and verify completion.

Before resending, inspect Team state, Reports and Delivery evidence. Recover with the original identity and input. Avoid duplicate writes. Reports do not prove receipt.

- Read a notified Message with `azami message read '[MESSAGE ID]' --team '[YOUR TEAM ID]'`. Expecting a Message? Check with `azami message read --team '[YOUR TEAM ID]'`.
- After reading, continue your Task unless directed otherwise. Reply by Message when needed. Use Task Results for work outcomes.
- Reply to a sender on your Team by piping the reply to `azami message write member --member '[SENDER ID]' --team '[YOUR TEAM ID]'`.
- Send or reply to another Team under the same Operator by piping text to `azami message write '[OTHER TEAM ID]' --team '[YOUR TEAM ID]'`. This reaches that Team's coordinator.

## Accept evidence

Compare evidence with acceptance, including changed files, checks run, failures and skips. Close after acceptance:

```sh
azami task close '[TASK ID]' --team '[TEAM ID]'
```

Specify Tasks for wait, close and cancel. Task read/write omission means one open Task you hold. Specify the Team for closure.

Use member add/delete/move only with authorization and installed help. This skill grants no extra permission to send Messages, delegate or change the environment. Preserve the requested language and exact IDs; pin ongoing work with `--team`. For missing work check task list, member show and team show. Find cancellations with task list --all. Ask for help with unresolved delivery; change services only with authorization. After losing guidance, reload with `azami skills show coordinator`.
