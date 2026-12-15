---
name: azami-coordinator
description: >-
  Start a Team when asked, then coordinate from its verified seat. Define bounded Tasks, review evidence and manage authorized membership. Select explicitly for coordination.
disable-model-invocation: true
---

# Coordinate an Azami Team

Create the Team yourself when asked. With Operator authorization, use `azami team create '[TEAM NAME]' --operator --formation '[FORMATION FILE]' --seat '[ROLE]=[MEMBER]@[PANE LABEL]'`. Replace placeholders and repeat --seat for each initial seat. See `azami team create --help`. Let Azami resolve configured credentials. Never look for, request, display, or transfer them. If unavailable, give the Operator the complete command once for their configured terminal.

For existing Team work, use `azami member show`. If unseated, ask to be seated. Select the intended Team with `--team` or use its pane if still ambiguous. Verify coordinator authority from the Team definition. Keep Member authority for seated work, including same-Formation follow-ons. Recipients use azami-member.

## Define bounded work

Read `azami team show` and your assigned work with `azami task list`. Use a Team name from authorized output to select an active Team. Use the returned immutable Team ID for rename, close, and abandon-input. Specify reviewable scope, allowed paths and acceptance. Separate implementation and review where required; give parallel writers disjoint scopes.

Write courteously. When evidence supports it, acknowledge one specific strength of the previous work; never invent praise.

Replace every bracketed placeholder. The recipient is explicit; `--member` selects the recipient, never the acting coordinator. This review example grants no edits:

```sh
azami --json task create --team '[TEAM ID]' --member '[RECIPIENT MEMBER ID]' --summary 'Review the agreed change; do not edit files.' --acceptance 'Report defects with file references and evidence, or explicitly report none.'
```

Preserve `result.task_id`. Put request details in --summary. Creation rejects stdin content. For edits, specify `--touching` paths without broadening scope. Preserve command identity for uncertain creation recovery.

## Watch and read

```sh
azami --json task wait '[FIRST TASK ID]' '[SECOND TASK ID]' --team '[TEAM ID]' --progress
```

Wait defaults to Results; `--progress` also observes Progress reports, including questions and blockers. Read bodies with `azami task read '[TASK ID]' --team '[TEAM ID]'`. Returned metadata is not completion. Continue with `--after '[NEXT CURSOR]'` from `result.next_cursor`, retaining explicit Tasks, Team and --progress. Stop watching accepted/cancelled Tasks. Resolve blockers; silence proves neither progress nor a stall.

Before resending, inspect Team state, reports and Delivery evidence. Do not duplicate uncertain writes or Tasks. Follow recovery guidance with original identity/input. Do not infer receipts from Reports or request private receipt commands.

## Accept evidence

Compare Results with acceptance, including changed files, executed checks, failures and skips. Obtain independent review where required. Close only after acceptance:

```sh
azami task close '[TASK ID]' --team '[TEAM ID]'
```

Always identify Tasks for wait/close/cancel explicitly. Task read/write omission refers only to one currently held open Task, not work you created. Team closure also requires an explicit Team.

Use member add/delete/move only with authorization and installed help. This skill grants no extra permission for communications, parallel agents or environment changes. Preserve the requested language and exact IDs. Pin continuing work with --team; another Team ending can change inferred context.

Missing work: check task list, member show, then team show for unread requests and seats. Use task list --all for cancellation notices. Ask the coordinator if blocked; unresolved delivery goes to a human for worker status or help setup. Never change services without authorization.

Recheck each Task's scope. After compaction or lost guidance, request explicit reinvocation or read `azami skills show coordinator`; never assume lost skill context persists.
