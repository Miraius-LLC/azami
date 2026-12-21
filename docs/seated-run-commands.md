# Manage a Team from a coordinator seat

By default, commands use your Member seat. The local Worker checks which
agent session is running the command. Use `--team` to select your Team and
`--member` to select the person the command targets. Only the current
coordinator can start a follow-on Team from the same Formation or change
membership. The server verifies that authority when saving the change.
Other Members can see their own work and the panes they are allowed to inspect.

```sh
azami member show
azami pane list
azami team show --team 'run:example'
azami team create follow-up --team 'run:example' --formation formation.toml \
  --seat 'lead=member-lead@lead-pane' --command-id create-follow-on-1
```

Replace example IDs and labels with your verified selections. In Member mode,
create inherits the source Team's owner and requires the same Formation. It
returns the new `team_id` separately from `source_team_id`. Existing Tasks and
seats remain in the source Team. `team create` takes the new Team name as its
first argument. Use `--team` to select the source by name or ID. An Operator
bootstraps with `--operator` and supplies the name, Formation, and initial
seating plan.

## Add colleagues to vacant Roles

Use `azami team show --team 'run:example'` to find vacant Roles, including Roles
added after the Team started. Open the intended Herdr panes and agents, then
inspect `azami pane list`. Follow its readiness
guidance; labels alone are not verified session identities. Pane labels are
visible inventory, so do not put secrets or private work descriptions in them.

```sh
azami member add helper-1@work-a helper-2@work-b helper-3@work-c helper-4@work-d \
  --team 'run:example' --command-id add-helpers-1
```

The command fills vacant Roles and returns the generated Member IDs. It does
not create Roles, replace occupants, start agents or install hooks. Duplicate,
occupied, stale or ambiguous selections reject the entire batch. Repeated
`--add ROLE@LABEL` is equivalent; conflicting positional/flag lists fail.
For Tasks and same-Team Messages, address a recipient by exact Role or
Member ID. Use the returned IDs when a command requires an explicit
Member ID.
From each new pane, verify with `azami member show` and `azami task list`.

## Create Roles and seat their first Members

```sh
azami member add --team 'run:example' \
  --new-role docs@docs-pane --new-role verify@verify-pane
```

Each pair creates a Role and seats its first Member in a single batch.
Use a separate invocation to fill existing vacant Roles.

## Move or remove explicit Members

```sh
azami member move reviewer=member-2 builder=member-3 \
  --team 'run:example' --command-id move-members-1
azami member delete member-4 member-5 \
  --team 'run:example' --command-id remove-members-1
```

Move is destination-first `ROLE=MEMBER` and preserves each Member and session.
A swap is validated as one final plan. Delete removes seats, not history; targets
are mandatory and never default to self. Open Task holders cannot be moved or
removed. Unresolved input fences still apply. Repeated `--move` or `--member`
respectively can replace positional lists. Any invalid entry rejects the whole
batch. Retired Member IDs cannot be reused.

The CLI has no command to apply a combined replacement plan, load a plan
file, or hand over Tasks.
Separate delete and add calls are not atomic. Do not present them as one
transaction or a way to recover a conversation while preserving unfinished work.

## Switching Claude Code conversations

Before using `/clear` or `/resume` in a seated Claude Code pane, let
in-flight Member commands finish. Pending Task input can miss the selected
conversation. If you return to the original conversation, the pending input
can arrive and start work unexpectedly.

- **From the intended Member pane**, run `azami member show` to see the seat
  Azami observes and `azami --json task list --team TEAM --all` to inspect
  your Tasks. After a switch, the seat shown can still reflect
  the previous conversation. `member show` cannot independently verify which
  conversation Claude Code has selected.
- **For Team-wide Delivery and Receipts**, run `azami team show --team TEAM`
  from the coordinator's seat. The owning Operator can use
  `azami team show --team TEAM --operator`. Input may have arrived even if
  there is no Receipt. Check the original Task's state with the coordinator.
  While acceptance is uncertain, avoid resending input or repeating work.

