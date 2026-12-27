# Managed Claude Code verification

## Final candidate on December 16, 2026

Ran the native trial once on clean build `6deceae3` with Claude Code
2.1.348, Herdr 0.9.5, a disposable Server and Worker, and a separate
SQLite Ledger. Claude used a private configuration, loopback-only
network access, and a synthetic API input. The normal Herdr session
hook and Azami Receipt hook were enabled.

The original seat received one native input and one correlated Receipt.
After settling its Task, the operator exited Claude in the fixture
terminal. The coordinator sent a fresh restart and repeated the same
Command ID through Prepare and Execute. Both requests succeeded and
the Ledger contained one restart reservation. The successor ran in
the same terminal. Its foreground PID belonged to the original
launcher, and its launch arguments and Claude session registry agreed
on the reserved successor UUID.

Herdr continued to report the original UUID for that pane. The Worker
therefore lacked the observation required to seat the successor. The
reservation settled as `unseated`, with zero Transfers. This run
reached the foreground PID check for the original launch. The
successor's UUID mismatch prevented the corresponding Worker check
and Transfer. Successor input and Receipts were both zero. The
successor Task and the old-seat Prepare and Delivery checks after
retirement were unexecuted because the original seat remained in place.

### Repeat with confirmed process exit

Ran the same isolated sequence once on clean build `3fd409f1`.
The exit check now requires either a different process generation or
kernel confirmation that the original PID is absent. Unit cases cover
a living child, an absent or reused PID, and a failed observation
without confirmed absence.

The original child exited, both requests with the same Command ID
succeeded, and the reserved successor started in the same terminal.
A local trace forwarded the genuine Herdr SessionStart request and
response unchanged. The successor's startup report carried the
reserved UUID, and Herdr returned a success response. The pane
snapshot nevertheless retained the original UUID while its foreground
PID identified the successor. The reservation ended as `unseated`
with zero Transfers. The prerequisite for successor Member commands,
Delivery and Receipt was therefore unmet.

## Combined trial with Claude session observation

Merge the exit-clear and `observe-claude-session-start` candidates in
a separate worktree. Record both parent commits and the tested merge
commit. Build the Server, CLI, and Worker from that merge. Start a new
fixture as described below with an empty private HOME and XDG
directories, a dedicated Herdr session and socket, fixture-only
credentials, and a new loopback Server and SQLite Ledger. Keep both
the normal Herdr startup hook and the Azami Receipt hook enabled.

1. Seat the managed Claude child, settle its first Task, and save an
   old-seat Prepare proof. Record the pane and terminal identifiers,
   launcher PID, original foreground PID, and original UUID.
2. Exit Claude manually. Confirm the launcher stays in the same
   terminal and the original child has exited. Send a fresh restart
   from the coordinator and repeat it using the same Command ID with
   a fresh Prepare proof. Check for one reservation and one successor
   launch.
3. Match the reserved UUID to the successor's startup report and
   native registration. Confirm the successor's foreground PID is a
   child of the original launcher. Record Herdr's raw pane UUID and
   Azami's effective binding separately. The managed restart relay's
   `host.native_sessions()` lookup must return the verified successor
   even if Herdr still reports the old UUID. Require exactly one
   Transfer to a new Member in the original Role.
4. Run `member show` from the successor seat, then create a new Task
   with a unique synthetic marker. Count one matching user input in
   the Claude transcript and one `turn_started` Receipt correlated to
   that Task's Delivery in the Ledger. Record the counts separately.
5. Resume the old UUID manually. Verify the saved proof is rejected
   while it is still valid, a new Prepare for the old binding is
   rejected, and the old Delivery cannot be admitted. Confirm there
   are zero additional inputs. If the original proof expires before
   the check, record it as unverified and use the unexpired-proof
   regression test for that assertion. Stop only the fixture processes.

### Combined result on December 16, 2026

Built clean merge `69ff0ba1` from exit-clear `8af6db64` and observation
`7e449c1f`. The managed restart relay used the observation provider's
target-specific native lookup. Ran with Claude Code 2.1.348, Herdr 0.9.5,
a private HOME and configuration, loopback-only Claude network access,
and a disposable SQLite Server and Worker.

The first setup waited at Claude's workspace trust prompt past the
launcher startup deadline. The coordinator's fresh request returned
`managed_parent_unavailable` and made no reservation. After accepting
trust, the trial used a newly seated original child and a new Team in
the disposable Ledger.

| Check | Observation |
| --- | --- |
| Manual exit and duplicate fresh | The original child exited and its launcher stayed in the same terminal. Both fresh requests succeeded with the same Command ID and produced one reservation. |
| Foreground and Transfer | The successor's foreground PID belonged to the same launcher. Its Claude PID registration and successful startup hook agreed with the reserved UUID. Herdr's raw pane UUID stayed unchanged. The verified binding produced one Transfer to a new Member in the original Role. |
| Successor seat and Delivery | Ordinary `member show` returned the new Member. Its new Task produced one matching transcript input, one admission, and one correlated `turn_started` Receipt with the successor UUID. |
| Old UUID resumed | Claude reported a real resume of the original UUID. A new Prepare was denied because the binding was no longer current. The previous Delivery's admission was denied with `assignment_already_closed`. There was no additional matching input, admission, or Receipt. |
| Saved Prepare proof | Execute was denied 52 seconds after Prepare, beyond the 30-second maximum lifetime. This run did not establish rejection of an unexpired proof. |

