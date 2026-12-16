# Design

## Context

`member move` changes the Role while preserving a verified binding.
Role transfer installs a different Member and can hand over Tasks. The
current CLI cannot replace only the session binding. A Delivery
captures its original destination and retains it for Receipt evidence
(`domain/formation/src/run.rs:968–1016`).

## Goals and boundaries

Recover after local clear, exit and relaunch, or machine reboot without
canceling or recreating Tasks. Preserve authorization to the Member ID
only while its current placement is verified. This change neither
launches nor stops a process. It does not grant a former coordinator
authority when their own seat is also gone.

## Decisions

Use `azami member rebind MEMBER TARGET [--team TEAM]`. `MEMBER` is the
existing ID. `TARGET` is the exact replacement reference from the
existing pane listing, containing the Node, target and binding revision.
Show the old placement and the replacement window label for recognition.
Require a fresh, complete Worker observation verifying that the old
binding has gone or changed and that the selected binding is current.
A display-label match does not select a session. If reboot changed the
pane ID, the coordinator explicitly selects the replacement window on
the same enrolled Node. A Worker disconnect cannot prove absence.
Keep the target pending if the provider cannot yet verify its session,
including a blank Codex window that has not reported a usable identity.

Use the existing seating writer fence to verify the current coordinator,
active Team, Node enrollment, exact old placement Event and exact new
binding, and to ensure the target is not occupied in the Team. Write one
versioned placement change for the same Member and Role with a new
placement Event. Earlier placement tokens and proof cannot act as the
Member. Record the Command ID and replay the outcome for the authorized
caller. Keep the old and new IDs and binding revisions pinned through
commit. Do not change the meaning of `member move`, Role transfer, or
previous Event versions.

In the same transaction, fence old offers before classifying each open
Task. Do not move an existing Delivery to another session. A Task keeps
its assignee, ID, reports and status.

| Prior evidence in the current assignment | Recovery |
| --- | --- |
| Every old offer was fenced without admission, or every admitted attempt has definitive non-submission. No accepted input or progress/result is recorded. | Register one new Delivery ID for that Task and placement. Dispatch through the existing native route after readiness. |
| A Receipt proves input was received or started, or the Member already reported work. | Make the Task available in `azami task list` without sending the original input again. The Member can inspect reports and continue. |
| An attempt may have sent input or was explicitly abandoned. | Keep it in the original history. Show the Task and previous Delivery with its unresolved or abandoned state. Reconcile unresolved input through the existing evidence and Operator workflow. Do not automatically send it again. |

A `binding_changed` diagnosis, missing Receipt, expiry, or abandonment
alone does not prove non-submission. A previously admitted attempt may
still produce a late Receipt. Record it only on the original Delivery;
it cannot mark the replacement received or restore old authority.
Exclude canceled Tasks and cancellation or Message notices. Order a
concurrent cancellation or old admission under the same writer fence.
A replay returns the same placement and replacement Delivery IDs.

Rollout uses versioned Ledger admission. No migration rewrites earlier
placements, Tasks or pending Delivery. The fresh-launch design can ship
independently without this general recovery command.
