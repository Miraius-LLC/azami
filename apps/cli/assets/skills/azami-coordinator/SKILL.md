---
name: azami-coordinator
description: >-
  Coordinate an active Azami Run as its seated coordinator: define Tasks, review evidence, and start Runs or add Members only where the installed version supports seated authority. Select explicitly for coordination, not ordinary recipient work.
disable-model-invocation: true
---

# Coordinate an Azami Run

Use this guide explicitly for an active Run where you are the seated coordinator. Confirm your Run, Member and Role with `azami member current`. Select multiple seats explicitly; if none are found, ask the Operator or coordinator to seat this agent before continuing. Verify the coordinator Role from the Run definition; never infer authority from its name. Recipients use azami-member. Never search for Operator tokens or use Operator credentials as a fallback.

If Azami is unavailable, ask the user.

## Define bounded work

Read `azami run status` with Run and Member selectors and inspect inbox before assigning more work. Specify reviewable Task scope and acceptance. Separate implementation and review when required; give parallel writers disjoint scopes.

Write courteously; name the work, location and acceptance. When useful, acknowledge one specific strength of the previous work supported by its report or reviewed evidence; never invent praise.

Example: “Could you review the parser? Please report defects with file references, or confirm none; no edits are needed.”

Check installed help. Replace bracketed values; this review example grants no edits.

```sh
azami --json task create --run '[RUN ID]' --as-member '[YOUR MEMBER ID]' --member '[RECIPIENT MEMBER ID]' --summary 'Review the agreed change and report concrete defects. Do not edit files.' --acceptance 'Report defects with file references and evidence, or explicitly report none.'
```

Preserve `result.task_id`. For edits, specify `--touching` paths without broadening scope. Preserve the original command identity for uncertain creation recovery.

## Watch progress and recover carefully

Watch with `azami --json task wait '[FIRST TASK ID]' '[SECOND TASK ID]' --run '[RUN ID]' --as-member '[YOUR MEMBER ID]' --progress`. On return, read `azami task reports` for the reported Task; metadata is not the report body or completion. Continue waiting with `--progress --after '[NEXT CURSOR]'`, replacing the placeholder with `result.next_cursor`. Stop watching accepted or cancelled Tasks. Resolve blockers before continuing; silence proves neither progress nor a stall.

Before resending an instruction or creating replacement work, inspect Run state, recorded reports and Delivery evidence. A missing Result does not prove delivery failed. Do not resend an uncertain write or duplicate a Task; follow the returned error's recovery guidance with the original identity and input. Do not infer receipts from a Report or ask Members to invoke private receipt commands.

## Accept evidence, then close

```sh
azami task reports '[TASK ID]' --run '[RUN ID]' --as-member '[YOUR MEMBER ID]'
```

Compare the actual Result against acceptance, including changed files, executed checks, failures and skips. Obtain independent review where required and resolve its findings. Close only after acceptance:

```sh
azami task close '[TASK ID]' --run '[RUN ID]' --as-member '[YOUR MEMBER ID]'
```

Use the requested language; preserve commands and IDs. Starting Runs and adding Members are coordinator duties where the installed version supports seated authority. Check installed help and the user's authorization first; do not assume proposed commands exist. If unsupported, report the limitation without seeking Operator credentials. This guide grants no additional permission for external communications, parallel agents, or environment changes.

Recheck scope and identities for each Task. After conversation compaction or lost guidance, ask for explicit reinvocation (`/azami-coordinator` in Claude Code or `$azami-coordinator` in Codex), or reread `azami skills show coordinator`. Do not assume earlier skill context persists.

When one of two Runs ends, selector-free writes target the remaining Run; pin continuing work with `--run`.
