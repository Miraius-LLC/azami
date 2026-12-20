# Spec Delta

## Purpose

Keep a conversation's seats on the most recently verified branch in
use while excluding Azami-framed inputs from that choice.

## ADDED Requirements

### Requirement: Count only unmarked prompts as use

A move SHALL require an unmarked UserPromptSubmit from a verified
session in the seated lineage on the same enrolled Node and OS user.
A prompt with an Azami marker SHALL NOT count as use, including an
invalid frame, unmatched correlation or failed correlation lookup.
Genuine reports SHALL use the existing Delivery evidence checks.

#### Scenario: A verified foreground branch receives peer input

- **WHEN** the verified B receives an unmarked prompt from an app, interactive client or another Claude session
- **THEN** the prompt counts as use
- **AND** the hook forwards only evidence and does not store the prompt body

#### Scenario: A move notification, Task, Message or forged frame is received

- **WHEN** UserPromptSubmit contains an Azami marker
- **THEN** it does not move the seat even before its Receipt commits or when the correlation cannot be verified
- **AND** any genuine Receipt is recorded on its original Delivery

### Requirement: Exclude recognized automatic notifications

The hook SHALL classify the input locally and forward only classification
and hook identity without the prompt body. Known completion envelopes,
whitespace, other input starting with `<`, unsupported Claude versions,
and changed hook formats SHALL NOT move seats. Qualifying unmarked
plaintext on an eligible branch MAY move seats without an independent
assertion of who sent it.

#### Scenario: A retained background command completes after a foreground switch

- **WHEN** Claude emits its own completion notification on B
- **THEN** the hook classifies it as an automatic notification
- **AND** it does not move seats or advance use order

#### Scenario: Notification evidence cannot be classified

- **WHEN** the version or hook format is unsupported
- **THEN** no seat is moved

#### Scenario: An indistinguishable plain automatic input is counted

- **WHEN** an automatic submission has the same qualifying plain input shape as user or peer input
- **THEN** the observed branch may move the seat
- **AND** until the seat moves again, the replacement placement may receive Deliveries and exercise Member authority
- **AND** a later move does not undo those effects

### Requirement: Verify foreground attachment

The existing provider check SHALL independently establish foreground
attachment before a prompt can move a seat.

#### Scenario: A detached Claude runtime receives an unmarked prompt

- **WHEN** a Claude background, attach or bg-spare runtime has no independently verified foreground attachment
- **THEN** seats, Member authority and new Delivery destinations stay unchanged
- **AND** the existing recovery path is shown

### Requirement: Move eligible seats of the source conversation

Under the shared writer, the Server SHALL expand the verified source
binding to its active placements across Teams for the initial move.
Later moves SHALL include only placements on the current source binding
that came from the original lineage. The writer SHALL recheck their
bindings and placement Events, the Worker generation and observation
revisions before moving them. Each moved seat SHALL keep its Member and
Role.

#### Scenario: The source conversation coordinates two Teams

- **WHEN** a verified related branch B shows use while A coordinates two Teams
- **THEN** both placements move to B in the same write
- **AND** old CLI access and reservations are retired for both placements

#### Scenario: A Team has conflicting occupancy

- **WHEN** B already seats a different Member in one affected Team
- **THEN** the Server leaves that Team unchanged, notifies its coordinator and moves otherwise eligible seats

#### Scenario: A later move starts after a Team-local conflict

- **WHEN** A moves eligible seats to B, but B already holds a different Member in one Team, and verified use later moves B to C
- **THEN** C receives only the seats carried from A to B
- **AND** A's skipped seat and B's pre-existing seat are unchanged

#### Scenario: A caller outside the verified lineage provides evidence

- **WHEN** an event is from another Node, another UID or an unrelated window on the same account
- **THEN** it cannot move any of the source seats

### Requirement: Scope delegated continuation authority to the enrolled Node

Node enrollment SHALL authorize its registered Worker to request moves of
eligible seats on that Node using local foreground and lineage checks.
The Server SHALL use the Worker as the authority for those local facts.
The delegation SHALL NOT authorize another Node or widen ordinary Owner
or Coordinator permissions.