The focused unexpired-proof regression failed on the merge before the
proof check. Its synthetic child produced a pane observation without a
Claude PID registration or a native socket peer, so the managed relay
reported `unobserved` instead of `running`. The test that rejects Member
commands without foreground evidence passed. The fixture processes
were stopped.

### Repeat without immediate startup forwarding to the Worker

Ran the isolated native trial on clean merge `c5e3fbcf`, which includes
observation revision `d32ec4c6`. Kept the launcher's private startup
hook, the normal Herdr startup hook, and the prompt Receipt hook. The
fixture had no hook forwarding SessionStart to the Azami Worker.

Both fresh requests with the same Command ID succeeded and produced one
reservation and one Transfer. The raw Herdr pane UUID stayed at the
original value. The Transfer used the verified successor UUID and was
recorded 596 ms after the local hook proxy saw Herdr acknowledge the
successor startup, within the 15-second registration budget. The
successor was foreground in the original terminal and was a direct
child of the original launcher. Ordinary `member show` selected the
new Member. Its Task produced one matching transcript input, one
admission, and one correlated `turn_started` Receipt.

After manually resuming the original UUID, the Server rejected the
saved proof about six seconds after issuance, within its 30-second
lifetime. It also rejected a new Prepare because the binding was no
longer current and refused another admission for the settled Delivery.
There was no additional matching input, admission, or Receipt. The
native trial exited successfully and its fixture processes stopped.
The synthetic unexpired-proof regression was not rerun.

Repeated the full trial on `c5e3fbcf` with a new private configuration,
Server, Worker, and Ledger. Both fresh requests with the same Command
ID succeeded. The Ledger recorded one reservation and one Transfer,
81 ms after the proxy saw Herdr acknowledge the successor startup.
Herdr still reported the old UUID, and the successor was the original
launcher's foreground child in the same terminal. The successor's
ordinary Execute succeeded. Its Task produced one matching input, one
admission, and one correlated Receipt.

After the original UUID resumed, Execute with the saved proof was
rejected about six seconds after issuance. A new Prepare returned
`member_pane_unseated`, and another admission for the settled original
Delivery returned `assignment_already_closed`. The input, admission,
and Receipt counts for the original Task remained one each. The trial
exited successfully, and the disposable processes stopped.

### Final observation revision

Ran the isolated native trial once on clean merge `a5495195`, which
includes observation revision `093a9680`, with Claude Code 2.1.348 and
Herdr 0.9.5. The Worker received no immediate SessionStart forwarding.
Both fresh requests with the same Command ID succeeded after the
manual exit. The Ledger recorded one reservation and one Transfer,
335 ms after Herdr acknowledged the successor startup. Herdr's pane
still reported the original UUID. The verified successor was the
foreground child of the original launcher in the same terminal.
Ordinary Execute selected the new Member, and its Task produced one
matching input, one admission, and one correlated Receipt.

After the original UUID resumed, the Server rejected Execute with the
saved proof about five seconds after issuance, rejected a new Prepare
with `member_pane_unseated`, and refused another admission for the old
Delivery with `assignment_already_closed`. The old Task's input,
admission, and Receipt counts stayed at one each. The trial exited 0,
and its disposable processes stopped.

| Check | Result |
| --- | --- |
| `cargo xtask check --postgres` | Exit 1. The first run stopped at Clippy on the merged test iterator. After the test-only correction in `d24b165e`, Clippy passed. The workspace run stopped after 115 passes and one failure in `managed_claude_live_parent_can_claim_after_server_replacement`. The synthetic child had no Claude PID registration or native socket peer, so the relay returned `unobserved` where the fixture expected `running`. The PostgreSQL target preflight passed, but the command did not reach its PostgreSQL test phase or documentation tests. |
| PostgreSQL test selection run directly | Exit 0. All 53 selected tests passed on a separate disposable PostgreSQL 19.0 instance, using the same Nextest profile, ignored-test selection, and `postgres_` filter as the workspace command. The workspace command's inventory comparison was unexecuted. |
| `cargo xtask check-plugin-compatibility` | Exit 0 after the test-only correction. The compatibility check reported 208 passes and 71 skipped checks. |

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
   Receipt through `team show`. The fixture Worker exited with status 14
   on the truncated reply while the managed terminal was still running.
   Check `azami worker status`, run `azami worker restart`, then inspect
   the original Delivery's Receipt. Do not submit its input again.
   After restarting the Worker, the prompt and Receipt counts were
   both one.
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

The review fixtures exercise the enrolled Worker relay against a
disposable Server with synthetic Claude observations. They verify that
a surviving parent can claim after Server replacement and that losing
a parent after a claim leaves the original outcome inspectable and the
old seat removable. A separate fixture transfers the seat, restores
the old observed UUID, and rejects its unexpired proof. The
ledger contract checks expiration and re-reservation on both database
adapters, and refuses another command after the replacement is claimed.

Additional regression cases connect from a same-user process without
ownership of the observed child, drop a committed reservation response,
and cancel a local frame exchange on a deadline and on child exit. They
verify that a second claim cannot authorize a spawn, a replaced Worker
ends local waiting, and a failed final proof check rolls back the
tentative reservation on both database adapters.
