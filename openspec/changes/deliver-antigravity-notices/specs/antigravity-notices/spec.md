## ADDED Requirements

### Requirement: Configure shared attachment with consent

Azami setup SHALL offer the shared server setting and a silent title
callback only for absent settings. It SHALL install the PreInvocation
delivery hook with the title option. A standalone hooks install SHALL
modify Antigravity settings only when explicitly targeting Antigravity.
Azami SHALL preserve status lines and existing values and remove only
unchanged values it wrote. Azami SHALL leave user receivers and shared
servers running under the user's control.

#### Scenario: Use an ordinary terminal after setup

- **WHEN** a user agrees to enable an absent shared server setting
- **THEN** setup writes `sharedServer: "auto-start"`
- **AND** setup explains how to reopen with `agy` after an applied step completes the launch settings

#### Scenario: The title callback is missing

- **WHEN** the saved shared server mode is enabled and the title callback is absent
- **THEN** setup directs the user to rerun Antigravity setup and select the title callback and delivery hook option

#### Scenario: Only the delivery hook is missing

- **WHEN** the saved shared server mode and title callback are configured but the delivery hook is absent
- **THEN** setup directs the user to install the Antigravity delivery hook explicitly

#### Scenario: Existing user settings

- **WHEN** the shared server or title already has a value
- **THEN** setup leaves that value unchanged and gives applicable guidance

#### Scenario: Identify a conversation without changing a custom status line

- **WHEN** the user keeps a custom status line and agrees to add a callback to an absent `title` setting
- **THEN** setup adds a silent title callback and preserves the status line
- **AND** the callback reports the foreground conversation, including after an idle switch
- **AND** uninstall removes the added callback only while its setting is unchanged

#### Scenario: The terminal title already has a user setting

- **WHEN** the terminal title has a user setting
- **THEN** setup preserves the title and status line and explains how to make the title setting available

### Requirement: Seat a verified shared Antigravity window

Azami SHALL offer ordinary Antigravity windows in the pane list and use
the same eligibility rules in `azami member add` and the Herdr Picker.
Eligibility SHALL require a same-user current receiver window, receiver
process generation and a verified live connection to the shared server's
current generation. Delivery SHALL also require the current verified
conversation and the admitted placement and offer.

#### Scenario: The shared window is verified before the conversation

- **WHEN** an authorized caller explicitly selects a shared receiver window with unresolved conversation identity
- **THEN** Azami can seat the window and keep work recorded while waiting for its first verified conversation
- **AND** Azami sends no notice while conversation identity is unresolved

#### Scenario: An idle window has no model quota left

- **WHEN** the title callback reports an idle turn and no remaining quota for the current model before its reset time
- **THEN** Team status shows the seat's activity as `quota_exhausted`, and the seat receives work like any other idle seat
- **AND** the activity returns to `idle` after the reset time without another callback
- **AND** a working turn, a missing or unfamiliar quota value, or another model's exhausted quota leaves the activity unchanged

#### Scenario: An embedded or detached window is visible

- **WHEN** an Antigravity window has no verified live shared attachment
- **THEN** Azami shows the window and explains why it cannot receive work and how to reopen the same conversation
- **AND** the window is ineligible for a new seat and causes no notice sender to launch

#### Scenario: A shared daemon starts a command for a seated conversation

- **WHEN** a Member command originates from a verified same-user shared Antigravity daemon
- **THEN** Azami uses the tool's conversation hint, or its root conversation for a subagent, to find exactly one current receiver attached to that daemon
- **AND** it verifies the receiver's foreground process generation, matching title observation newer than the daemon, live attachment and current Member placement
- **AND** it repeats the receiver verification before exchanging Member credentials

#### Scenario: A command starts before its window reports the conversation

- **WHEN** a conversation's command runs while a foreground receiver attached to the same daemon has not reported any conversation
- **THEN** Azami waits within the existing preparation deadline for a receiver to report that exact conversation
- **AND** an unreported receiver never authorizes the command, even when it is the only one
- **AND** if no conversation is reported in time, the refusal says that the command is safe to retry
- **AND** a missing title observation, or a receiver that reports a different conversation, causes an immediate refusal

#### Scenario: The shared daemon caller cannot be matched

- **WHEN** the hint is missing, the current receiver cannot be verified, or more than one receiver matches
- **THEN** Azami refuses the command with its existing missing-window diagnostic
- **AND** inherited terminal adapter metadata does not authorize a seat

#### Scenario: Another agent runs inside an Antigravity tool

- **WHEN** a Member command's nearest agent process is Claude Code or Codex, and that agent started inside an Antigravity window or tool
- **THEN** Azami uses only the nearest agent's own seat evidence and refuses the command when that evidence is missing
- **AND** the Antigravity window's seat and inherited terminal metadata do not authorize the command

