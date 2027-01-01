# formation-run-lifecycle Specification

## Purpose

Preserve Task and Delivery evidence when a verified coordinator records an unresolved input outcome.

## Requirements

### Requirement: Settle expired unknown Delivery input automatically

After the admitted input lease and grace period elapse, the Server SHALL
record any still-unknown outcome once for that Delivery without an operator
or Member command. The Server SHALL expose the outcome for Task input in
Task and Team status under the existing visibility rules. For Message
input, it SHALL notify the original sender through the existing Delivery
notice path.

#### Scenario: The Server settles an expired admission without a caller

- **WHEN** the lease and grace have elapsed and an admitted Task Delivery still has neither confirmed input nor confirmed non-submission
- **THEN** the Server records an unknown outcome attributable to the Server and linked to the original admission
- **AND** Task and Team status show the outcome to authorized callers
- **AND** the Server queues no notice for that expiry, keeps the Task and Team states, creates no Receipt, and grants no new input attempt

#### Scenario: The Server settles expired Message input

- **WHEN** the lease and grace have elapsed and admitted Message input still has neither confirmed input nor confirmed non-submission
- **THEN** the Server records the unknown outcome and queues one notice for the original sender under the existing visibility rules

#### Scenario: A previous version queued a Task expiry notice

- **WHEN** direct delivery reads a waiting notice for automatic Task input expiry written by a previous version
- **THEN** the Server excludes the notice from direct delivery and retains its Ledger evidence

#### Scenario: Wait for the lease and grace

- **WHEN** either period has yet to elapse, including across Server restart
- **THEN** the Server leaves the admission unresolved and queues no expiry notice

#### Scenario: Known evidence and settlement race

- **WHEN** a matching Receipt or confirmed non-submission commits first
- **THEN** the Server preserves that evidence and records no unknown outcome for that admission
- **AND** when settlement commits first, the Server still accepts a matching late Receipt as evidence, including after Team end
- **AND** repeated settlement and Receipt processing preserve one recorded settlement, at most one Message expiry notice, and authorize no new input based on the unknown outcome

#### Scenario: Guide a sender or coordinator inspecting an unresolved Delivery

- **WHEN** an authorized caller inspects a Delivery or a lifecycle command reports unresolved input
- **THEN** the CLI gives the known status and explains that the Server settles expired unknown input automatically
- **AND** the CLI offers no manual input-abandonment command

### Requirement: Acknowledge committed closure and seating

The Server SHALL return a committed Team close or seating plan without waiting for direct delivery withdrawal or dispatch.

#### Scenario: An unrelated Node cannot dispatch

- **WHEN** Team closure or a seating plan commits while another Node's delivery gate is held
- **THEN** the reply confirms the Ledger write while cleanup remains pending
- **AND** a subsequent direct claim cannot use a retired placement

#### Scenario: Cleanup encounters a replacement seat in the same window

- **WHEN** a replacement seat has a direct offer by the time deferred withdrawal runs
- **THEN** withdrawal leaves that offer alone
- **AND** an offer issued before the commit may still reach the old window until its withdrawal arrives

#### Scenario: The Server restarts before cleanup

- **WHEN** a Worker subscribes after Server restart
- **THEN** new offers use the committed placement state

### Requirement: Create a Team by name from a verified window

The CLI SHALL accept `azami team create NAME` from a verified vacant window on an enrolled Node, supplying a Formation whose ID is `NAME` and whose sole Role and coordinator is `lead` with Member ID `lead`. A caller whose terminal or conversation can no longer be verified SHALL be refused. Team name grammar and active-name uniqueness follow [`team-names`](../team-names/spec.md).

#### Scenario: Create a Team from an ordinary terminal

- **WHEN** an unseated caller in an ordinary agent terminal invokes `team create example` and the enrolled Worker's current observation confirms that terminal and conversation
- **THEN** the caller can create the Team and take its coordinator seat
- **AND** a caller whose terminal or conversation can no longer be verified is refused and cannot create a Team

#### Scenario: Create without a pane label

- **WHEN** the caller supplies a name without a Formation or seats
- **THEN** the CLI uses the caller's exact verified window and conversation even if the label is absent or shared
- **AND** successful output shows how to add a Role and seat with `member add --new-role`

