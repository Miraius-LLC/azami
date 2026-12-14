# Seats after restarting the host — research only

**Date:** 2026-12-14. **Researcher:** not identified in the source.

**Follow-up:** The observations are from a disposable fixture. The related seat-continuity reviews deferred follow-up work.

Candidate: `b132548709237372b4aaf3db8b6f2473a04af0fb`. No design or implementation is proposed here.

## Observed in an isolated environment

Separate-target build; real SQLite server/Worker/CLI, simulated Herdr/Codex
receipt sender, eight seats and one unfinished Task. All child processes stopped. Evidence:
`<isolated fixture directory>` (`trial`, `trial-eight`, `trial-eight-stale` scripts/logs/results).

| Change or operation | Observed result |
| --- | --- |
| Restart Worker; preserve Node, pane and session | `member current` finds the original seat despite a new connection generation. |
| Change pane ID, preserve label and conversation identity | No discovered seat; explicit old Member command exits 15, `client_member_credential_rejected`. |
| Preserve pane ID/label, change conversation identity | Same rejection. Operator status still shows eight seats and the open Task: the ledger seat was not deleted. |
| Eight `--vacate`/`--seat` pairs using original Member IDs | Exit 5, `member_has_open_tasks`; no partial replacement. |
| Replace coordinator with the same Member ID, without open Tasks | Exit 5, `seating_plan_conflict`. |
| Replace coordinator with a fresh Member ID | Without Operator credentials: exit 12. With Operator credentials: success; the new seat is discoverable. |
| Replace a recipient with an open Task | Exit 5. After explicitly canceling only the synthetic, known-received Task, replacing the seven remaining seats with fresh Member IDs succeeds. |

Unexecuted: real resume/Herdr restart/Mac reboot, PostgreSQL and
unreceived/unresolved Delivery recovery. No daily configuration was touched.

## Code facts and limits

- Seat identity is `(node_id, pane_id, session_id)` (`domain/formation/src/run/seating.rs:25`). Herdr's session ID includes **source, agent kind and conversation value**, not just the native conversation ID (`plugins/herdr/src/observation.rs:339`). Labels are not identity. Current observations must match the tuple (`apps/server/src/observations.rs:166`); generation/sequence produce an ephemeral revision (`:71`), not a permanent seat identity. Missing/stale observations prevent authentication without erasing seating.
- A lost coordinator binding cannot authenticate itself into a replacement. The shipped `run seat` path uses Operator credentials; it has no `--as-member` selector (`apps/cli/src/formation.rs:1414`). Server-side coordinator authority does not authenticate a disconnected pane; never copy tokens into it.
- CLI emits separate Vacate/Add actions (`apps/cli/src/formation.rs:1736`); it does not turn them into Task handover. Vacate rejects open Tasks, Add rejects previously used Member IDs, and Reseat requires the original binding and a different Role (`domain/formation/src/run/seating.rs:298`, `:348`). Server supports explicit Transfer with the exact open-Task set (`apps/server/src/run_commands.rs:743`), but this is not exposed by those CLI flags.
- Existing Tasks/reports survive loss of observation. Registered Delivery destinations remain the original binding; eligible reoffers retain that destination rather than following a reused label (`domain/formation/src/run.rs:763`, `:795`). Pending, deferred, received and input-outcome-unknown are distinct states. Unresolved input blocks closure/cancellation/handover (`:907`; `run/seating.rs:314`). Do not resend merely because no response arrived.

## What can be done today for eight seats

1. Start server, Worker and the intended Herdr session. Resume original conversations where possible, complete identity-producing turns, then inspect `azami --json pane list` in the Operator terminal and `azami member current` in each agent pane. If the complete binding survived, no reseating is needed; continue existing Tasks with their original IDs.
2. If bindings changed, preserve the Run and inspect `azami run status --run RUN_ID`. To restore the coordinator first, the Operator can run `azami run seat --run RUN_ID --vacate LEAD_ROLE --seat 'LEAD_ROLE=NEW_COORDINATOR_ID@EXACT_LABEL'`. The outgoing coordinator must have no open Task; verify the replacement identity.
3. There is **no current CLI sequence that preserves all Member IDs and unfinished Tasks while changing their bindings**. Resolve work under its original binding if it can be recovered. Otherwise cancellation is an explicit work decision, not automatic recovery. For uncertain input, follow the existing Operator input-abandonment procedure only after checking evidence and the required lease/grace; this does not certify that work never ran.
4. Once all outgoing Members have no open Tasks and all eight target identities have been inspected, one atomic command can replace eight Roles with fresh Member IDs. Replace every example Role/label with the recorded values; these are synthetic names, not the daily deployment's mapping:

```sh
azami run seat --run RUN_ID --command-id UNIQUE_RESTORE_ATTEMPT --vacate lead --seat 'lead=lead-restored@lead-window' --vacate r1 --seat 'r1=m1-restored@window-1' --vacate r2 --seat 'r2=m2-restored@window-2' --vacate r3 --seat 'r3=m3-restored@window-3' --vacate r4 --seat 'r4=m4-restored@window-4' --vacate r5 --seat 'r5=m5-restored@window-5' --vacate r6 --seat 'r6=m6-restored@window-6' --vacate r7 --seat 'r7=m7-restored@window-7'
```

If step 2 already replaced the coordinator, omit its pair. Use new Member IDs,
keep the same command ID/input for uncertain retries, and verify every seat.
Both coordinator-first plus seven replacements and eight stale seats in one
batch were exercised. Including an already-restored coordinator again failed
with `target_session_ineligible`; omit unchanged/restored seats. Eight seats per Run
means sixteen selection flags; multiple Runs require separate commands and
are not one cross-Run transaction.

## Unmeasured conditions and decision inputs

Claude documents resume as retaining its session ID; Codex documents resuming
by session ID ([Claude](https://code.claude.com/docs/en/how-claude-code-works),
[Codex](https://learn.chatgpt.com/docs/developer-commands?surface=cli)). Thus a
resumed conversation **may** retain the session component, but cannot establish
that Herdr preserves the pane ID/source or that a fresh turn has published it.
New conversations change identity. Daily restart frequency and duration are unmeasured; no rate or minutes saved is claimed.

Without a new feature, unchanged bindings recover normally. Changed bindings
require an Operator, inspection of eight mappings, fresh Member IDs, and
resolution of open work; uncertain Deliveries add evidence checks and possible
waiting. Documentation/help can explain resume versus new conversations,
identity checks, and the existing batch command. A small CLI exposure of the
already-supported Transfer could address explicit handover, but would still
use successor Member IDs and existing uncertainty rules; it would not recover
an unauthenticated coordinator or prove that a reused label denotes the same
agent. These are separate gaps for the requested need review to weigh.