#### Scenario: A seated agent inherits an Antigravity conversation variable

- **WHEN** a seated Claude Code or Codex window was opened from a terminal or host that an Antigravity tool started
- **THEN** its Member commands use that window's own verified seat
- **AND** the inherited conversation variable neither selects a seat nor blocks the command

### Requirement: Deliver a reference without terminal keys

Azami SHALL use a reference-only startup notice for the matched
conversation. It SHALL send no terminal keys and put no work body in
arguments. It SHALL retain the original delivery identity through possible
submission, crash and reconciliation.

Task, Report, and delivery-failure startup notices SHALL use the registered
Delivery reference. A full Task ID, including one derived from a caller-supplied
command ID, belongs in the matching hook response.

#### Scenario: Approval or an unsent draft is present

- **WHEN** a notice is admitted while approval is pending or a draft is present
- **THEN** the notice leaves the approval and draft intact
- **AND** queue acceptance alone does not establish start

#### Scenario: The notice starts a turn

- **WHEN** the exact notice starts its first top-level invocation in the verified receiving conversation and the original placement still matches
- **THEN** the Worker returns the original offer's Message, Task or Report through the provider hook once
- **AND** once the Worker takes the response, expiration or cancellation cannot retract it while the hook relay writes it
- **AND** Azami records the existing start Receipt only after the conversation history records the matching injected body
- **AND** the hook does not grant access to another offer or conversation

#### Scenario: More work is recorded while a notice is outstanding

- **WHEN** another item is recorded for a conversation whose earlier notice is outstanding or whose receiver is not verified idle
- **THEN** Azami keeps the new item waiting without launching another notice sender for that conversation
- **AND** the sender sees a Message as waiting with no delivery problem, and receives no failure notice for it
- **WHEN** the outstanding notice is resolved and the current receiver is verified idle
- **THEN** Azami can admit the next eligible notice

#### Scenario: A Task waits for a working window

- **WHEN** a Task waits because its assigned conversation is observed working in a window of a shared agent server
- **THEN** the Task list and the Team view say that the agent is working and that the Task arrives automatically
- **AND** their recovery entry does not ask the reader to check the Worker or the pane observation
- **WHEN** that conversation is not observed in its recorded window
- **THEN** both views keep the unavailable observation as the reason and show how to check it
- **AND** the reply that creates a Task names both possible causes, because it cannot tell them apart

#### Scenario: The callback that ends a turn is lost

- **WHEN** a window last reported work more than 60 seconds ago without a pending tool approval
- **AND** the public status of the connected server, matched by PID and address, reports no active turns
- **THEN** Azami treats the window as idle and delivers each waiting item once
- **AND** asks each server at most once per minute
- **AND** keeps the window busy when the server reports an active turn, its status cannot be read, the last callback showed a pending approval, or a newer callback arrives during the check

#### Scenario: The notice expires without confirmed start

- **WHEN** after the deadline a fresh observation shows that the same conversation is idle in the verified receiving window, including when it has moved to another window, and start is still unconfirmed
- **THEN** Azami leaves its start unconfirmed and invalidates its hook response before admitting another notice, including when the original history is missing or was replaced
- **AND** a late hook cannot retrieve the expired body or create new start evidence

#### Scenario: A Task notice expires before its body is taken

- **WHEN** the deadline passes and the Worker confirms that no hook took the admitted Task's body
- **THEN** Azami records that the Task was not submitted and keeps it waiting
- **AND** offers the Task again when the receiver is next verified idle, within the limit on untaken notices
- **AND** a late hook for the expired notice receives no body

#### Scenario: No hook ever takes a Task's body

- **WHEN** three notices for the same Task and seat have each passed their deadline without any hook taking the body, including when the Worker was replaced between them
- **THEN** Azami records the third as not submitted, sends no further notice for that Task to that seat, and shows the delivery as blocked in the Task list and the Team view
- **AND** notifies the coordinator that the Task has not reached the assignee and what to do next, once for each seat where it stops, even if an earlier notice about the Task was offered or delivered
- **AND** an attempt that ended before its notice was sent, such as a refusal from a busy receiver or a deadline that passed first, does not count
- **AND** a Task created again by the coordinator, or a seat that moved to another window, starts a new count and can start once

#### Scenario: The connection changes before a Task notice expires

- **WHEN** the Worker reconnects or the server restarts while an admitted Task's body is untaken, and the same Worker process confirms at the deadline that no hook took it
- **THEN** the Worker reports the original admission and its connection generation on the current connection
- **AND** Azami accepts the report only when the authenticated Node, Delivery, admission and admitting generation all match, and no other outcome is recorded
- **AND** offers the Task again when the receiver is next verified idle, within the limit on untaken notices
- **AND** if the report does not succeed within one further delivery deadline, the Worker stops trying and records a diagnostic

