# Managed Claude Code verification

## Isolated native trial

Used Claude Code 2.1.348, Herdr 0.9.5, a disposable Azami Server
and Worker, a separate SQLite Ledger, and a private home and agent
configuration. The Claude process could reach loopback only and used
a synthetic API input. Kept the native socket in the ordinary macOS
location and set the disposable Worker's receipt directory on the
fixture hook. Opened the real plugin pane and let the normal Herdr
integration supply its observations.

1. Sent and settled a synthetic Task in the old seat. Saved a shared
   entry proof for that seat, then exited Claude Code from the pane.
2. Used `azami member restart MEMBER --fresh` as the seated coordinator.
   Repeated the exact fresh request using its original Command ID at
   the RPC. The original parent kept the same pane and terminal, the
   new conversation had a different native UUID, and the Ledger
   contained one Transfer to a new Member in the original Role.
3. Used `member show` in the successor seat to exercise ordinary
   Prepare and Execute. A new Task produced one native user prompt
   in the fixture transcripts and one correlated `turn_started` Receipt.
   In a repeated trial, a loopback proxy let the real Server commit
   the Receipt and truncated its reply. The Operator read that same
   Receipt through `team show`. The fixture Worker exited on the
   truncated reply. Restarting it left the prompt and Receipt counts
   at one.
4. Manually resumed the original UUID. The old proof was refused
   about five seconds after Prepare, a fresh Prepare for the old binding
   was refused, and another admission for the old Delivery was refused.
   The Ledger and transcripts still contained one admission, one Receipt,
   and one user prompt for each synthetic Task.
5. Kept the launch-scoped startup hook and removed only the fixture's
   Herdr session hook before a separate replacement. The new
   conversation remained open in the terminal, the result reached
   `unseated`, and the Ledger contained zero Transfers for that command.

A separate real Claude terminal with the provider absent verified a
startup report before any user turn, manual exit, and a waiting parent.
The disposable ledger tests cover losing an observation before Transfer,
reconciling the original reservation, and declining a second claim.
