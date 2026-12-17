# Error explanations: consolidated decisions, 2026-12-15

This record merges two independent static audits of `develop` at
`10e93e2c`:
[audit A](error-explanations-a.md) (22 findings) and
[audit B](error-explanations-b.md) (25 findings). Neither audit ran the
failures. Rows link to the underlying findings or cite the audit table positions.
The code anchors refer to the audited revision.

The theme is the same for every failure path. A refusal says **what
happened** (which check, at which stage), **why** (what differed, without
secrets, other people's seats or foreign Teams), and **what to do next**.

## Already fixed or in flight

| Item | Found by | State |
| --- | --- | --- |
| Empty or whitespace-only Worker input reported as unusable credentials | A (covered), B (baseline) | Fixed: `worker_input_empty` with a stdin hint. `apps/azami/src/main.rs:1869–1893` |
| `worker join` succeeding silently | A (covered), B (baseline) | Fixed: join reports the Node and selected server. `apps/azami/src/worker_pairing.rs:116–129` |
| `hooks install` succeeding silently | A (covered), B (baseline) | Fixed: per-file updated and already-configured outcomes, also in JSON. `apps/cli/src/hook_settings.rs:446–492` |
| Lost COMMIT acknowledgement on `task create` and `task write` ends as `client_server_error_unknown` | [Lost Ledger commit acknowledgement](error-explanations-a.md#high-consequence) and [lost error classification](error-explanations-b.md#findings-in-severity-order) | In flight in the shared command entry fix: carry the unconfirmed outcome to the CLI with the same Command ID and input. The fix must also keep a typed body refusal from being masked by a failed ROLLBACK. `packages/storage/src/ledger.rs:66–74,2302–2345`, `apps/server/src/run_commands.rs:1034–1122` |
| Conflicting replay returns `AlreadyExists` instead of `ledger_command_conflict`; `AssigneeRequired` becomes a generic invalid event | [Shared command entry](../../openspec/changes/share-formation-command-entry/design.md) | In flight in the same fix. |
| Managed Worker never sent `Open` when the enrolled server URL ended with `/` | Production incident and [Worker delivery startup finding](error-explanations-a.md#high-consequence) | Fixed by `fdd2d56` (origin normalized once for host, child, receipts and server). Reporting why the Worker has not opened delivery remains a separate change. |

## Prioritized diagnostic changes

Small changes that make blocked operations actionable come first. Items that change the
same conversion point are grouped so each point changes once.

| # | Goal | Found by | Before → after (what the caller sees) | Anchors |
| ---: | --- | --- | --- | --- |
| 1 | A Member credential refusal names its stage: no pane context, local observation unavailable, seat binding changed, or preparation/exchange expired. Remote denials for unknown or foreign seats stay coarse. | [Member binding stages](error-explanations-a.md#blocked-operations-and-lost-reasons) and [local and server credential failures](error-explanations-b.md#findings-in-severity-order) | `client_member_credential_rejected` + `member_binding_rejected` for all of them → e.g. "This pane's agent session changed since the seat was taken. Interact with the agent once, then run `azami member show`." | `apps/azami/src/main.rs:699–725,1136–1146,1282–1315`; `apps/worker/src/observations.rs:75–89`; `apps/worker/src/member_credentials.rs:80–117`; `apps/server/src/workers.rs:303–371,820–953`; `apps/cli/src/failure.rs:613–625,730–741` |
| 2 | A managed Worker says why delivery input is not open: readiness rejected, `Open` not sent, confirmation timed out, or observation setup cycling. `worker status` shows the last phase. | [Silent delivery startup](error-explanations-a.md#high-consequence) and [missing Worker status details](error-explanations-b.md#findings-in-severity-order) | `delivery_ready: false` with no reason → "Delivery is not open: the server did not confirm Open within 10 s (last attempt 12:03). See `worker status` log path." | `apps/azami/src/managed_worker.rs:506–557,1073–1078`; `apps/worker/src/managed_connection.rs:35–55`; `apps/worker/src/connection.rs:423–447`; `apps/azami/src/worker_service.rs:1508–1528` |
| 3 | `task create` separates "Task recorded" from delivery: queued, deferred, or not confirmed. A post-commit delivery error keeps the Task ID and points to `team show`, never to creating again. | [Task recorded before dispatch](error-explanations-a.md#high-consequence) and [lost Delivery outcome](error-explanations-b.md#findings-in-severity-order) | Task ID only, or an error that looks like creation failed → "Task task:x recorded. Delivery not confirmed: the reserved Worker connection ended. Check `azami team show`." | `apps/server/src/run_commands.rs:498–542`; `apps/server/src/workers/registry.rs:489–551`; `apps/cli/src/formation.rs:882–913` |
| 4 | Delivery waiting reasons distinguish queue full, maintenance pause, incompatible peer, Worker offline, and no native route (missing executable, unsupported agent, missing socket), each with its next step. | A blocked 7, B 5, B 14 | `worker_unavailable` for a busy and an offline Worker alike → "Waiting: the Worker's queue is full; it retries on its own" vs "The Worker on the destination machine is offline; run `azami worker status` there." | `apps/server/src/workers/registry.rs:420–479`; `apps/worker/src/delivery.rs:889–1017`; `apps/cli/src/formation.rs:350–411` |
| 5 | The client keeps precise ledger codes the server already sends: Report size limit, invalid command, recorded Delivery outcome, invalid event. One allowlist per RPC; unknown codes keep the generic fallback. | A blocked 3, B 10 | 70 KiB Report → `invalid_arguments` with usage help → "Report is 70 KiB; the limit is 64 KiB. Shorten the text and send it again with the same Command ID." | `packages/client/src/lib.rs:198–279,2107–2141`; `apps/server/src/run_commands.rs:1034–1085`; `packages/storage/src/ledger/report_content.rs:18,36–38` |
| 6 | Worker RPC refusals separate definite refusals (unsupported capability, stale generation, pending Delivery evidence, retirement stage) from temporary failures, so the Worker does not reconnect into the same refusal and replacement reports its last confirmed stage. | A high 3, A blocked 6, B 11 | `Unavailable` / `service_activation_uncertain` → "Replacement paused: the old delivery child still has an unresolved Receipt. Do not start another replacement; run `azami worker status`." | `packages/client/src/lib.rs:2203–2242`; `apps/server/src/workers.rs:765–803,1360–1378`; `apps/server/src/workers/registry.rs:1207–1213`; `apps/azami/src/managed_worker.rs:737–758,1227–1245`; `apps/azami/src/worker_service.rs:1393–1405` |
| 7 | Native delivery that stops before or around input reports what is known: refused before input, admission not confirmed, or payload too large for an older peer. Receipt reconciliation stays as is; non-submission is never asserted after a possible send. | A high 5, B 4, B 6 | Task open, pane unchanged, handler "success" → "Delivery not confirmed: admission timed out; evidence is pending. Do not resend; check `azami team show`." | `apps/worker/src/delivery.rs:79–109,1023–1094`; `apps/cli/src/formation.rs:337–343,707–713` |
| 8 | Team reads map their load failures: ledger read failure, unreadable history, server reader not ready, and ended Team (after authority is verified) are distinct from credential rejection and unknown errors. | A blocked 2, B 12, B 13 | `team show` → `client_server_error_unknown` with a version check → "The server could not read this Team's history (reader not ready). Ask the Operator to run `azami server check-ready`." | `packages/application/src/run_commands.rs:24–35,641–650`; `apps/server/src/run_commands.rs:997–1011`; `apps/server/src/formation_reads.rs:104–115`; `apps/server/src/lib.rs:83–130,185–187` |
| 9 | After coordinator authority is verified, seat refusals say what is wrong with the target: no usable seat, observation stale, selection changed (identity pending keeps its current advice). | A blocked 4, A blocked 5, B 15 | `team_actor_required` telling the coordinator to check their own configuration → "member-3 has no usable seat now. Check `azami team show` before assigning." | `packages/application/src/run_commands.rs:394–431`; `apps/server/src/workers/registry.rs:57–80,695–718`; `packages/client/src/lib.rs:262–268` |
| 10 | Enrollment says which step failed: request unsent, server outcome unknown, or Node issued but a local save failed. Replacement shows unknown impact explicitly when inspection failed. | A high 6, B 7, B 19 | "Use an owner-only file or enroll again" after the one-use input was consumed → "The server registered Node n-…; saving the credential here failed. Revoke that Node or fix the file permission before asking for new input." | `apps/azami/src/worker_pairing.rs:64–129`; `apps/cli/src/failure.rs:519–542,824`; `packages/client/src/lib.rs:1136–1153` |
| 11 | An output failure after a completed write names the completed operation, the Command ID and its inspection command. | A high 7 | Broken pipe after `task create` → `azami --help` → "Task was recorded (command create-1); output failed. Check it with `azami team show`." | `apps/cli/src/formation.rs:900–913,1422–1449`; `apps/cli/src/failure.rs:579` |
| 12 | Local input failures say what was wrong with the input: empty vs unreadable vs invalid UTF-8 Report text, over-long token (not a credential rejection), pairing needs a terminal, malformed Node ID. | A local 3, A local 7, B 21, B 22 | Over-long token → authentication failure → "The input is longer than the 4 KiB limit; check that only the first line was pasted." | `apps/cli/src/formation.rs:1018–1024`; `apps/azami/src/main.rs:1499–1506,1869–1920`; `packages/client/src/lib.rs:1104–1115`; `apps/cli/src/failure.rs:395–407,565–574` |
| 13 | Quiet successes confirm what happened: `worker recover` reports the verified enrollment and saved origin; `worker revoke` uses neutral wording when nothing changed; `hooks uninstall` lists removed, absent and preserved per provider. | A local 4, A local 5, B 23, B 24 | exit 0 with no output / always "Revoked" → "No active registration remains for this Node." | `apps/azami/src/main.rs:781–793,1065–1075,1487–1538`; `apps/server/src/workers.rs:269–283` |
| 14 | Hook settings failures name the provider and stage: parse, permission, lock contention, edited since read; partial-update guidance stays. | A local 2, B 18 | `hook_install_failed` for invalid JSON and an unwritable directory alike → "Codex hooks.json is not valid JSON (line 12). Fix it, then run `azami hooks install`." | `apps/cli/src/hook_settings.rs:248–268,514–641`; `apps/cli/src/failure.rs:473–507,812–819` |
| 15 | A verified hook that cannot forward a Receipt leaves a bounded local classification and recovery direction, without changing the agent's exit. | A local 1 | Report exists, Receipt missing, nothing at the hook boundary → local record "receipt not forwarded: Worker socket not found" with the `worker status` step. | `apps/azami/src/main.rs:39–47,101–139`; `apps/worker/src/connection.rs:711–720,903–912` |
| 16 | An invalid Team directory cursor says to restart from the first page with the same filters; bad filters keep the generic validation. | A blocked 8 | "Fix the arguments" → "This page cursor is no longer valid. Run the same `azami team list` again without `--after`." | `apps/server/src/formation_reads.rs:484–522`; `packages/client/src/lib.rs:199–205` |

## Not now

| Item | Found by | Reason | Revisit when |
| --- | --- | --- | --- |
| Server listener and readiness failures (invalid port, address in use, unexpected health response) collapse to `server_failed` | A local 6, B 16, B 17 | Only the Operator runs these; the typed cause is already in the server log. | Server service autostart work starts, or an Operator hits it without a clear reason. |
| The bounded final Worker report drops `next_commands` when it truncates | B 25 | Seen only for very long failures; the code and exit survive. | A truncated report is observed in daily use. |

## Rejected

| Item | Reason |
| --- | --- |
| Tell remote callers whether a refused seat belongs to a missing Team, a foreign seat, or an invalid proof | It would reveal other people's Teams and seats. The Member credential guidance distinguishes only locally proven stages. |
| Report "changed" versus "never existed" for `worker revoke` across authority scopes | Neutral wording for Worker revocation avoids the same disclosure risk. |
| Separate HTTP 401 from 403 where the server cannot state the difference safely | The local-input guidance distinguishes errors the caller can fix without exposing credential state. |

## Review checklist

Ask these three questions in every review of a failure or refusal path:

1. **What happened?** Does the output name the check and the stage that
   stopped, or does it fold several causes into one code?
2. **Why?** Does it say what differed, using only facts the caller is
   allowed to see, and does a known typed reason survive every boundary
   (storage, application, server, client, CLI)?
3. **What next?** Does it give one concrete next command, distinguish
   recorded, refused and unknown outcomes before suggesting a retry, and
   avoid silent success or silent stop?