#### Scenario: Use an explicit Formation without a coordinator seat

- **WHEN** a Formation file is supplied without an explicit coordinator seat
- **THEN** the CLI selects the exact verified caller window for the Formation's coordinator

#### Scenario: Report a creation that used an explicit Formation

- **WHEN** creation with a Formation file succeeds
- **THEN** the CLI reports the created Team without suggesting a Role to create

#### Scenario: Give explicit seats without a Formation

- **WHEN** the caller supplies `--seat` without `--formation`
- **THEN** the CLI refuses the invocation and shows `azami member add --help`

#### Scenario: Retry after losing the creation response

- **WHEN** the CLI retries the same intent with the original Command ID
- **THEN** the existing lookup returns the original Team without creating another

#### Scenario: Create from an already seated window

- **WHEN** the caller gives only a name and seat discovery returns one or more active seats for the verified window
- **THEN** the CLI refuses the invocation and identifies the Teams and Roles in the diagnostic
- **AND** the diagnostic directs the caller to run the same command in a new, unseated window

#### Scenario: Create after the window's only Team has closed

- **WHEN** the caller gives only a name and the verified window has no remaining active seat
- **THEN** the CLI can create a Team and seat that window as its coordinator

#### Scenario: Create an explicit follow-on from an already seated window

- **WHEN** the verified caller has a source seat and specifies the Formation and initial seats
- **THEN** the existing follow-on authority and Formation checks still apply

### Requirement: Distinguish enrolled creation authority from source readiness

A caller at a verified vacant target on an enrolled Node SHALL be able to
create a Team with their current target as coordinator using the enrolled
Worker credential. A missing current source observation after successful
Worker authentication SHALL be distinguishable from a confirmed rejection
of the proposed source or seats.

#### Scenario: A registered Node creates its first Team

- **WHEN** the caller supplies no source Team and the enrolled Worker observes the exact vacant source and proposed coordinator target
- **THEN** creation succeeds with Worker authority and records the Team and its initial seating once
- **AND** repeating the same Command ID and intent returns the original result

#### Scenario: The Worker has yet to publish the source

- **WHEN** enrollment and local caller verification succeed but there is no current Server observation of the source
- **THEN** the CLI reports the missing observation and resolves no seating from it
- **AND** once the same source is current, the same command can proceed through the enrolled Worker route

#### Scenario: The proposed coordinator differs from the verified caller

- **WHEN** the proposed coordinator is another target or conversation
- **THEN** the Server refuses enrolled creation without writing a Team or a seat

### Requirement: Confirm a Member addition against its selected seats

For an add-only seating command, the Server SHALL check current authority,
Role availability, and the selected window bindings at the write boundary.
A change elsewhere in the Team's seating revision SHALL allow the addition
when all of those checks pass. Seating commands that remove or move a Member
SHALL continue to require the reviewed seating revision.

#### Scenario: Two requests use the same seating revision

- **WHEN** two authorized add-only requests choose different vacant or new Roles and different eligible windows
- **THEN** both additions can commit from the same reviewed revision
- **AND** if the requests instead choose the same Role or window, the conflicting addition is refused

#### Scenario: The selected window still holds another Member's seat

- **WHEN** a new addition selects a current Node, pane, and window ID held by another Member of the Team
- **THEN** the Server refuses the addition whether the reviewed revision is current or stale
- **AND** the CLI and Picker identify the current Member and explain how to move the seat with its Tasks, or finish its Tasks and vacate a non-coordinator seat

#### Scenario: Moving a Member to a different Role in the same conversation

- **WHEN** a Role move preserves the Member's binding
- **THEN** the same writer records the unique window observed for that binding when available
- **AND** when the window ID is absent or ambiguous, the placement remains without a window ID until delivery can verify a unique observation

#### Scenario: The same seating plan vacates a conflicting seat

- **WHEN** a validated plan removes a seat and adds a new Member to the window it frees
- **THEN** that departing seat does not prevent the addition

#### Scenario: A pane ID was reused for a different window

- **WHEN** the selected pane now has a different window ID from the prior Member's seat
- **THEN** that seat does not block the addition to the new window

