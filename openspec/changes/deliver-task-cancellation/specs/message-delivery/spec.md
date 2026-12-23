## ADDED Requirements

### Requirement: Deliver a cancellation notice under its own eligibility

A cancellation Message SHALL have an explicit purpose and reference the committed cancellation, Task, recipient, and captured destination. Only that notice SHALL be eligible after cancellation; ordinary work Delivery remains ineligible. New input SHALL require an active Run and the same verified recipient/session binding. Cancellation SHALL NOT authorize runtime interruption or rollback.

#### Scenario: Deliver after Task cancellation

- **WHEN** the committed notice has a verified native route to its captured recipient and session
- **THEN** the Worker can admit and submit that notice despite the Task being canceled
- **AND** it uses the existing hook binding, input lease, correlation frame, and Receipt pipeline
- **AND** neither an old work Delivery nor a client-supplied arbitrary notice gains eligibility

#### Scenario: Reject a changed destination

- **WHEN** the Member or session binding has changed since cancellation
- **THEN** the system defers the notice without submitting to the replacement session
- **AND** it retains the cancellation and deferral for authorized readers without silently retargeting

#### Scenario: Have no destination to capture

- **WHEN** cancellation has no current recipient binding that can be captured
- **THEN** the cancellation and notice remain durable with an explicit no-destination deferral
- **AND** later seating does not automatically retarget the notice

#### Scenario: Replay a notice for a seat awaiting its first conversation

- **WHEN** a cancellation notice records the Node, pane, and empty session of a seat awaiting its first conversation
- **THEN** the Team history remains readable even though the notice Event does not store a window ID
- **AND** replay still requires the recorded Node, pane, and session to match the placement at cancellation

### Requirement: Recover cancellation notices before their first reservation

The server SHALL discover committed, eligible cancellation notices without a prior reservation after restart or Worker reconnection. It SHALL atomically recheck eligibility and record one initial fenced reservation per Delivery before dispatch. Discovery SHALL NOT depend on an earlier offer generation or an old scan cursor. Admission, uncertain input, and terminal outcomes SHALL NOT be treated as unreserved work.

#### Scenario: Crash between notice commit and first reservation

- **GIVEN** cancellation and its notice committed, but no reservation, hook binding, admission, Receipt, deferral, or abandonment exists
- **WHEN** the server restarts and the compatible recipient Worker subscribes with the unchanged eligible destination in an active Run
- **THEN** the server discovers the notice even if its registration precedes an earlier scan cursor
- **AND** it conditionally commits the first reservation for the original Delivery ID before offering it, without another cancel invocation

#### Scenario: Competing discovery and normal dispatch

- **WHEN** multiple scans or normal dispatch attempt the same notice's first reservation
- **THEN** only one initial reservation commits after current eligibility and Worker connection authority are rechecked in the serialized write
- **AND** losing attempts do not emit another offer or allocate another notice
- **AND** transient lack of Worker capacity leaves the unreserved candidate discoverable

#### Scenario: Crash after the first reservation but before dispatch

- **WHEN** the first reservation committed but the server crashed before emitting its offer
- **THEN** recovery uses the existing fenced replacement-generation path for that Delivery ID
- **AND** it never records a second initial reservation

#### Scenario: Exclude ineligible or uncertain notices from initial recovery

- **WHEN** a discovered notice has any reservation, admission, hook binding, Receipt, deferral, abandonment, ended Run, or invalidated destination
- **THEN** it is not eligible for an initial reservation
- **AND** existing recovery or terminal-state rules apply without repeating uncertain input or reviving a superseded destination

### Requirement: Preserve notice evidence independently of work state

Cancellation notice Delivery SHALL preserve the existing stages, Receipt provenance, unknown-input fencing, and reconciliation rules. Notice registration, handoff, turn acceptance, and cessation of prior work SHALL remain distinct facts. Existing status and inbox SHALL associate notice evidence with its Delivery purpose and canceled Task.

#### Scenario: Observe notice turn acceptance

- **WHEN** a matching agent hook establishes acceptance of the cancellation notice
- **THEN** the system records `turn_started` for that notice only
- **AND** it neither records that prior work stopped nor changes an earlier work Delivery's Receipts

