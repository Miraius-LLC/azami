# Agent and shell integration

Follow [Getting started](../getting-started.md) for the first-run workflow.
This document describes how the CLI, Worker, agent hooks, and Herdr picker
work together.

## One executable

Install and update a single `azami` executable. Run the central service
with `azami server start` and the Worker on a Node with
`azami worker start`. See [application boundaries](../adr/0002-layout-and-boundaries.md#application-surfaces-and-packages).

## Seating target inventory

For seats attached to a terminal adapter, the Server verifies the caller's
current seats in active Teams before `azami pane list` returns
the inventory. Ordinary Members and coordinators may see Node
and pane IDs, labels, freshness, observation eligibility and bounded seating
issues for the deployment, including unseated panes on enrolled Nodes. Labels
are intentionally shared within this deployment; this is not tenant isolation.
Treat pane labels (window names) as visible to everyone in the deployment.
Do not put secrets or names of work that should remain private in labels.
Azami does not automatically hide or redact them.
The CLI reports seating eligibility for observed windows. In JSON, use each
row's `target_id`. A seated read groups windows under
`result.contexts[].result.targets`. An unseated read uses `result.targets`.
A verified unseated window can list through its enrolled Worker. This view
covers its own Node. On Windows, it marks the window's own target
`is_self: true` when present.
The Member inventory excludes raw sessions, binding revisions, activity, credentials,
other Teams' seating and Task contents. Eligibility is observation
readiness, not permission to seat a pane.

Picker offers writes only to callers with seating authority. See
[seated Team commands](../seated-run-commands.md) for follow-on Teams and
membership changes. Use matching Server, Worker, and CLI builds.

## Provider usage limits

Provider quota notices are deferred. See the
[quota notice decision](../experiments/decisions/worker-message-delivery.md#quota-notices-after-v002)
for scope and evidence rules.

<a id="cli-skills-and-mcp"></a>

## CLI and skills

The CLI is the current interface for agents. See
[Agent-first interface](../conventions/cli.md#agent-first-interface)
for the command conventions and [Delivery receipt hooks](#delivery-receipt-hooks)
for installation and removal.

[First-run setup](#first-run-setup) offers agent skills and hooks. See the
[plugin installation and update lifecycle](../adr/0006-plugins.md#installation-and-updates).

On macOS and Linux, `azami agent create codex --team TEAM-ID --member MEMBER-ID`
opens the standard Codex TUI. Use the seated CLI in the conversation to list
Tasks and submit Results. The first verified placement stays fixed until you
exit. To reopen a saved conversation with the same Team restriction, append
`-- resume SESSION-ID`. Azami can move the existing seat after it verifies
the continuation and confirms that the old window has ended.

### Manual Tasks in an owned Codex conversation

Use a connected, enrolled Worker and [open Codex for seating](../getting-started.md#open-codex-for-seating).
Use `azami pane list` to find the ready window and `azami member add` to
seat it. In Herdr, the Formation Picker also works.

On Windows, the owned Codex launcher registers the `azami_member` MCP server
in the conversation. Ask Codex to list Tasks with `task_list` or submit a
Result with `task_result`. The coordinator reads the Result and closes the
Task and sends or reads Messages with the seated CLI.

If the list is shortened to fit a local reply, call `task_list` again with
the returned `next_cursor` as `cursor`. The next page starts after the
last returned Task. If even the first Task cannot fit, the tool reports
it as unavailable.

#### Try the installed Windows Worker

See the [Windows seating requirements](../getting-started.md#open-codex-for-seating).
This walkthrough uses the coordinator's Picker.
Use Windows 11 x64 and an Azami build from the same commit as the Server
and coordinator. When available for that build, use the
[Windows release ZIP](../release.md#release-assets). Otherwise follow
[native Windows toolchain setup](../development.md#verify-on-native-windows)
and build the same commit with `cargo build --locked --package azami`.
Put the directory containing `azami.exe`, native Herdr, and the Codex CLI
on the standard user's PATH. Compare `azami --version` across the builds
before enrolling, then sign in to Codex in that Windows account.

1. Open PowerShell in a dedicated Herdr pane and follow
   [Windows Worker setup](../getting-started.md#start-the-worker-at-sign-in-on-windows).
   Run `azami plugin install herdr`, then `azami worker restart` if the Worker
   is already running.
2. Check the managed Worker with `azami node show`. To use a foreground
   Worker instead, stop the managed Worker with `azami worker stop` before
   running `azami worker start` in the Herdr session.
3. [Open Codex for seating](../getting-started.md#open-codex-for-seating).
   On Linux or macOS, prepare a coordinator window with the Picker enabled.
   Once the Windows conversation is ready, follow
   [Create a Team from Picker](#create-a-team-from-picker) from that
   coordinator window. Assign the Windows pane to a Member Role and keep
   the Team name shown by Picker.
4. From the coordinator seat, run `azami team show TEAM_NAME` and find
   the Member ID for the Windows pane's Role. Create a Task for that Member
   and keep the returned `result.task_id`.

   ```sh
   azami --json task create --team TEAM_NAME MEMBER_ID \
     --summary 'Calculate 2 + 2.' --acceptance 'Report the sum.' \
     --command-id windows-first-task
   ```

5. The Windows pane uses manual Task pickup. In the owned conversation,
   use `azami task list` and submit the answer to
   `azami task write TASK_ID -k result` on standard input.
   The Windows owned launcher also exposes the scoped `task_list` and
   `task_result` MCP tools.
   Back in the coordinator seat, run
   `azami task read TASK_ID --history` and
   `azami task close TASK_ID`. Use `/exit` to leave the
   Windows conversation.

The seated Windows conversation also
receives ordinary Messages through the verified owner connection. A Message
starts a turn when Codex is idle or joins the current steerable turn when
Codex is working. Azami records receipt after matching evidence from that
turn. See the
[Windows acceptance checks](../../openspec/changes/support-native-windows-worker/tasks.md)
and the
[common owned-conversation checks](../../openspec/changes/archive/2026-12-27-own-member-sessions/tasks.md).

## Codex Messages during a turn

The Worker sends Codex input through App Server requests, using `turn/steer`
for Messages during an active turn on the shared server and `thread/queue/add`
for queued input. For the process-argument exposure in the v0.0.2 route,
see [ADR 0004's historical limitations](../adr/0004-delivery-and-state.md#known-limitations-in-v002).

| How you open Codex | When a Message arrives while Codex is working | Named profile | Saved conversation and seat |
| --- | --- | --- | --- |
| `azami agent create codex` | The current turn can receive it at its next model step. | The dedicated App Server rejects named profiles. | Use [managed resume](../seated-run-commands.md#resume-managed-codex-in-another-window) to reopen the same conversation and recover its seat. |
| `codex` | A verified shared daemon can accept steering. In the embedded control, both Messages arrived in the next turn. | Yes. In Codex 0.180, `--profile` selects the embedded server even without `--no-daemon`. | `codex resume THREAD_ID` reopens the conversation. Check the seat with `azami member show` after the Worker observes it. |
| `codex --no-daemon` | Messages use the queue and can wait until the next turn. Both Messages arrived there in the fixture. | Yes. | `codex --no-daemon resume THREAD_ID` reopens the conversation. Check the seat with `azami member show`. |

In the Codex 0.180.0 fixture, both managed launches and both managed
resumes received their Message in the original turn. Both profiled
resumes with and without `--no-daemon` received it in the next turn.
The matched deliveries each reached the intended conversation once.
[Launch-mode measurements](../experiments/worker/codex-active-turn-launch-modes.md).

“Accepted into the Codex queue” reports
queue acceptance for an active conversation. When the App Server has not
confirmed an active conversation, pickup stays unconfirmed until a matching
Receipt or conversation history confirms it. The prompt submission hook
confirms “Started reading.” Reconnecting the Worker preserves the first
recheck deadline for uncertain socket input. If history later confirms
that a Report reached its recipient, Azami suppresses a waiting failure
notice or requests withdrawal of an outstanding notice offer.

## Delivery receipt hooks

Run `azami hooks install` on the Worker node to register receipt handlers for
Claude Code, Codex, and Antigravity CLI on macOS and Linux. Windows
setup shows receipt hooks as unavailable. Existing hooks can still be removed.
Use `--agent codex`, `--agent claude`, or `--agent agy` to select one
provider. The default files are `~/.codex/hooks.json`,
`~/.claude/settings.json`, and `~/.gemini/config/hooks.json`. Antigravity also
uses `~/.gemini/antigravity-cli/settings.json`. With an absolute `CODEX_HOME` or
`CLAUDE_CONFIG_DIR`, Azami uses the corresponding file in that directory.
Installation preserves existing user settings and other handlers. Run it with the current Azami
after replacing or moving the executable. It updates verified Azami handlers
to that executable and leaves matching settings files untouched. A verified
Homebrew bin link or a verified absolute invocation path can remain stable
across package changes. Homebrew continues to own its package files.
A marked hook from a different installation can be updated when it names
the standard Homebrew launcher for a recognized prior release and its
command and routing match. Azami verifies the expected keg and the published
v0.0.2 executable digest without running the old binary. A pinned copy or
alternate link stays in place and produces an ownership conflict even if
its binary is identical. If a previous installation points at an
unverifiable build, or multiple
receipt handlers are present, install reports the affected settings file
without editing either provider. Review the entries and remove a stale hook
only after confirming its purpose, then repeat install. A marker alone does
not establish that the command still matches what Azami generated. Review
and trust the new hook in Codex through its normal hook controls.

Repeat `azami hooks install` in the environment used to install the original
hook. Use the original `XDG_RUNTIME_DIR` (leave it unset if it was unset
originally) and the same Codex home. If you set `CODEX_HOME` originally, use
that value again. The default Codex home is `$HOME/.codex`. A different
environment can produce a different socket or home and cause
`hook_settings_conflict` even when the existing Codex hook is unedited.
On that conflict, both provider settings files are preserved. The installed
hook continues using its recorded socket when Codex App Server starts
without the install environment.

To move the Worker socket, run `azami hooks uninstall` with the original
environment, then run `azami hooks install` with the new environment and
review the Codex hook.

For skill updates and local edits, see [bundled role skills](#bundled-role-skills).

Run `azami hooks uninstall` to remove the Azami receipt handlers and unchanged
Azami-managed Antigravity settings. Removal preserves other hooks and setting
values, including edits made after installation.
The JSON formatting and key order may change. Both commands validate the
selected files before writing any of them. They reject malformed
settings and commands whose ownership is ambiguous.
Each changed file is updated atomically. Azami's install and uninstall
commands use a persistent per-file lock to serialize their writes. If another
Azami command holds the lock, or the final comparison detects changed settings,
Azami reports `hook_settings_conflict` and preserves the contested file. Retry
after the competing update finishes. If the other provider was already updated,
the diagnostic identifies the partial result. Editors that do not use this lock
can still change a file during the update, so finish editing before running
either command.

The handler forwards the trailing Delivery frame and observed session
identifier to the local Worker. Ordinary prompts produce no report.
A missing Worker or failed local acceptance lets the prompt proceed
and may leave the Delivery outcome unknown. The hook replaces a single
private diagnostic for a framed submission that lacks acknowledgement,
when its config directory is writable. For Claude Code, check
`$CLAUDE_CONFIG_DIR/azami-hook-receipt-error.log` (defaulting to
`~/.claude/azami-hook-receipt-error.log`). For Codex, check
`$CODEX_HOME/azami-hook-receipt-error.log` (defaulting to
`~/.codex/azami-hook-receipt-error.log`). Run `azami node show`
and inspect the Worker logs. A missing acknowledgement can accompany a
saved Receipt. The diagnostic excludes the prompt, session ID and
correlation token. See
[Delivery and Report recovery](../adr/0004-delivery-and-state.md#updates-and-leases)
for saving and resending accepted evidence.

The Worker periodically checks the foreground Claude Code session.
If Claude starts a different conversation in the window,
Azami can show the replacement once its native session is verified.
Use explicit placement recovery when the new conversation has no
verified link to the seated conversation.
If the new conversation cannot be verified, check `azami node show`
and the foreground Claude window's native delivery setup. A temporary
socket outage can pause native input while an already verified,
unchanged seat continues to read and write.

## Claude Code native Delivery approval

If you run Claude Code with ordinary permission prompts, use the
standard setup. Under Claude Code's default inbound policy, a
`bypassPermissions` pane holds an incoming Azami message because the
Worker cannot attest a sender permission mode. You can approve each
Delivery in the pane or choose a different inbound policy for that
Claude Code session.
[Claude Code inbound messaging controls](https://code.claude.com/docs/en/cross-session-messaging#control-inbound-messages)

| Inbound policy for a bypass pane | Claude Code pane | `azami team show`, `azami task list --all`, and Receipts |
| --- | --- | --- |
| Default, with approval for each Delivery | An approval dialog holds the original message. Approve it once while it is visible. Claude Code drops it when the dialog expires, after five minutes by default. | The Delivery can stay pending with approval guidance while no Receipt is available. Approval can produce a matching `turn_started` Receipt. A message discarded before it reaches Claude produces no such Receipt. |
| User-selected `crossSessionInbound: accept` | An eligible inbound message reaches Claude without the approval dialog. | A Delivery can still appear pending until its Receipt arrives. For a test Delivery, check the pane for the absence of an approval dialog, then use `azami team show` or `azami task list --all` to verify a matching `turn_started` Receipt and that the pending guidance cleared. |

Check `azami team show` or the coordinator's `azami task list --all` for Receipts
for that Delivery. A socket write leaves the handoff outcome unknown
until a matching Receipt or explicit reconciliation resolves it.
Silence alone does not make resending safe.
If the input remains unresolved after the input lease and grace period,
the Server records the unknown outcome on its maintenance pass and notifies
the original sender. This preserves any Result and leaves the Task open.
Check Team status to see whether the input was settled before closing the Task.

For a hook that ran, look for `hook_receipt_intake_failed` in the Worker
diagnostics. The stage distinguishes reading the report, verifying the
session, saving the Receipt, and acknowledging it to the hook. Session and
storage failures include the Delivery ID when available. I/O failures
include the error kind. A foreground Worker logs
`hook_receipt_intake_waiting` once each time a full queue pauses intake. An
acknowledgement failure after saving leaves the evidence available for
forwarding. If no hook ran, there is no attempt to log. Check the hook
installation for the provider used by that pane.

If work is still needed, the assignee can read the open Task and report
from their verified seat. Follow [Start from a delivered Task](#start-from-a-delivered-task)
and check the original Delivery before continuing manually.
See [CLI recovery](../conventions/cli.md#failure-codes-and-recovery).

Claude Code users can choose `"crossSessionInbound": "accept"` for a
bypass pane. This is a policy for all inbound messages to the receiving
session. On Linux and macOS it can admit messages from other processes
running as the same OS user, with no documented verified-PID allowlist.
Consider it on a machine you use exclusively and where you trust the
processes running as your user. Keep per-Delivery approval or use a
standard-permission pane on shared machines.
[Claude Code inbox socket](https://code.claude.com/docs/en/cross-session-messaging#the-sessions-inbox-socket)

A launch-time `--settings` value applies to one session. The user
setting applies to all sessions that load that user configuration.
Managed settings take precedence, and project or local settings can
only make the policy stricter. Azami leaves `crossSessionInbound`
unchanged, including when it installs the Receipt hooks.
[Claude Code settings reference](https://code.claude.com/docs/en/settings-reference#crosssessioninbound)

In a Linux comparison with Claude Code 2.1.345, a bypass pane with
launch-time `crossSessionInbound: accept` received one input and produced a
matching `turn_started` Receipt. A bypass pane using the default policy held
its Delivery. Neither case changed user settings.

## Claude Code native input on macOS

In an ordinary terminal, the Worker identifies the foreground Claude Code
process. In a Herdr pane, Herdr's Claude Code integration must report the
native session. The Worker and Claude Code must run as the same OS user.
Claude Code must expose its PID-named session socket in the provider's
default private socket directory, owned by that user. The Worker selects the
one eligible socket in the foreground process group. Claude may share that
group with MCP or language server processes. Those processes can come and go
as long as the same verified Claude session remains the sole socket candidate.
Missing and multiple sockets have distinct deferral reasons. A socket with
invalid ownership or permissions also defers delivery, even if a separate
socket passes those checks.

Setting `XDG_RUNTIME_DIR` on Claude Code can move its socket outside that
directory on macOS. Pass a custom Worker runtime directory to the
Receipt hook only when Claude needs the default socket location.

On Linux and macOS, the Worker compares the Claude process's own PID
registration with the seated session and socket before routing and
again before writing input. After restarting Claude in a reused pane,
a stale Herdr session or missing registration can cause a deferral.
Use `azami pane list --json` to inspect currently eligible targets before
selecting one. macOS also rechecks process start
time and socket peer identity before writing input.

Claude Code can queue a peer Message while it is working. For an offer
returned after an uncertain handoff, the Worker checks the original
delivery reference in Claude's queue and conversation records. Queue
evidence establishes that Claude accepted the Message. A start Receipt
provides evidence that the recipient started processing it. Without
matching evidence, Azami keeps the outcome unknown and avoids a second
submission. The sender can check the latest outcome with `azami message list`.

Claude Code drops input when its queue is full or input arrives too quickly,
although its socket accepted the write. Azami therefore keeps Messages,
Reports, and notices waiting when a conversation has 30 unread inputs, and
spaces them out after a burst of 25. Tasks and cancellations wait at 45 unread.
Waiting input is handed off in order as Claude Code reads. The limits are in
the [Claude Code definition](../../packages/agent-runtime/definitions/claude-code.toml).
A Task can therefore arrive before Messages sent earlier, so put what it depends
on in the Task body.

If Azami sees no start for 30 minutes, it hands off one more waiting input to
find out whether the window reads again. It does not do so while the terminal
reports an open question. Ordinary windows report none, so a question left open
there for about 10 hours starts losing one input every 30 minutes. Its sender is
notified when the conversation ends.

Messages, Reports, and Tasks go first because their loss is reported to a sender.
A notice from Azami or a cancellation is used only after 60 minutes, when nothing
else was handed off. Nobody is notified if Claude Code drops one of those.

If the Server refuses to bind or begin a specific delivery, the Worker logs
the delivery ID, kind, and reason and keeps serving other windows. The
Server retains the outcome and determines what happens to the delivery.
Authentication failures, Worker generation changes, and disconnects
still apply to the entire connection.

## Claude conversation branches and seats

On a supported Claude Code foreground session, Azami can move a seat
to a verified continuation when it receives a qualifying prompt.
An Azami Task, Message, or seat-move notice retains its own Delivery
and Receipt. Known Claude background completion notifications leave
the seat where it is. An automatic plaintext submission that looks like
user or peer input can move the seat. Until another qualifying prompt
moves it again, the new placement can receive Deliveries and exercise
the Member's authority. Moving the seat again leaves those Deliveries
and operations in place.

Run `azami hooks install` to add the Claude session hooks. With Herdr,
a startup, resume, or fork hook lets the Worker check that pane for the
new conversation immediately. The usual periodic observation still
covers a missing or delayed report. The `/clear` hook verifies the
transition for a subsequent qualifying prompt in that session.

A move keeps each Member and Role. If a different Member already
occupies the destination in a Team, Azami leaves that Team's seat in
place and alerts its coordinator. A postponed or uncertain native
input may still belong to the original Delivery. Check the Team's
Delivery history before taking another action.

Detached Claude runtimes opened through background mode or `attach`
cannot claim seats. For a runtime without eligible foreground
observations, use the existing seat recovery procedure. To disable
Claude's background agent view for a foreground-only setup, set
`disableAgentView` in Claude Code's user settings. Azami still checks
foreground attachment before using a prompt.
[Restore a Member's seat](../seated-run-commands.md#restore-a-members-seat).


## Start Codex with a dedicated App Server

[Open Codex for seating](../getting-started.md#open-codex-for-seating).
On macOS and Linux, `azami agent create codex` opens the standard Codex
interface with a private App Server and closes the listener with the session.
Codex handles input, paste, cancellation, and approvals in its own interface.
To use a named profile with Codex 0.180, open it with plain `codex --profile NAME`.
That window can still be seated and receive Messages. The managed launcher
rejects the profile option before starting Codex because Codex App Server
does not accept named profiles. A profiled window can still take a seat
and receive queued Messages in a later turn.
From the seated conversation, use `azami task list` and
`azami task write TASK_ID --kind result`.

Pass explicit overrides after the separator, for example
`azami agent create codex -- -c 'model_reasoning_effort="high"'`.
On resume, the saved conversation keeps its approval policy and sandbox.
Codex 0.180 rejects requests to change those permissions during a remote
resume. To change them for that conversation, open it directly in Codex.

Append `-- resume THREAD_ID` to reopen a saved conversation. The enrolled
Worker verifies the unique current conversation on the listener before
offering it for seating. The same listener receives the first Task even
before a human prompt. The interface remains available while Azami verifies
the conversation. In Herdr, a verified window that is eligible for a Member
seat can be selected before it has a conversation.
If the window is unavailable, check `azami node show` and the
[seating requirements](../getting-started.md#open-codex-for-seating).

If the App Server fails, Azami restores the terminal and reports the failed
stage, exit status, and the path if it saves a private diagnostic file. Check
the diagnostic when available and the Codex configuration before relaunching.
The file can contain sensitive configuration. Azami keeps only the latest
failed launch's diagnostic per user and discards the temporary log on normal exit.
When the Codex job is suspended, Azami restores the shell's terminal modes.
Use `fg` to resume the same job in an interactive shell with job control.

## Start a fresh Claude Code conversation in the same terminal

From an interactive terminal on macOS or Linux, start Claude Code with
`azami agent create claude`. Claude Code uses the current directory and
its normal settings and saved history.

When the person exits Claude Code, Azami keeps the terminal open. After
the current Member has finished all Tasks and Delivery input is settled,
the seated coordinator can run `azami member move MEMBER --fresh`.
Use `--team TEAM` to select among multiple seats. Once the Worker verifies
the new conversation, a new Member takes the same Role. Check the command's
result for the new Member ID before assigning more work.

If the result is pending or a response is lost, use
`azami member move MEMBER --fresh --command-id ID --team TEAM` to inspect the
original operation. This lookup leaves the terminal and Delivery alone.
If the restart finishes without seating a new conversation, the old
placement remains. Inspect the terminal and use `azami team show TEAM`
to check the placement before changing it.

## Shell startup and completion

`azami setup` leaves shell startup files untouched. Command help is available
from `azami --help` and each command's `--help`.

## First-run setup

Use `azami setup` to select local integrations. See [Getting started](../getting-started.md)
for the full flow, or the [CLI conventions](../conventions/cli.md#installation-and-updates)
for non-interactive setup.

## Herdr Formation picker

Picker opens in a centered Herdr popup and prepares initial seating from the Server's
Worker observations. The window list shows seat names separately from Roles
when there is room. Teams groups authorized Teams by the coordinator's
machine. Settings shows the local machine name, Worker state and login
policy, the running and selected builds when they differ, and the
installed agent Hooks and skills. It also points to the full read-only
reports in `azami config show` and `azami node show`.
Enable Picker with `azami setup` or `azami plugin install herdr`.
See the [Herdr integration guide](../../plugins/herdr/README.md).
The plugin supplies the popup and its controls. The executable verifies
the source and selected seats before it submits a change or looks up an
earlier submission.

With the manifest linked, open a workspace and select the source pane.
Run `herdr plugin action invoke azami.open` in that context. Use the Left and
Right arrow keys to switch views while the window list is focused.
Escape backs out of editing and review or closes the popup. An optional
shortcut can bind the `azami.open` plugin action to any unused Herdr key.

The picker is for human operation. Register the Node with
`azami node add SERVER` under the account that runs Herdr and use the same
HTTPS origin in Herdr's effective Azami configuration. Reopen the picker
after enrollment. Opening the picker only reads data available to the
registered Node and the verified seat. A person confirms writes inside
the screen. An agent can open Picker. Leave its pane selection, review,
and confirmation to the person using the screen.

### Create a Team from Picker

Open Picker from an agent window or a shell on a machine with an active
Worker enrollment. The default list
shows windows in the same workspace and repository, including linked
worktrees, in tab order. Press L to cycle through other locations and R
to refresh activity and available seats. **Turn complete** marks a finished
response and is distinct from **idle**. An eligible Codex window can take
a Member seat before its first conversation. Choose the coordinator from
a window with a verified conversation. Picker refreshes unresolved rows
while preserving your choices and focus. When the Worker can verify readiness
from the App Server, it requests a fresh window list without waiting for the
periodic refresh. Periodic discovery also covers windows without that signal.

Wait for the window list to finish loading before pressing C or Space.
Press N to name a new Team. An eligible opening window is selected as
coordinator by default. Use Up and Down to focus a verified vacant window
and press C to select it as coordinator. Press Space on another eligible,
vacant window to mark it as a Member. A shell cannot take a seat. Tab
moves to the action frame. Select **Confirm** and press Enter to review the
selection, then Enter to create the Team. If Picker cannot check the selected
windows in time, it creates no Team and keeps the review open. Press Enter to
try again or R to return to a refreshed list with your choices kept.

If the invoking directory has a valid `formation.toml`, Picker preselects it.
Press F to choose another [Formation TOML](../formation-file.md#minimal-example)
or clear the path to use the default Formation. With a selected file,
Space cycles through its non-coordinator Roles for the focused window. After
creation, Picker shows the Team name without the full Team ID. If the
creation outcome is unknown, press Enter while the popup is open to check
the original submission. After closing a successful result, use the Team
name with `azami team show`.

Picker sends the committed initial seats as one Message to the selected
coordinator, including when the opening window is a shell.
An existing coordinator can use the same list to add windows, remove seats,
or exchange Roles with a seated Member. The draft marks each change until you
confirm it. Seats in other places appear at the end of the list. Seats with
unfinished Tasks cannot be removed or promoted. Member IDs survive a Role
exchange. Each participant in a Role exchange receives their new Role and
the matching skill command. When the plan only adds Members, the notice
lists the added seats and goes to the coordinator. Creating a Team or
adding Members sends no input to their windows. The first verified
conversation in a selected Member window attaches to the existing seat.
See [first delivery to a Codex pane](../../plugins/herdr/README.md#create-a-team)
for readiness and confirmation before that conversation starts.
If an addition was applied before a later change failed, the review shows
the completed addition. R refreshes the seats and retains unaffected pending
marks. If the reply is lost, Enter checks the outcome of the same change.

To disband the Team, press Tab, select **Disband Team** with Left or Right,
then press Enter. The closure review shows any unfinished work. Disbanding
clears seats and keeps the windows open. Press Enter on the review to
disband. If the reply is lost, press Enter again to check the original closure.
You can open Picker again to form another Team.

Formation notices use the Team's recorded communication language. Set
`language.communication` before creating a Team to choose its language
independently of the Picker or CLI display. Earlier Teams without a recorded
language use the caller's display language. An unavailable translation
falls back to English.

Press R on the result screen to check Message delivery. For a queued or
unconfirmed formation notice, Picker directs you to `azami message list`.
A failed delivery leaves the Team and its seats in place. The coordinator
can read `azami skills read coordinator` directly.

### Auto Title coexistence

The picker leaves existing pane labels intact. To keep Auto Title's tab
and workspace updates while suppressing its pane renames, configure
`HERDR_AUTO_TITLE_PANES=false` in Auto Title's environment.

## Start from a delivered Task

Run the delivered `task list --json` command to check scope and acceptance
from your verified seat. Read `azami skills read member` for reporting and
Message handling. The [first Task walkthrough](../getting-started.md#create-a-team-and-finish-a-task)
shows both sides of the exchange. The Worker and agent hooks record Delivery
Receipts automatically.

## Bundled role skills

`azami skills read member` or `azami skills read coordinator` prints the bundled
English instructions offline. Omit the role to read both. `azami skills install`
installs short entry points that read instructions from the current executable.
Use `azami skills show` to compare installed and bundled entry-point revisions.

Install detects Codex or Claude Code from an executable on PATH or its personal
configuration directory. Select explicitly with `--agent codex` or `--agent claude`
when neither is detected. Each selected provider receives both roles in independent
regular directories under `~/.agents/skills` (Codex) or `~/.claude/skills` (Claude).
The preview shows the destinations before installation. No provider settings,
credentials, hooks, server, or Worker are configured.

Use `/azami-member` or `/azami-coordinator` in Claude Code, or `$azami-member` or
`$azami-coordinator` in Codex, explicitly after checking your assigned role. The
skills request responses in your language; command names remain unchanged.
Create an initial Team from a verified window on a registered Node.
Never look for, request, display or transfer credentials. Reinvoke the role
or reread `skills read` after losing context or conversation compaction.

Run `azami skills install` once to replace unchanged full role files with entry
points. Later binary updates supply new instructions on the next read. To use an
entry point in place of an edited skill, move the edited directory aside before
installing. Uninstall preserves foreign and edited files. Open a fresh session
to clear previously loaded instructions.

Codex rules come from `$CODEX_HOME/config.toml`, or `~/.codex/config.toml` by
default. Azami reads that file, including a symlink to a regular file, and
installs in `~/.agents/skills`.
If skill setup reports that `CODEX_HOME` cannot be used, point it to the
existing Codex directory you want to use, or unset it to use the default.
Check the resulting layout with `azami skills show`.
Automatic installation skips disabled Codex role skills, warns with the
effective rule's file and line, and continues with the other selected skills.
It excludes legacy Codex copies of skipped roles from duplicate checks.
An explicit Codex install still refuses if a role is disabled.
Custom CLAUDE_CONFIG_DIR, linked roots/files, legacy same-name entries
and current-workspace shadowing are rejected for the selected providers before
installation. Checks cover their standard personal roots and the current
directory's ancestors through the repository
root, not every future workspace or cloud distribution. Use separate standard
folders or `skills read`; check the menu once in the intended fresh provider session.
Mutations lock each selected root and recheck hashes. Finish manual editing before
updating because editors do not participate in the lock. Updates and uninstall
rename the whole installed directory into
`~/.azami-skill-backups/<agent>-<skill>-unix-ms-<timestamp>-<random>/previous`,
outside provider discovery. The timestamp is UTC Unix milliseconds.
Edits detected in the renamed directory keep it out of cleanup. Changed parents stop
the operation. Skill locations on a different disk/filesystem from HOME backups
are unsupported: rename fails without deleting files or falling back to copying.
Keep both locations on the same filesystem, or read `azami skills read` instead.

Replacement files and their ownership manifest are staged together under `new`
in that same unique directory, then published with one rename. Interrupted staging
with material is left untouched. After a successful install, Azami removes completed
backups for the selected skills only when the backup contains just `previous`
and its ownership manifest and both files match a known bundled revision.
Azami moves each candidate aside before checking it again. If the contents
changed, it restores the backup or reports where it was retained. Finish editing
before running install, including through files already open in an editor.
This also removes the temporary `previous` of a successful stock update.
Status and JSON output include remaining `retained_paths` and omit older empty
directories. Legacy staging remnants
are preserved with instructions to inspect and move them aside. Default uninstall
selects providers with installed ownership records, even without their executable.

The bundled skills use the current Team and Task commands and expect a verified
Member seat for seated operations. Filesystem and CLI checks cover installation
and command discovery. Use separate disposable-provider trials for provider
discovery, explicit activation, and seated workflow acceptance.

## Automatic recovery of deferred Task handoffs

For a compatible server and Worker, transient pre-input deferrals (capacity,
Worker availability, observation and a temporarily missing native endpoint)
are checked automatically. The original Task stays open. Each actual retry
has a new Delivery ID linked to the original Task Delivery. The Worker retries
automatically through the existing native Codex queue or Claude Code socket.
Readiness checks do not enqueue or submit text. If the Worker verifies
the same window and conversation on its existing connection, a Task waiting
for observation can be checked before its next scheduled retry.

Use `azami team show <team> --json` or the corresponding
`azami task list --all --json` to inspect `delivery_recovery`.
Waiting, retrying, recovered, blocked and uncertain are distinct. A Task that
waits for a working Antigravity window has the reason `agent_working` and
arrives when the agent is free. `observation_unavailable` means that Azami
cannot see the window. The original
`deferred_deliveries` count is historical; current recovery counts are separate.
A recorded handoff does not imply a turn-start Receipt. The Task history preserves
the original deferrals and later state changes. Follow its pagination cursor for
all notices. Team status JSON sets `recovery_details_in_task_list` when recovery
details exceed its summary limit.

A payload that is too large, an invalid original frame or a changed conversation
blocks automatic recovery. Inspect the cause and use the existing Task in
`azami task list` when appropriate. Report progress promptly if continuing
manually so recovery stops before another input admission. Already admitted
input cannot be recalled.
An unknown input outcome remains unconfirmed: do not resend or switch routes
because a Receipt is absent. Existing approval/reconciliation guidance applies.

Only changed check outcomes, definitive non-submission evidence and successor
links enter the Ledger. Next-check times are live scheduler estimates and may
be absent during reconnect or restart; restart rebuilds conservative backoff.
Old Workers receive no recovery checks. Old Ledger readers block activation of
new recovery Events and cannot read a database after unsupported kinds activate;
roll back only to a server that understands the activated Event versions.
