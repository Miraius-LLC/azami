## Purpose

Establish current Formation command authority through a shared entry that
preserves seat scope, command outcomes, and wire compatibility.

## ADDED Requirements

### Requirement: Resolve command authority and target independently

A command using shared entry SHALL obtain its actor from verified Member
authority or explicit Operator authority. Targets SHALL constrain the
operation without selecting its actor. Single-seat operations SHALL
require one eligible seat. Own-context reads SHALL expose only the
caller's authorized contexts.

#### Scenario: Target selection
- **WHEN** a seated coordinator names another Member as Task recipient
- **THEN** authority and provenance remain with the coordinator

#### Scenario: Close or cancel a Task from a seated coordinator
- **WHEN** the CLI closes or cancels an explicitly selected Task from its coordinator seat
- **THEN** it prepares and executes on one connection, with the proof bound to the Team, Task, command ID and cancellation reason when applicable
- **AND** execution spends the proof on success or refusal and preserves the existing Task completion and cancellation notice rules
- **AND** the Server retains its preceding CLI routes during this migration

#### Scenario: Rename or close a Team from its coordinator seat

- **WHEN** a seated coordinator renames or closes a Team selected by immutable ID
- **THEN** the CLI uses one connection for Prepare and Execute, binding the proof to the Team, placement, command ID, operation, and new name when applicable
- **AND** Execute spends the proof on success or refusal and retains the Team's existing authority and ledger checks
- **AND** the Server accepts the preceding CLI's Member credential route during the migration

#### Scenario: The eligible set changes
- **WHEN** a second eligible seat appears after preparing a single-seat command with omitted selection
- **THEN** execution is refused without picking either seat

#### Scenario: Multiple own contexts and ended coordinator
- **WHEN** a caller inspects its contexts across Teams
- **THEN** each context exposes its authorized view, and any ended-coordinator access is limited to the designated status scope

#### Scenario: Prepare cannot read the Ledger to resolve Member authority

- **WHEN** shared Prepare cannot read or replay the Ledger required to resolve a Member seat
- **THEN** the Server returns the existing Ledger reader unavailable refusal without issuing a proof
- **AND** the Server logs the Ledger failure reason without exposing credentials or stored event contents
- **AND** a completed selection that finds no eligible seat retains its existing refusal and logs the Team selector, Node, pane, and conversation on the Server

### Requirement: Admit only current single-use proof

The issuing Server SHALL validate current registration, placement,
scope, and the applicable Worker observation when consuming proof. Proof SHALL
be single-use and expire within the smaller of 30 seconds and the
configured Member credential TTL. The CLI SHALL check the local binding
before preparation and again before submitting proof.

#### Scenario: A verified native caller acts while the Worker refreshes observations

- **WHEN** a native Member locally verifies the calling conversation, and the Server can verify the enrolled Node and current Ledger seat while the Worker observation is temporarily absent or returns for the same pane and session with a new generation or revision
- **THEN** Message send, read and lookup, Task creation, Task reads and waits, and report submission can prepare and execute using that seat
- **AND** the Server still rejects evidence of a different conversation or removed pane, and independently verifies the current credential, placement, operation scope, and single-use proof
- **AND** this allowance does not authorize a seat change or automatic input

#### Scenario: Local observation changed
- **WHEN** the CLI sees a changed pane/session or cannot complete its second local check
- **THEN** the CLI does not submit proof, and the Server verifies any claims it receives against its own trusted inputs

#### Scenario: Seat returns to the same binding
- **WHEN** a seat moves away and back before admission, with the same Role, pane/session, and Worker observation
- **THEN** the different committed placement invalidates the old proof

#### Scenario: Unrelated history advances
- **WHEN** only unrelated Events commit and all other checks still pass
- **THEN** the unchanged placement remains eligible

#### Scenario: Expired, reused or mis-scoped proof
- **WHEN** proof has expired when presented for consumption, already consumed, or presented to another origin, issuer or scope
- **THEN** the Server rejects it without dispatching or switching authority

#### Scenario: Expiry while waiting for the writer lock
- **WHEN** the expiry passes before consumption under the admission fence
- **THEN** the proof cannot admit the write
- **AND** expiry after valid consumption does not bypass the subsequent current checks or undo a commit

### Requirement: Revalidate authority at the command decision

Reads SHALL authorize their view against current registration, seat
placement and the applicable Worker observation, while preserving retention.
Writes SHALL revalidate with state observed after acquiring the
writer fence, including current Task state and the Event gate.

#### Scenario: The seat changes before the authority decision
- **WHEN** a competing writer moves the seat away and back before the read decision or while the write awaits the writer lock
- **THEN** the old placement cannot authorize the operation

#### Scenario: Another Server revokes the Node
- **WHEN** another Server commits revocation before the read snapshot or before a proof-bearing write acquires the lock
- **THEN** the operation denies access even if local observation still appears current and no Team Event was written
- **AND** this applies to initialized reader pages as well as fresh reads

#### Scenario: A Task is cancelled while the proof-bearing write waits
- **WHEN** cancellation commits while the report write awaits the writer lock
- **THEN** the report write applies the current closed-Task policy and cannot append a report authorized only by the earlier state

#### Scenario: A retained body expires
- **WHEN** a retained body has expired at the applicable read point
- **THEN** authorized metadata remains visible and the body is omitted

### Requirement: Admit a Member write under its own writer fence

