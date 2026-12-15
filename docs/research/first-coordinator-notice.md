# First coordinator notice

After the picker creates a Team, Azami sends one short notice to the window
seated as coordinator. The notice names the Team, lists the occupied roles
and Members, and tells the coordinator which command to run. Azami uses the
same verified native delivery as other notices and shows the creator whether
the agent started a turn or delivery still needs attention.

## What the coordinator sees

```text
You are the coordinator of release-prep (run:example).
Seated: coordinator — lead, review — reviewer.
Start with azami skills show coordinator.
```

Localize the committed name and occupied roster. For large rosters, show a
count and `azami team show --team='run:example'`. Creation needs no purpose field.

## Two options

| Option | Consequence | Estimated product lines |
| --- | --- | ---: |
| **Team creation notice from Azami (recommended)** | Register the existing task-free notice Event in the create transaction, referencing the create Event. Reuse native reservation, retries, and receipts. | 290–420 |
| Private Team Message | Add a system sender to bypass the current verified-Member requirement, then define its mailbox visibility, write receipt, and retention behavior. Reuses the native route and adds a Message the coordinator must open. | 420–600 |

Write one existing `RegisterMessageNotice` Event after seating, in the create
transaction, with a stable Delivery ID derived from creation. Use the bounded
cancellation recovery scan as a model and reuse notice reservation, pre-input
backoff, and receipts. The private notice table requires a Message row. The
Ledger registration suffices here without a new table or Event kind.
Before input, verify the original placement, coordinator role, active Team,
and live session. Expire after five minutes and reconcile possible input from
receipts.

The picker explicitly requests a notice even when its launch pane becomes
coordinator. CLI `team create` skips it only for a verified self-seat. Pin
that decision to the create command. Show the Team ID and pending status.
The picker’s existing create lookup and `team show` distinguish turn started,
confirmed failure, and unconfirmed input. On failure, open the coordinator
pane and run the skill command. If input is unconfirmed, check the pane first.

Use the native Codex queue and Claude Code inbox socket when advertised and
ready. Verify both with idle and busy panes, restart before input, changed
seats, and lost acknowledgments. Agent Room’s
`skills/formation/references/messaging.md:83–99` separates delivery from turn
evidence and supplies common guidance on entry.

Estimate excludes tests and generated bindings. Expected changes are in
`apps/server/src/run_commands.rs` and Worker recovery (75–105 lines),
`packages/storage/src/ledger` (100–150), the Worker renderer and locales
(55–80), and protocol, picker, and CLI status (60–85).
