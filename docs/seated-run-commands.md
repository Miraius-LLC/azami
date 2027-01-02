# Manage a Team from a coordinator seat

By default, commands use your Member seat. The local Worker checks which
agent session is running the command. Use `--team` to select your Team
and pass the target Member as the command's positional argument. Only the current
coordinator can start a follow-on Team from the same Formation or change
membership. The server verifies that authority when saving the change.
Other Members can see their own work and the panes they are allowed to inspect.

```sh
azami member show
azami pane list
azami team show 'run:example'
azami team create follow-up --team 'run:example' --formation formation.toml \
  --seat 'lead=member-lead@lead-pane' --command-id create-follow-on-1
```

Replace example IDs and labels with your verified selections. In Member mode,
create inherits the source Team's owner and requires the same Formation. It
returns the new `team_id` separately from `source_team_id`. Existing Tasks and
seats remain in the source Team. `team create` takes the new Team name as its
first argument. Use `--team` to select the source by name or ID. To create
an initial Team, run `azami team create NAME` from a verified window on a
registered Node. Add colleagues from the coordinator seat.

## Add colleagues to vacant Roles

Use `azami team show 'run:example'` to find vacant Roles, including Roles
added after the Team started. Open the intended agent windows. For Codex,
follow [Open Codex for seating](getting-started.md#open-codex-for-seating).
For an ordinary terminal on macOS or Linux, copy a `ready` window's
`target_id` from `azami --json pane list` and use `ROLE@TARGET_ID`. In Herdr,
a unique pane label also works. Keep secrets and private work descriptions
out of labels.

```sh
azami member add helper-1@work-a helper-2@work-b helper-3@work-c helper-4@work-d \
  --team 'run:example' --command-id add-helpers-1
```

The command fills vacant Roles and returns the generated Member IDs. It does
not create Roles, replace occupants, start agents or install hooks. Duplicate,
occupied, stale or ambiguous selections reject the entire batch.
For Tasks and same-Team Messages, address a recipient by exact Role or
Member ID. Use the returned IDs when a command requires an explicit
Member ID.
From each new pane, verify with `azami member show` and `azami task list`.

## Create Roles and seat their first Members

```sh
azami member add \
  --new-role docs@docs-pane --new-role verify@verify-pane
```

Each pair creates a Role and seats its first Member in a single batch.
Use a separate invocation to fill existing vacant Roles.

## Move or remove explicit Members

```sh
azami member move member-2 member-3 --role reviewer --role builder \
  --team 'run:example' --command-id move-members-1
azami member delete member-4 member-5 \
  --team 'run:example' --command-id remove-members-1
```

Role moves pair each positional Member with the corresponding `--role`, in
order. They preserve each Member and session. Azami validates a swap as one
plan and rejects the whole batch if any entry fails validation. Unfinished
Tasks and unresolved input still block Role changes. Delete removes the
explicitly named seats and preserves their history. Name a seat by its Role ID,
the eight digits shown by `azami member list`, or its full Member ID. Retired
Member IDs cannot be reused.
Azami confirms the committed plan before waiting for delivery cleanup. A Message
already offered to an old seat may still arrive before its withdrawal reaches
the Worker.

The CLI has no command to apply a combined replacement plan, load a plan
file, or hand over Tasks.
Separate delete and add calls are not atomic. Do not present them as one
transaction or a way to recover a conversation while preserving unfinished work.

## Switching Claude Code conversations

In an ordinary terminal, Azami moves the seat after `/clear` when the
Worker verifies a new conversation in the same foreground Claude Code
process and window. Waiting work follows the updated seat. If Azami can
confirm that an old Message offer sent no input, it can offer the Message
to the new conversation. A late start Receipt still belongs to the original
conversation. Let in-flight Member commands finish before changing
conversations.

On macOS and Linux, a Member's seat also follows a new agent that you open in
the same window after the earlier one ends, even if it is a different kind of
agent. You can also resume the earlier conversation there. Open
Tasks stay with the Member. Input that the earlier agent may have received
is not sent again. The seat waits if Azami cannot confirm that the earlier
agent ended, if the window shows more than one conversation, if several
conversations left seats there, or if the new conversation already has a seat.
A Codex conversation takes the seat only if you opened it with
`azami agent create codex`. A coordinator's seat does not follow a different
kind of agent.

In v0.0.3, stock Claude Code can return to the same conversation ID after
a switch. Azami cannot always detect the intervening change. Input that
was already offered may be missed or arrive later than expected. After
`/clear` or `/resume`, check the seat and outstanding work before sending
or acting on the same item again.

- **From the intended Member pane**, run `azami member show` to see the seat
  Azami observes and `azami --json task list --team TEAM --all` to inspect
  your Tasks. When the Worker cannot verify the switch, the saved seat
  can still show the previous conversation. Check the intended window
  before returning to pending work.
- **For current Team delivery issues**, run `azami team show TEAM`.
  The coordinator can add `--json` for Team-wide
  Receipt history. The history commands in the terminal view select the
  same Team when a window has several seats. Input may have arrived even if
  there is no Receipt. Check the original Task's state with the coordinator.
  While acceptance is uncertain, avoid resending input or repeating work.

If a Result write overlapped the switch and its outcome is unclear, return
to the intended seat and run `azami task read TASK --history` to
check the recorded Reports. Keep the original Command ID and input for
reconciliation. If the seat needs recovery, the coordinator can
[restore the Member seat](#restore-a-members-seat) with `azami member move`.
A coordinator can
[restore their seat from the new window](#restore-the-coordinators-seat).

## Resume Claude Code in an ordinary terminal

On macOS and Linux, exit the original Claude Code process, then resume the
same conversation in the same or another ordinary terminal on the same
registered machine. Once the Worker verifies that the original process
ended and finds one eligible window for the resumed conversation, the
existing seat and future Messages follow that conversation. Check the seat
with `azami member show`.

While the original process is running, the seat stays in its original
window. If the old terminal closes while the Worker is stopped, automatic
recovery requires proof that the saved terminal ended. If Azami
cannot prove that, delivery waits on the recorded seat until it can be
[restored](#restore-a-members-seat). If an earlier Message offer is
uncertain, follow the [original-offer guidance](#restore-delivery-after-a-machine-restarts).

## Resume managed Codex in another window

Start unrelated work in a separate window. Codex `/new` leaves the seat
with the previous conversation. To return to it, exit Codex and run
`azami agent create codex -- resume SESSION-ID` in the same window, using
the original conversation ID.

On macOS and Linux, close the original managed Codex window and run
`azami agent create codex -- resume SESSION-ID` in another window on the
same registered machine. Use `--team TEAM-ID` and, if needed,
`--member MEMBER-ID` before `--` to keep the launch scoped to that seat.
This works in ordinary terminals and Herdr. Check the new window with
`azami member show` after the Worker verifies the continuation and that the
original window has ended. On macOS and Linux, the Worker can also
verify that the old window ended while the Worker was stopped, in an ordinary
terminal or in Herdr.
This check assumes that the Worker keeps its machine and process namespace.
Do not copy a Node credential to another machine, or move a Worker into
another container while its old windows stay open: a live window could look
closed.

The resumed conversation keeps its Member, open Tasks, and pending work
that Azami knows was not submitted. An earlier delivery with an unknown
outcome still needs evidence from its original attempt. A temporary gap in
verifying a managed Codex conversation can leave the window visible while
delivery waits for a fresh check.

## Restore delivery after a machine restarts

Start the enrolled Worker and return to the original conversation. Run
`azami member show` in that window to check whether your seat returned.
When the Worker can verify the continuation and resolve the old window's
identity, waiting Messages, Reports, and notices can reach the restored
seat, including a coordinator's seat.

On macOS and Linux, the Worker saves which agent process held each window
under `$XDG_DATA_HOME/azami/window-records`, and the addresses of Claude Code
windows under `claude-windows` beside it. The default directory is
`~/.local/share/azami`. Keep the same Worker account and data directory
across restarts. A brief gap in reading one source can keep
an already verified window resolvable while delivery waits for fresh
evidence. If the window is still open, check its foreground conversation
and the [Worker status](worker-service.md#check-a-stalled-worker-or-missing-delivery)
before moving the seat or opening a replacement.

If a Message was already offered, check the original record in
`azami message list`. An unknown outcome can mean that input already reached
the old window. Ask the recipient to check before sending it again. Azami
can offer it to the restored window when it confirms the previous offer
sent no input. Late confirmation can still settle the original offer. For a
Task, check `azami task list --all` and its Report history with
`azami task read TASK --history`.

## Reconnect after Claude exits in the same pane

From the new foreground Claude Code conversation on macOS or Linux, run:

```sh
azami member move MEMBER
```

Name the Member by Role, eight-digit reference, or Member ID. This can
restore a coordinator or Member when the enrolled Worker observed the old
Claude in the same live Herdr pane and can verify its exit. If multiple
Teams qualify, select one with `--team TEAM-ID`. Use a different pane for
unrelated work. A later Claude in the same pane can inherit the seat,
including its retained Messages and coordinator authority.

If the command gives an uncertain result, use
`azami member move MEMBER --command-id COMMAND-ID` to inspect the original
write. If the local listener closes without a reply, update the Worker
and restart its managed service before inspecting the original Command
ID. A successful reconnect suggests `azami task list` to
read the Team's open Tasks.

If Herdr restarts and the Worker cannot connect the old seat to the new
foreground, ask the current coordinator to [rebind the Member's seat](#restore-a-members-seat).
For a coordinator seat, [restore the coordinator from the new window](#restore-the-coordinators-seat).

To start a separate Team from that pane, run `azami team create NAME` with the
registered Worker. The new Team uses the verified current conversation.
The old Team keeps its seat, Tasks, and Messages.

## Start a fresh Claude Code conversation

On macOS or Linux, a Member whose window was opened with
`azami agent create claude` can continue in a new conversation. Once the
Member has no open Tasks or unresolved input, ask the person at that window
to exit Claude Code. Then run this from the coordinator's seat:

```sh
azami member move MEMBER --fresh
```

Azami opens the new conversation in the managed window and seats it. If the
outcome is uncertain, look up that launch by adding `--team TEAM-ID` and
`--command-id COMMAND-ID` with the original values.

## Restore a Member's seat

The Member and coordinator recovery commands below also apply when a Worker
publishes the same live Claude conversation at a new window address and its
old address is absent from the current observations on the same enrolled Node.

After the old session ends, start the replacement on the same enrolled
Node. From the current coordinator's seat, run `azami pane list` to find
the replacement window's pane ID, then move the Member in one invocation.

```sh
azami member move member-2 replacement-pane
```

The destination inherits the Member's Role, Tasks, and access to unexpired
private Messages. Azami verifies the old and new bindings at the move. If the
seat already followed its conversation to that window, the command succeeds and
records no new move.

From the restored Member's seat, run the returned `azami task list` command
to continue any Tasks whose input was kept without resending. A registered
replacement Delivery has unconfirmed input at registration. The coordinator
can run the returned `azami team show` command to check its current state.

If the rebind response is lost, omit the destination window and use
`azami member move MEMBER --team TEAM-ID --command-id COMMAND-ID` with
the original Command ID and immutable Team ID. The current coordinator
can inspect the recorded result without initiating another move.

### Restore the coordinator’s seat

From the destination's registered window, run:

```sh
azami member move leader --team 'run:example'
```

Name the coordinator by Role, eight-digit reference, or Member ID, and use the
immutable Team ID. Azami can move the seat when a current observation
establishes that the old conversation ended. If the seat already followed the
conversation to this window, the command succeeds and records no new move.

If the old machine was lost permanently:

1. On the Server host, run `azami server node list` to find the old Node and
   the Teams it coordinates. Run `azami server node delete OLD-NODE` with the
   immutable Node ID to revoke its credential.
2. In a verified window on another registered Node, run the
   `azami member move` command printed for the affected Team. The Server checks the
   old Node's explicit revocation in the transaction that moves the seat.
   A disconnected Node or a missing observation alone is insufficient.
   If the deletion response is lost, run `azami server node list` again to
   find the commands for any coordinator seats still on the revoked Node.
3. As the restored coordinator, close Tasks with a Result from their
   current assignment using `azami task close TASK`. Finish or cancel other work and
   resolve admitted inputs before running `azami team close TEAM-ID`.

The restored coordinator keeps their Role, Tasks, Reports, and access to
unexpired private Messages. If the result is uncertain, run the same command
with `--command-id` and the original ID from the same window.

If you are recovering the seat to retire the Team, follow
[Close a Team after its coordinator window closes](#close-a-team-after-its-coordinator-window-closes).

## Close and recover

```sh
azami team close example
```

Team close and rename accept a name, full Team ID, or unique eight-character
reference. Closure records the notices for the seats at the time of closure
and returns without waiting for them to arrive.

Supply that selector even with one seat.
A coordinator can run `azami task close` for the only open Task in the selected
Team with a Result from its current assignment. Supply a Task ID if there
are several. With a Command ID, closing by Team name or eight-digit reference,
or closing without a Task ID, only looks up the recorded closure. If the lookup cannot
confirm it, recover using the original immutable target ID.

Run Team closure from the verified coordinator seat. All Tasks must be terminal and input
uncertainty resolved. Success confirms the Team closed. The Server withdraws
old delivery offers separately. New claims cannot use the closed Team's seats.
A Message offered before closure can still arrive until withdrawal.
For a delivery that still blocks closure, use the status command in the
diagnostic. See [CLI recovery](conventions/cli.md#failure-codes-and-recovery).

To verify the closure, run `azami team show TEAM-ID` from the same
registered Node and conversation that held the final coordinator seat.
Use the immutable Team ID. This read-only lookup works even when there
are no late Delivery Receipts. Name lookup and the Team directory remain
scoped to active Teams.

After an uncertain write, inspect the selected Team and keep the command ID,
content, authority and ordered selections unchanged. Do not blindly create a
new ID. Resolve uncertain writes from v0.0.2 or older development builds
using the original CLI before following the [v0.0.3 upgrade guide](operations/upgrade-v0-0-3.md).

### Close a Team after its coordinator window closes

On the same enrolled Node, resume the coordinator's original conversation
in another window if the agent supports seat recovery. Wait until the Worker
can verify the conversation in that window and the old window is gone. To
recover from a new conversation, use the explicit
[coordinator seat move](#restore-the-coordinators-seat).

From the recovered window, use `azami member show --team TEAM-ID` to verify
the coordinator seat. Check `azami task list --team TEAM-ID --all`, close
Tasks with a Result from their current assignment using
`azami task close TASK --team TEAM-ID`, and finish or cancel the rest. Resolve any outstanding input before running
`azami team close TEAM-ID`. Use `azami team show TEAM-ID` from that same
window to verify the closure.

If you sent a Message to that Team, run `azami message list --undelivered`
from the sending seat and find the original Message by its ID. When the
reason says Azami could not verify the recipient's window, ask the recipient
through another channel to check their seat and the original Message before
sending it again.