### Requirement: Use the display language when the Team language is unresolved

Team creation SHALL use the current display language for communication
when it cannot resolve the configured communication language.

#### Scenario: Creating a Team with an unreadable communication setting

- **WHEN** the caller and requested seats are authorized and the communication language cannot be resolved
- **THEN** Team creation succeeds with the current display language

#### Scenario: Creating a Team with an invalid communication tag

- **WHEN** the CLI or Picker resolves a configured communication tag that StartRun would reject
- **THEN** the client uses the display language for both the saved language and the creation notice

### Requirement: Cancel an open Task

The Server SHALL allow the verified current coordinator to cancel an open Task. One transaction SHALL record the cancellation and register one cancellation notice for the Task's current Member. A canceled Task SHALL count as closed when the Team closes, and its earlier Reports and Delivery evidence SHALL remain readable.

#### Scenario: Cancel work without a Result

- **WHEN** the current coordinator cancels an open Task that has no Result and no unresolved Delivery input
- **THEN** the Server records the cancellation and its notice
- **AND** later Reports and work Deliveries for that Task are rejected, and only its cancellation notice remains eligible for input
- **AND** the Task no longer blocks Team closure

#### Scenario: Input to the Task is unresolved

- **WHEN** the coordinator cancels a Task whose admitted Delivery input is unresolved
- **THEN** the Server rejects the command, identifies that Delivery, and leaves the Task open
- **AND** cancellation can succeed after a Receipt, confirmed non-submission, or automatic settlement resolves the input, with the Delivery evidence preserved

#### Scenario: Another Member attempts cancellation

- **WHEN** a Member outside the current coordinator seat attempts cancellation
- **THEN** the Server rejects the command and records nothing

#### Scenario: An authorized reader views the latest cancellation

- **WHEN** the current coordinator or another Member reads Team status
- **THEN** the coordinator can see the Team's latest cancellation and any supplied reason
- **AND** another Member can see cancellations only for Tasks assigned to them

#### Scenario: Retry a committed cancellation

- **WHEN** the same coordinator repeats the cancellation with its original Command ID and content after losing the response
- **THEN** the Server returns the original cancellation and notice without registering another notice
- **AND** a different command against the closed Task is rejected

#### Scenario: The Member's Worker is disconnected

- **WHEN** the coordinator cancels a Task while the Member's Worker is disconnected
- **THEN** the cancellation succeeds and its notice stays recorded for later delivery
- **AND** existing reads show that the notice is undelivered

#### Scenario: The notice cannot be recorded

- **WHEN** the notice cannot commit, including when an active Ledger reader does not support it
- **THEN** neither the cancellation nor the notice is recorded
- **AND** the Task and its Delivery evidence are unchanged

#### Scenario: The Team closes around a notice

- **WHEN** the coordinator closes a Team that has a cancellation notice
- **THEN** unresolved notice input blocks closure until it is resolved
- **AND** a notice that was never admitted receives no input after closure, and its state records that the Team ended before it was sent
- **AND** an admitted notice still accepts a matching late Receipt

### Requirement: Keep a Member seated while cancellation notice input is unresolved

The Server SHALL reject a seating plan that vacates, reseats, or transfers a Member while that Member's cancellation notice has unresolved input, regardless of open Task count. Notice admission and seating SHALL check current state in the transaction that records them.

#### Scenario: Notice input is admitted first

- **WHEN** notice input is admitted before a plan to vacate, reseat, or transfer its Member, including a reseat to the same conversation
- **THEN** the whole plan is rejected with the blocking Delivery while the input is unresolved
- **AND** the cancellation stays recorded and plans for unrelated Members can proceed

#### Scenario: The seat changes first

- **WHEN** a vacate, reseat, or transfer commits before notice input is admitted
- **THEN** the notice accepts no later reservation, binding, or admission and reads show that its destination changed
- **AND** returning to the same window and conversation does not revive it, and it is never redirected to a successor

#### Scenario: The input outcome is settled

- **WHEN** a Receipt, confirmed non-submission, or automatic settlement resolves the notice input
- **THEN** seating can proceed if its other conditions hold
- **AND** settlement does not establish that the agent stopped working