After preparation, a Member write SHALL consume proof inside its own
write transaction, after current authority is verified under the
writer fence. The proof decision and write outcome SHALL be separately
observable without exposing secret or submitted values.

#### Scenario: Proof is consumed but the write rolls back
- **WHEN** proof is consumed in the write transaction and the command subsequently rolls back
- **THEN** the proof remains spent and the write has no committed effect
- **AND** diagnostics distinguish consumed proof from confirmed rollback

#### Scenario: Proof is consumed but COMMIT acknowledgement is lost
- **WHEN** proof is consumed and the commit acknowledgement is lost
- **THEN** diagnostics distinguish proof consumption from the unknown write outcome
- **AND** reconciliation requires fresh proof and the original Command ID and pinned intent

### Requirement: Reconcile an uncertain write by Command ID

A possibly dispatched write SHALL use the original Command ID, actor
and resolved intent. Reconciliation SHALL use retained original inputs
or matching facts from an authorized committed record. Where original
intent cannot be recovered, the result SHALL be unknown and the
operation SHALL perform no new write or target inference.

#### Scenario: COMMIT succeeds and the reply is lost
- **WHEN** the CLI retries under fresh authority with the same ID and pinned inputs
- **THEN** the matching commit is returned without another mutation

#### Scenario: A new issuer can recover a committed inferred target
- **WHEN** both processes restart and the original ID with an omitted Task matches an authorized committed record and supplied intent
- **THEN** the originally recorded target is used for reconciliation and the new open Task is unchanged

#### Scenario: No committed range can recover the inferred target
- **WHEN** a fresh CLI uses the original ID and omits the Task but no authorized record or original inputs identify it
- **THEN** the result is unknown and no report is written to the current Task
- **AND** restoring the original explicit inputs permits normal authorized reconciliation of that intent

#### Scenario: Reused Task create ID without a Team
- **WHEN** the CLI supplies a Command ID and omits the Team for Task create
- **THEN** the Server uses the original authorized command range to identify the Team and verifies the supplied intent
- **AND** if that range cannot recover the original intent, the result is unknown and no Task is created in a newly eligible Team

#### Scenario: Changed intent or unconfirmed commit
- **WHEN** the same ID has conflicting intent or the commit has not been confirmed or verified from the Ledger
- **THEN** the operation reports conflict or unknown outcome as applicable and cannot claim success

### Requirement: Preserve delivery admission and cancellation order

Shared entry SHALL preserve committed reservation before dispatch,
post-commit Worker binding checks, and the existing serialization of
cancellation and input admission. An uncertain input submission SHALL
remain subject to the existing evidence and deduplication rules.

#### Scenario: Cancellation commits before input admission
- **WHEN** cancellation wins the writer order
- **THEN** ordinary input is not admitted and notices follow their own eligibility

#### Scenario: Admission commits before cancellation
- **WHEN** admission wins and native input has an uncertain result
- **THEN** cancellation preserves admission evidence and recovery does not issue duplicate input

#### Scenario: Worker replacement after commit
- **WHEN** a reservation's Worker generation or binding changes before dispatch
- **THEN** stale delivery does not submit input and existing pending or deferral behavior is preserved

### Requirement: Preserve report reader scope and advertise optional limits

An initialized reader SHALL retain its verified scope, seat and
cursor across polls and renewals. If the issuer supports batched
reports, shared preparation SHALL advertise that capability and its
maximum visits. The client SHALL respect that limit and use singleton
reads when batch support is absent.

#### Scenario: A reader renews on another issuer
- **WHEN** fresh preparation succeeds for the same authorized seat and the issuer advertises a different visit limit or no batch capability
- **THEN** the client adjusts group size or uses singleton reads, preserving the cursor, Result visibility and ordered error behavior

#### Scenario: A seat is placed again before reader renewal
- **WHEN** a renewed preparation returns the same Member, pane and session under a different committed placement Event
- **THEN** the CLI refuses to open a replacement reader for the previous cursor

### Requirement: Interoperate with preceding compatible versions

Shared entry SHALL require confirmed support on the issuing Server.
Legacy fallback SHALL require confirmed feature absence before
dispatch. An authentication failure or uncertain mutation SHALL NOT
trigger downgrade. Existing stored Events, command outcomes and
activation behavior SHALL survive rollout and rollback.

#### Scenario: Mixed peers
- **WHEN** either client or Server only supports the preceding compatible wire version
- **THEN** a supported legacy path preserves authority, output and the committed effects

#### Scenario: Issuer loss after possible dispatch
- **WHEN** a replacement Server rejects the old proof after possible dispatch
- **THEN** any reconciliation requires fresh authority and the original ID and intent

### Requirement: Use shared entry for seated list commands

The CLI SHALL use shared Formation Prepare and Execute on one transport
for seated Team, Member, and pane lists. The Server SHALL use the
existing authorization and output projections for each list. Explicit
Operator invocations SHALL retain their separate authority.

#### Scenario: The prepared seat loses authorization

- **WHEN** the prepared seat is moved or removed, or its Worker registration is revoked before Execute authorizes the read
- **THEN** Execute SHALL refuse the stale proof without returning any list data

#### Scenario: A seated list succeeds

- **WHEN** a seated caller requests a Team, Member, or pane list
- **THEN** Execute SHALL consume the proof and return the authorized list with the existing output shape and Team lifecycle rules