#### Scenario: An enrolled Worker presents a continuation claim

- **WHEN** the authenticated Worker presents matching observations and lineage evidence for its own Node
- **THEN** the Server may move eligible seats without separate Owner or Coordinator approval

#### Scenario: The local relay has no capacity

- **WHEN** the managed Worker has verified fresh prompt evidence and the relay buffer is full
- **THEN** the evidence waits for capacity within its original observation deadline and Worker generation
- **AND** when capacity or the original generation cannot be recovered, the Worker records the prompt ID and reason without the prompt body
- **AND** the ordinary durable Receipt intake is independent of this wait

### Requirement: Resolve the source anchor from Server observations

The source anchor SHALL resolve to a foreground session the Server
observed for that pane and launch in the authenticated Worker
connection generation.

#### Scenario: A Worker claims a session outside its observations

- **WHEN** a claim names an anchor whose pane, launch, and session were never observed together in this connection generation
- **THEN** the Server does not move seats

#### Scenario: The same foreground process opens an unrelated conversation

- **WHEN** the observed session changes within the same process without positive evidence linking that session to the seated conversation
- **THEN** neither the previous placement nor its pending Delivery moves

### Requirement: Bind persisted branches to their launch and transcript

The Ledger SHALL persist the process launch and a transcript file
identifier for each continuation branch. Existing anchor and destination
branches SHALL match both identifiers before the writer may use their lineage.

#### Scenario: A restarted process reuses a stored pane and session

- **WHEN** the current Worker observes the same pane and session in a different process launch after losing its local history
- **THEN** the claim does not reattach to the stored branch or move seats

#### Scenario: The transcript has been replaced

- **WHEN** a claim names a stored branch with a different transcript file identity
- **THEN** the claim does not reattach to the stored branch or move seats

### Requirement: Keep first-hook identity and Worker ingress order

The Worker SHALL retain the prompt ID and ingress order while waiting
within a bounded window for the peer and lineage evidence. The writer
SHALL compare and record the highest accepted use in the current
Worker generation, including use on the current branch. The writer
SHALL reject expired evidence after acquiring the writer and before
completing a new move.

#### Scenario: Writer contention outlasts the prompt deadline

- **WHEN** the verified evidence expires while the writer is busy
- **THEN** the claim leaves the placement and its Deliveries unchanged

#### Scenario: Initial foreground hook precedes evidence

- **WHEN** PID, peer and lineage become verifiable within the window
- **THEN** the original hook can be evaluated at its original order
- **AND** if evidence stays incomplete, only a later unmarked hook can trigger a move

#### Scenario: Branches alternate or an earlier hook is delayed

- **WHEN** qualifying prompts arrive in Worker order from B, then A, then B
- **THEN** the seats follow that order and a delayed older prompt or retired generation cannot overwrite the committed use

### Requirement: Fence retirement and notify each affected Team once

The writer SHALL commit placement and old CLI and dispatch retirement
atomically. It SHALL record the affected Team outcomes with the use
event and notify each coordinator once. Lookup of the original
committed intent SHALL return those outcomes without expanding the
seats or committing again.

#### Scenario: The Member returns to the original branch

- **WHEN** a Member's placement moves from A to B and back to A
- **THEN** the Member credential uses the new placement Event
- **AND** bearers and input permits for the retired placements cannot authorize new writes

#### Scenario: An affected coordinator moves

- **WHEN** the moving Member is a coordinator
- **THEN** the move notification uses the new coordinator placement
- **AND** the notification's marked prompt cannot cause another move

### Requirement: Restrict successors to proven-unsent work

Accepted, unresolved or started attempts and late Receipts SHALL stay
with the original Delivery. Only definitively unsent Task work and
eligible unadmitted pending notices SHALL move once. Notice handoff
SHALL preserve the original Message, deadline, slot and retry state.
Ordinary Coordinator rebind SHALL NOT gain Owner notice authority.

#### Scenario: Old admission races the move

- **WHEN** old input admission commits first
- **THEN** the attempt stays on its original Delivery
- **AND** when the move commits first, old admission fails and eligible successor work is offered only at the new placement
