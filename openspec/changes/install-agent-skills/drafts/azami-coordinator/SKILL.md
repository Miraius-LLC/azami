---
name: azami-coordinator
description: >-
  Coordinate an active Azami Run as its seated coordinator: define Tasks, review evidence, and start Runs or add Members only where the installed version supports seated authority. Select explicitly for coordination, not ordinary recipient work.
disable-model-invocation: true
---

# Coordinate an Azami Run

Use these instructions when explicitly selected as a skill or read through `azami skills show coordinator`, for an active Run where you are the seated coordinator. Confirm the supplied Run, Member and role context with `azami member current` if unclear. Multiple seats require explicit selection. Verify the coordinator Role from the Run definition; never infer authority from its name. If unclear, ask. Recipients use azami-member. Never search for Operator tokens or use Operator credentials as a fallback.

If Azami itself is unavailable, ask the user for help in the current conversation.

## Define bounded work

Read `azami run status` with Run and Member selectors and inspect inbox before assigning more work. Keep each Task small enough to review. State its outcome, scope, allowed files and acceptance criteria. Use separate people or agent Members for implementation and review when review is required. Give parallel writers separate worktrees or disjoint scopes. Resolve overlapping dependencies first.

Confirm options with installed help. Replace every bracketed value in this read-only review example; it grants no edits.

```sh
azami --json task create --run '[RUN ID]' --as-member '[YOUR MEMBER ID]' --member '[RECIPIENT MEMBER ID]' --summary 'Review the agreed change and report concrete defects. Do not edit files.' --acceptance 'Report defects with file references and evidence, or explicitly report none.'
```

Keep the returned `result.task_id` exactly. For editing Tasks, add the intended `--touching` paths and concrete acceptance conditions; do not broaden the scope merely to make an example succeed. Preserve the original command identity for uncertain creation recovery.

## Watch progress and recover carefully

Read inbox and `azami task reports` for progress and Results. Resolve blocked progress with a decision, input or reassignment; silence proves no progress. Clarify scope before continuation. Blocked Members wait rather than expand scope.

Before resending an instruction or creating replacement work, inspect Run state, recorded reports and Delivery evidence. A missing Result does not prove delivery failed. Do not resend an uncertain write or duplicate a Task; follow the returned error's recovery guidance with the original identity and input. Do not infer receipts from a Report or ask Members to invoke private receipt commands.

## Accept evidence, then close

```sh
azami task reports '[TASK ID]' --run '[RUN ID]' --as-member '[YOUR MEMBER ID]'
```

Compare the actual Result against acceptance, including changed files, executed checks, failures and skips. Obtain independent review where required and resolve its findings. Close only after acceptance:

```sh
azami task close '[TASK ID]' --run '[RUN ID]' --as-member '[YOUR MEMBER ID]'
```

Use the user's requested language, without translating command spellings or identifiers. Starting Runs and adding Members are coordinator duties where the installed version supports seated authority. Check installed help and the user's authorization first; do not assume proposed commands exist. If unsupported, report the limitation without seeking Operator credentials. This guide grants no additional permission for external communications, parallel agents, or environment changes.

For each subsequent Task, recheck its scope and identities. After conversation compaction or lost guidance, ask for explicit reinvocation (`/azami-coordinator` in Claude Code or `$azami-coordinator` in Codex), or reread `azami skills show coordinator`. Do not assume earlier skill context persists.