#### Scenario: Lose confirmation of input

- **WHEN** the native handoff may have submitted the notice but no Receipt confirms acceptance
- **THEN** the outcome remains unknown and the system neither repeats input nor falls back to another route
- **AND** existing lease, explicit abandonment, and read-only reconciliation rules apply

### Requirement: Render cancellation as a notice rather than new work

The Worker SHALL render the cancellation notice with Run, Member, canceled Task, recorded reason, an inbox command, and its original Delivery frame. It SHALL say that the Task is canceled, no further work or Report is requested for it, and existing authorized replacement work is unaffected. It SHALL omit the ordinary Task result-report instruction and SHALL NOT imply that tools have stopped.

#### Scenario: Receive a notice while waiting on an old question

- **WHEN** the agent runtime exposes the cancellation input to the Member
- **THEN** its text identifies the obsolete Task and directs the Member to refresh its inbox for current work
- **AND** it does not request a reply to the obsolete question or a Report on the canceled Task
- **AND** the reason remains verbatim while generated guidance follows existing presentation-language rules

### Requirement: Prefer native notice submission without forcing progress

Cancellation notices SHALL use the existing verified native routes first. A guarded host route SHALL be considered only if independently implemented and eligible before admission, and no native submission was attempted. Azami SHALL NOT inject interrupt keys, approve dialogs, alter provider settings, or use unguarded host typing to make a notice visible.

#### Scenario: Wait behind a provider interaction

- **WHEN** the provider holds or queues the notice during a question, approval, or active turn
- **THEN** Azami retains the observed Delivery evidence without claiming that the Member has seen it or stopped
- **AND** it exposes pending or unknown state through existing reads rather than forcing the interaction forward

#### Scenario: Encounter an older Worker

- **WHEN** the connected Worker does not advertise support for cancellation-purpose Delivery
- **THEN** the server does not dispatch the notice as ordinary work
- **AND** existing reads expose the unsupported route or capability while cancellation remains committed

## MODIFIED Requirements

### Requirement: Reconcile without repeating agent input

For a `RECONCILE` offer, the Worker SHALL look up matching evidence
without submitting input. It SHALL preserve command identity when
retrying a Receipt. On a repeated `HAND_OFF` for the same Delivery,
the Worker SHALL submit only if available evidence confirms no prior
submission occurred. A missing Receipt SHALL NOT count as that
evidence.

#### Scenario: Reconnect after a lost Receipt response

- **WHEN** the Worker reconnects with evidence for the earlier handoff and its original Receipt command ID
- **THEN** it may retry the receipt RPC with that same command ID and Delivery identity
- **AND** the agent receives no new input during reconciliation

#### Scenario: Retry an offer after an uncertain handoff

- **WHEN** a reconnect or retry returns `HAND_OFF` for a Delivery that may already have submitted input
- **THEN** the Worker performs read-only evidence lookup without attempting another input route
- **AND** missing evidence leaves the outcome unconfirmed

#### Scenario: Reoffer a Delivery that never submitted input

- **WHEN** a repeated `HAND_OFF` arrives with positive evidence of non-submission and an eligible verified destination
- **THEN** the Worker may submit input under the route selection rules

#### Scenario: Recover an offer after replacing the server

- **WHEN** a Worker subscribes in a new generation and reports a verified destination for a fenced Delivery reserved only in an earlier generation
- **AND** the Delivery is eligible at the same binding (an open Task for work, or the original committed cancellation for a cancellation notice), the Run is active, and the Ledger records no input admission, Receipt, or deferral for the Delivery
- **THEN** the server reserves the same Delivery ID for the new generation in a serialized Ledger write and offers it after commit, without requiring an Assignment retry
- **AND** the earlier generation cannot obtain input admission for the replaced offer
- **AND** an offer without a recorded outcome can delay subsequent offers only for a bounded interval

#### Scenario: Reconnect without evidence

- **WHEN** the Worker cannot establish what happened to the original handoff
- **THEN** reconciliation leaves the outcome unconfirmed and submits no input
