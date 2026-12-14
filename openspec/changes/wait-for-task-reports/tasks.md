# Tasks

## 1. Define the command and first-match output

- [ ] 1.1 Add task wait with explicit targets, --run/--as-member and
  positive --timeout seconds defaulting to 300. Verify missing arguments,
  overflow and duplicate targets; document the command and cancellation
  limitation without implicit actor selection.
- [ ] 1.2 Return the matched Task, reporting Member and Report IDs,
  plus remaining IDs as unconfirmed. Test one JSON object, localized text,
  expired bodies and no body/poll output; document task reports for bodies.

## 2. Compose fair, bounded, authorized reads

- [ ] 2.1 Use existing Report reads and opaque page tokens; return at the
  first Result without waiting for other targets or pages. Test existing
  and later-page Results, progress exclusion, fair access when another
  target has a large history, and typed read/auth failures. Document that
  remaining IDs are unconfirmed, not a complete status inventory.
- [ ] 2.2 Pin origin, Run, Member, pane and session through existing
  preparation and renewal. Test replacement and rejected credentials stop
  without Operator fallback, and no close, cancel or other mutation occurs.
- [ ] 2.3 Bound preparation, reads, retries and spaced unsuccessful polls
  by one monotonic deadline while retaining unary budgets. Test timeout
  and Ctrl-C with a deterministic clock. Document the simple no-Result
  timeout and shell-quoted repeat command without per-target diagnostics.

## 3. Verify the composed workflow

- [ ] 3.1 Exercise two Tasks: return on the first observed Result
  without waiting for the other, read its body with task reports, and
  repeat wait for the unconfirmed target. Verify repeated invocations can
  observe stored Results and progress/cancellation alone never satisfy wait.
- [ ] 3.2 Run relevant CLI/executable checks, strict OpenSpec validation and
  the workspace check before pushing; report actual results and skips.
  Review the diff for unintended protocol, storage or credential changes.

## Workflow follow-up

- Keep implementation pending review of this proposal and landing of
  rename-assignment-to-task; that change owns the underlying rename.
- Before archive, ensure expose-formation-cli establishes the formation-cli
  base and reconcile archive order with organize-cli-by-noun. Keep
  discover-member-identity's omitted-actor behavior outside this change.
