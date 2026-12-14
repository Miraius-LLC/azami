## Purpose

Establish current Formation command authority through a shared entry that
preserves seat scope, command outcomes, and wire compatibility.

## ADDED Requirements

### Requirement: Resolve command authority and target independently

A command using shared entry SHALL resolve the actor from verified Member
evidence or explicitly selected Operator authority. Target selectors SHALL
constrain the operation without changing the actor. Single-seat operations
SHALL require one eligible seat. Own-context reads SHALL expose only the
caller's eligible contexts and each context's authorized view.

#### Scenario: A coordinator names a Task recipient
- **WHEN** a seated coordinator names a different Member as the recipient
- **THEN** command authority and provenance remain with the coordinator

#### Scenario: The eligible set changes during entry
- **WHEN** a second eligible seat appears after preparation for a single-seat command with omitted selection
- **THEN** execution is refused under the applicable selection error without picking either seat

#### Scenario: The caller has multiple seats
- **WHEN** own-context inspection runs in a pane with seats in multiple Teams
- **THEN** each eligible context exposes only its authorized view without switching to Operator authority

#### Scenario: The Team has ended
- **WHEN** an ended coordinator requests the designated status view
- **THEN** the existing late-receipt scope remains available and grants no write authority

### Requirement: Admit only current single-use proof

Member admission SHALL check a fresh observation after preparation and
verify current Worker authority and the exact scope, eligibility, binding,
generation and revision. A preparation SHALL be expiring, issuer-local,
limited to the intended operation and consumed at most once. It SHALL
NOT act as a general Member credential.

#### Scenario: The caller or Worker changed
- **WHEN** a seat is moved, the session or generation changes, or its Worker registration is revoked before admission
- **THEN** the preparation is rejected and the command has no effect

#### Scenario: A preparation cannot authorize another request
- **WHEN** proof is expired, already consumed, or presented to another origin, issuer or command scope
- **THEN** the Server rejects it without executing the request or switching authority

### Requirement: Revalidate authority at the command decision

Reads SHALL authorize their view against current state and preserve
retention. Writes SHALL revalidate under the ledger writer fence using
state observed after lock acquisition. Admission SHALL NOT substitute for
the current observation, credential, binding, intent or Event gate
checks needed for the effect.

#### Scenario: A competing writer changes the seat
- **WHEN** a mutation waits for a writer that changes its actor's seat before releasing the lock
- **THEN** the waiting mutation sees the change and does not commit under the old seat

#### Scenario: Observation expires without an Event
- **WHEN** Worker observation expires after admission but before the command's required live check
- **THEN** the command fails or follows the existing safe deferral rule without accepting stale authority

#### Scenario: An authorized report body expires
- **WHEN** a retained body has expired at the applicable read point
- **THEN** the response preserves authorized report metadata and omits the body

### Requirement: Reconcile an uncertain write by Command ID

If the write's outcome is uncertain, the client SHALL preserve the
original Command ID, actor, resolved target and canonical intent. With
fresh authority the Server SHALL distinguish an authorized matching
commit, conflicting intent and unconfirmed outcome. Success SHALL
require a confirmed commit or a verified previously committed result.

#### Scenario: COMMIT succeeds and the reply is lost
- **WHEN** the client renews proof and retries the same command identity and intent
- **THEN** the original committed result is reconciled without another mutation

#### Scenario: The caller omitted the Task and the open Task changes
- **WHEN** a previous write's commit is uncertain and Task inference would now select a different target
- **THEN** reconciliation uses the original target and does not execute against the newly inferred Task

#### Scenario: Changed intent under the same identity
- **WHEN** the same Command ID is presented with conflicting intent
- **THEN** reconciliation reports a conflict without altering the recorded command

### Requirement: Preserve delivery admission and cancellation order

Shared entry SHALL preserve committed reservation before dispatch,
post-commit Worker binding checks, and the existing serialization of
cancellation and input admission. An uncertain input submission SHALL
remain subject to the existing evidence and deduplication rules.

#### Scenario: Cancellation commits before input admission
- **WHEN** cancellation wins the writer order
- **THEN** ordinary work input is not admitted and cancellation notices follow their own eligibility

#### Scenario: Input admission commits before cancellation
- **WHEN** admission wins and native input has an uncertain result
- **THEN** cancellation preserves the admission evidence and recovery does not issue duplicate input

#### Scenario: The Worker changes before dispatch
- **WHEN** a committed reservation's Worker generation or binding changes before dispatch
- **THEN** the stale reservation does not submit input and the existing pending or deferral outcome is preserved

### Requirement: Preserve report reader scope and position

An initialized reader SHALL retain its verified seat and read scope across
polls. Renewing its access SHALL preserve the existing paging, consumed
cursor, result selection and error precedence.

#### Scenario: A reader needs renewed proof
- **WHEN** credentials need renewal during a wait and the original seat is still eligible
- **THEN** the reader resumes at its previous position and keeps Result visibility independent of the consumed Progress cursor

### Requirement: Interoperate with preceding compatible versions

Clients and Servers SHALL negotiate support for shared entry before
dispatch. An unsupported path SHALL use the preceding compatible flow
when available without changing authority mode. An authentication
failure or an uncertain mutation SHALL NOT trigger a route downgrade.
Existing stored Events and activation rules SHALL remain readable and
effective across rollout and rollback.

#### Scenario: One peer uses the preceding wire version
- **WHEN** a new client meets a compatible old Server or a compatible old client meets a new Server
- **THEN** the legacy path preserves authority, outputs and stored behavior

#### Scenario: The preparation issuer is replaced
- **WHEN** a Server restart or replacement loses proof state
- **THEN** the old proof is rejected, and fresh proof and durable reconciliation use the original context and Command ID if execution could have occurred