If a Result write overlapped the switch and its outcome is unclear, return
to the intended seat and run `azami task read TASK --team TEAM --history` to
check the recorded Reports. Keep the original Command ID and input for
reconciliation. If the seat needs recovery, the coordinator can
[restore the Member seat](#restore-a-members-seat) with `azami member rebind`.
The owning Operator can
[restore the coordinator's seat](#restore-the-coordinators-seat).

## Reconnect after Claude exits in the same pane

From the new foreground Claude Code conversation on macOS or Linux, run:

```sh
azami member reconnect
```

This can restore a coordinator or Member when the enrolled Worker observed
the old Claude in the same live Herdr pane and can verify its exit. If
multiple Teams qualify, select one with `--team TEAM-ID`. Use a different
pane for unrelated work. A later Claude in the same pane can inherit the
seat, including its retained Messages and coordinator authority.

If the command gives an uncertain result, use
`azami member reconnect --command-id COMMAND-ID` to inspect the original
write. If the local listener closes without a reply, update the Worker
and restart its managed service before inspecting the original Command
ID. A successful reconnect suggests `azami task list --team TEAM-ID` to
read the Team's open Tasks.

If Herdr restarts and the Worker cannot connect the old seat to the new
foreground, ask the current coordinator to [rebind the Member's seat](#restore-a-members-seat).
For a coordinator seat, ask the owning Operator to [restore the coordinator](#restore-the-coordinators-seat).

To start a separate Team from that pane, run `azami team create` with the
registered Worker. The new Team uses the verified current conversation.
The old Team keeps its seat, Tasks, and Messages.

## Restore a Member's seat

After a session changes or a machine restarts, start the replacement agent on
the same enrolled Worker. From the current coordinator's seat, preview the
replacement candidates and copy the command for the target you verified.

```sh
azami member rebind member-2 --team 'run:example'
```

An older ordinary Claude seat may identify only its terminal. If Azami cannot
verify the conversation used when the seat was assigned, preview its replacements
and run `azami member rebind <MEMBER> <TARGET> --team <TEAM>` with the
verified TARGET from the preview.

The preview shows the old placement and each candidate's target and short
session identifier. The confirmed replacement session inherits the Member's
Role, Tasks, and access to unexpired private Messages. If the observation or
placement changes, run the preview again.

From the restored Member's seat, run the returned `azami task list` command
to continue any Tasks whose input was kept without resending. A registered
replacement Delivery has unconfirmed input at registration. The coordinator
can run the returned `azami team show` command to check its current state.

If the rebind response is lost, append `--reconcile` and the original
`--command-id` to the command with its original TARGET and immutable Team ID.
The current coordinator can inspect the recorded result without writing.

### Restore the coordinator's seat

The Operator who owns the Team can restore its coordinator on the same
enrolled Worker and target after the verified local session changes.
Use the immutable Team ID from `azami team list --operator`. This also applies
when an older ordinary Claude coordinator seat needs to be restored.

```sh
azami member rebind leader --team 'run:example' --operator
```

Verify the Node, target, and replacement session in the preview. Run the
command it prints with the selected target and a Command ID you can keep.

```sh
azami member rebind leader <TARGET> --team 'run:example' --operator --command-id 'recovery-1'
```
The new session inherits the same coordinator's management authority,
Tasks, Reports, and access to unexpired private Messages. The result
includes commands to read Tasks and Messages from the restored seat.

If the write's outcome is uncertain, inspect it with the original
Command ID and the same Operator authority. Omit the target to make the
request read-only.

```sh
azami member rebind leader --team 'run:example' --operator --command-id 'recovery-1'
```

If the preview has no verified candidate, wait for the Worker to verify
the new local session and run the preview again.

## Close and recover

```sh
azami team close --team 'run:example' --command-id close-team-1
```

The target is required even with one seat. All Tasks must be terminal and input
uncertainty resolved. For Operator use, add `--operator` and explicit scoped
targets; missing Member authority never selects an available Operator token.
Input abandonment is Operator-only and documented under
[CLI recovery](conventions/cli.md#failure-codes-and-recovery).

After an uncertain write, inspect the selected Team and keep the command ID,
content, authority and ordered selections unchanged. Do not blindly create a
new ID. Resolve uncertain writes from v0.0.2 or older development builds
using the original CLI before following the [v0.0.3 upgrade guide](operations/upgrade-v0-0-3.md).
