---
name: azami-coordinator
description: >-
  Start a Team when asked, then coordinate from its verified seat. Define bounded Tasks, review evidence and manage authorized membership. Select explicitly for coordination.
disable-model-invocation: true
---

# Coordinate an Azami Team

When asked, create the Team from a ready, unseated agent pane on a machine with an enrolled Worker: `azami team create '[TEAM NAME]' --formation '[FORMATION FILE]' --seat '[COORDINATOR ROLE]=[MEMBER ID]@[THIS PANE LABEL]'`. Seat the Formation's coordinator in this pane; use its unique label and repeat `--seat` for more seats. Use 1–63 lowercase ASCII letters or digits with single hyphens between groups, unique among the Operator's active Teams. Enrollment supplies access.
Use `--operator` only for authorized administration. Never seek or share credentials.

For existing work, use `azami member show` and check the Team definition for coordinator authority. Ask to be seated if needed. Use `--team` or the intended pane to resolve ambiguity. Keep seated authority for same-Formation follow-ons.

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

Wait defaults to Results. `--progress` includes questions and blockers. Use the matched Report text in `result.body`. If `result.body_read_command` is present, follow it to read that Report. Continue with `--after '[NEXT CURSOR]'` from `result.next_cursor`, keeping the Tasks, Team and `--progress`. Stop on accepted or canceled Tasks. Resolve blockers and verify completion.

Before resending, inspect Team state, reports and Delivery evidence. Follow recovery using the original identity and input. Avoid duplicate writes. Reports do not prove receipt.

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