#### Scenario: The Worker stops in order before a Task notice expires

- **WHEN** the Worker is asked to stop, as `azami worker restart` does, while it holds an admitted Task's untaken body
- **THEN** the Worker finishes the delivery in flight, withdraws the body so that no later hook receives it, and reports the original admission before its connection closes
- **AND** the replacement Worker offers the Task again when the receiver is next verified idle, within the limit on untaken notices
- **AND** a body that a hook already took keeps its own outcome
- **AND** the Worker spends at most two seconds on the report and none after seven seconds from the stop request, and an unfinished report leaves the input unconfirmed

#### Scenario: The window closes while a Task notice is untaken

- **WHEN** the conversation opens in another window before the notice's deadline
- **THEN** the Worker reports the untaken Task as not submitted when it releases the old window's notice
- **AND** the Task waits for its seat and starts once in the window where the seat follows the conversation or the coordinator moves it

#### Scenario: A notice's sender is still starting at the deadline

- **WHEN** a notice's deadline passes before its sender submits it, and no hook took the body
- **THEN** the Worker ends the sender before it reports a Task as not submitted, so the expired notice cannot arrive beside a later one
- **AND** a sender whose notice had its body taken before the deadline is left to finish

#### Scenario: The Worker process ends abruptly before a Task notice expires

- **WHEN** the Worker process that held an admitted Task's body ends without withdrawing it, before anyone confirms whether a hook took it
- **THEN** Azami keeps the Task's input unconfirmed after its lease and does not offer it again

#### Scenario: No status callback follows an expired notice

- **WHEN** the receiver still reports the same conversation as idle one further delivery deadline after the notice expired, and no newer status callback has arrived
- **THEN** the expired notice stops holding new work for that conversation
- **AND** its start stays unconfirmed

#### Scenario: The hook result is lost

- **WHEN** the hook result might have been returned but there is no matching body in the conversation history
- **THEN** Azami keeps delivery unconfirmed and reconciles against the same original Delivery without returning the body again
- **AND** if the matching body and correlation annotation are later observed in that conversation, Azami records the existing start Receipt without returning the body again
- **AND** if that evidence never appears, Azami preserves the sender's existing start-unconfirmed notice

#### Scenario: A later invocation follows Worker replacement or reconnection

- **WHEN** the verified daemon sends a later top-level invocation for the exact notice in the original conversation
- **THEN** Azami can recover the original start Receipt from the correlated input in that conversation's history
- **AND** correlated read guidance can establish start for a reference-only Task or Report
- **AND** Azami returns no body and reuses the original receipt identity

#### Scenario: The Worker stops before recording a verified start

- **WHEN** the Worker has verified the correlated start in conversation history and saved its Receipt locally, then stops before the Server records it
- **THEN** the replacement Worker submits the saved Receipt for the original Delivery
- **AND** recovery requires no further invocation or input to that conversation

#### Scenario: Only the reference fits

- **WHEN** the body is too large for the provider's hook response
- **THEN** Azami returns the existing read guidance through the matching hook without returning a partial body
- **AND** the correlated guidance in conversation history establishes that the reference turn started

#### Scenario: The original sender uses Antigravity

- **WHEN** Azami records a start-unconfirmed Message notification or a Task non-delivery notification for an Antigravity sender
- **THEN** the matching first invocation receives the existing notification once through the same hook path

#### Scenario: The receiver switches or loses its shared connection

- **WHEN** fresh verification cannot match the receiving window, shared connection and conversation before submission
- **THEN** Azami leaves the work recorded and starts no sender
- **AND** after possible submission it reconciles the original attempt without sending the notice again or redirecting it

#### Scenario: Shared server discovery changes

- **WHEN** the provider's public server status is unavailable or identifies a different daemon before the sender launches
- **THEN** Azami leaves the work recorded and starts no sender
- **WHEN** discovery changes after that check and a different daemon receives the reference
- **THEN** the hook returns no body and Azami keeps the original delivery unconfirmed

#### Scenario: The user reopens after loss of the shared server

- **WHEN** a seated Antigravity window stays open after losing its shared server
- **THEN** the pane list and Picker explain the lost connection and tell the user to reopen the same conversation with `agy`
- **AND** Azami keeps the Message waiting without launching a sender or starting a shared server
- **WHEN** the user reopens the conversation and Azami verifies its current attachment and original placement
- **THEN** a waiting Message that was never submitted is delivered to that conversation once
