## Purpose

Enable intentional use of seated authority for Team operations and let a coordinator add colleagues without interrupting current Tasks.

## ADDED Requirements

### Requirement: Select authority before credential lookup

Dual-authority commands SHALL follow Stage 1: verified Member authority by
default, explicit `--operator` for Operator authority, and no fallback. Writes
SHALL resolve one eligible seat. `--team` selects a Team, not an acting Member.

#### Scenario: Unique current seat
- **WHEN** exactly one eligible seat is verified for a Member write
- **THEN** dispatch uses that seat and preserves its binding through execution

#### Scenario: Missing or ambiguous seat
- **WHEN** zero or multiple eligible seats remain after Team selection
- **THEN** the write is rejected with typed guidance without selecting another actor

#### Scenario: Operator authentication fails
- **WHEN** an explicitly selected Operator lacks usable credentials
- **THEN** the command fails without executing as a Member

### Requirement: Allow minimal pane discovery by active Members

An active Member SHALL be able to read minimal pane inventory for the deployment through its Team-scoped authority. Output SHALL expose only Node/pane IDs, labels, freshness, eligibility and bounded guidance; it SHALL NOT expose other Teams' seating, Task bodies, raw session identifiers or credentials. This permission SHALL NOT grant seating mutation authority.

#### Scenario: Ordinary Member lists new panes
- **WHEN** a verified ordinary Member intentionally lists panes
- **THEN** available unseated panes on enrolled Nodes are visible with readiness guidance and no Operator token is required

#### Scenario: Old server or stale authority
- **WHEN** the read capability is absent or the Member no longer has a current seat
- **THEN** the read fails with the owning typed compatibility or authority failure without an Operator fallback

### Requirement: Expose coordinator Team authority

The current coordinator SHALL be able to seat Members, end its Team subject to existing lifecycle rules, and start a same-Formation follow-on using the source Team. Ordinary Members SHALL remain unable to perform these mutations. Operator permissions SHALL remain unchanged. The original verified actor SHALL be recorded for each write and revalidated at commit.

#### Scenario: Coordinator starts a follow-on
- **WHEN** the current coordinator starts a definition with the same Formation ID and an active authorized source Team
- **THEN** the new Team inherits the owner and records the coordinator actor and source Team
- **AND** output distinguishes source and new Team without migrating Tasks or silently switching context

#### Scenario: Coordinator loses authority during preparation
- **WHEN** the caller's coordinator seat changes before commit
- **THEN** the write is rejected and no mutation is recorded under an Operator identity

#### Scenario: Ordinary Member attempts a write
- **WHEN** an ordinary Member attempts team create, team close or a membership mutation
- **THEN** authority is denied without changing Team or seating state

### Requirement: Add Members to vacant Roles in one command

`member add` SHALL support one atomic addition of multiple ready panes to existing vacant Roles, authorized by the current coordinator or explicit owning Operator. It SHALL return Team, command and added identities. It SHALL NOT vacate occupied seats, end or replace the Team, close/cancel Tasks, or change existing Task and Delivery ownership.

#### Scenario: Add four ready panes
- **WHEN** the coordinator selects four unique ready panes and four existing vacant Roles
- **THEN** all four Members are added to the same Team in one command
- **AND** existing Tasks, reports, bindings and Delivery states remain unchanged

#### Scenario: Added Member completes the normal work loop
- **WHEN** the coordinator assigns a new Task to an added Member and that Member runs `task list` and `task write` from its own verified pane
- **THEN** `task list` returns the new Task and its report is accepted under that Member in the same Team without an Operator token
- **AND** pre-existing Tasks remain open with their original identities, assignees and Delivery ownership and can continue receiving reports

#### Scenario: Added Member authority is used from another binding
- **WHEN** a caller on another Node or in another pane attempts `task list` or `task write` using the added Member's selectors
- **THEN** binding verification denies access without returning that Member's inbox or recording a report
- **AND** no Operator credential fallback occurs

#### Scenario: Added Member attempts normal work after Team end
- **WHEN** the added Member attempts `task list` or `task write` after its Team has ended
- **THEN** active-seat authorization rejects the command without returning Task contents or recording a report
- **AND** existing exceptional late-Receipt handling is not broadened to these commands

#### Scenario: Role is absent or occupied
- **WHEN** Stage A receives an unknown or occupied Role
- **THEN** the whole command is rejected with guidance identifying the authorized selection problem and no hidden follow-on Team

### Requirement: Separate membership verbs

Stage A `member add` SHALL fill existing vacant Roles with automatic Member IDs.
`member delete` and `member move` SHALL retain their separate Stage 1 contracts.

#### Scenario: Inspect addition help
- **WHEN** a caller reads `member add --help`
- **THEN** help explains ready-pane selection, explicit Team selection and atomic addition
- **AND** after Stage B ships, it distinguishes existing `ROLE@LABEL` inputs from `--new-role ROLE@LABEL`

### Requirement: Preserve retry and concurrency semantics

Membership additions SHALL retain one command identity and canonical selection intent. Committed retries SHALL return the original result before resolving changed labels. Changed intent SHALL conflict. Fresh binding and seating preconditions SHALL be checked atomically; no partially added batch SHALL be visible.

#### Scenario: Response is lost and labels change
- **WHEN** an authorized caller retries a committed addition with its original command ID and selection intent
- **THEN** the recorded result is returned without creating extra Members or depending on the labels' current meaning

#### Scenario: Retry with a different mode
- **WHEN** a caller reuses a command ID with a changed plan or switches between vacant-Role seating and Role creation
- **THEN** the intent conflicts without creating Roles or Members

#### Scenario: Concurrent selection changes
- **WHEN** a target binding changes or another command occupies a selected Role before commit
- **THEN** the complete addition fails under existing conflict rules without altering unrelated Tasks

### Requirement: Share actionable pane readiness guidance

Pane listing and `member add` SHALL reuse expose-formation-cli readiness states and evidence-based remedies. Pending identity, stale observations and ambiguous labels SHALL prevent affected mutations. Terminal guidance SHALL be localized; JSON SHALL expose stable codes and English next actions without secrets.

#### Scenario: Agent has not established identity
- **WHEN** an observed target lacks a verified agent identity
- **THEN** it cannot be seated and guidance recommends a first agent turn only when supported by observation evidence

#### Scenario: Duplicate pane labels
- **WHEN** a requested label identifies more than one pane
- **THEN** the batch is rejected without guessing and guidance requests unique labels and a refreshed pane list

### Requirement: Extend effective Roles in Stage B after Stage A

Stage B `member add --new-role ROLE@LABEL` SHALL create the explicitly named
non-coordinator Role and its initial seat. Repeated pairs SHALL commit as one
batch. The batch SHALL preserve Formation start facts, existing Tasks and
Deliveries. Unsupported or invalid requests SHALL leave the Team unchanged.

#### Scenario: No vacant Roles remain
- **WHEN** the current coordinator or explicit owning Operator requests four new Roles with ready seats
- **THEN** all four Roles and seats are added to the same Team, and versioned facts replay the same effective Roles

#### Scenario: Reject mixed or invalid plans
- **WHEN** new-Role flags are mixed with positional or `--add` entries
- **THEN** parsing fails before dispatch, explains why the modes require separate commands, and points to `azami member add --help`

#### Scenario: Inspect vacant Roles after a rejected addition
- **WHEN** an existing-Role addition names an unknown or occupied Role
- **THEN** the CLI distinguishes the reasons and points to `team show` for the same Team and authority mode
- **AND** the active Team's coordinator or owning Operator can see vacant effective Roles, including previously added Roles

#### Scenario: Reject an invalid Role or seat
- **WHEN** a batch has a duplicate or existing Role, duplicate pane, invalid binding or lost authority
- **THEN** the complete batch fails without changing Roles or seats

#### Scenario: Historical replay and incompatible reader
- **WHEN** a reader opens a Ledger containing Role additions
- **THEN** a supported reader reconstructs the same effective Roles, seats and unchanged Tasks
- **AND** an incompatible reader refuses under the declared storage compatibility policy rather than ignoring the additions

### Requirement: Match Stage B retries under current authority

A Stage B range SHALL start with the versioned Role-addition acceptance event,
then reuse the counted seating header and one Add seat event per new Role.
A retry SHALL require current write authority for the active Team and a matching
original actor, Team, command kind/version and intent before returning results.

#### Scenario: Validate the complete seating envelope
- **WHEN** a Stage B retry matches the accepted intent and original actor
- **THEN** the complete range matches the Role order, seating count, event types, Team, command and actor
- **AND** replay reaches the final seat event and returns the recorded allocations from the Add events

#### Scenario: Invalid recorded range
- **WHEN** a Stage B range is missing entries, has extra entries, or has inconsistent counts, Role order or metadata
- **THEN** the retry fails as invalid ledger data without returning an allocation or writing new events

#### Scenario: Retry after labels change
- **WHEN** the same authorized actor repeats a committed Stage B intent after labels change
- **THEN** it returns the allocation recorded in the original range without new changes

#### Scenario: Reuse a command ID across modes
- **WHEN** Stage A retries a Stage B command ID or Stage B retries a Stage A command ID
- **THEN** the request conflicts without returning an allocation or committing new changes

#### Scenario: Current authority or original actor does not match
- **WHEN** an ordinary Member, former or successor coordinator, another owner, a caller in another Team, or a caller for a closed Team attempts a Stage B retry
- **THEN** the request is denied or conflicts without returning an allocation or writing events

#### Scenario: Fresh write loses authority or its binding
- **WHEN** current authority or seat binding changes after preparing a fresh write
- **THEN** transaction-time validation rejects the complete batch

#### Scenario: Worker observation changes without a ledger change
- **WHEN** the coordinator's credential no longer matches the live Worker observation after request authentication
- **THEN** a pending fresh write is rejected at the commit check, and neither retry entry point returns the recorded allocation

### Requirement: Share effective Roles across Team reads

Team projections SHALL share one ordered effective-Role lookup. It SHALL
include added Roles for authorized picker, Member discovery, Team list role
consumers, seat ordering and compatible older CLI reads. The original
Formation snapshot and visibility contracts SHALL remain unchanged.

#### Scenario: Start a same-Formation follow-on
- **WHEN** a follow-on is created with a definition that omits the original Team's added Roles
- **THEN** none of those Roles is inherited into the follow-on

### Requirement: Gate Role additions with existing Ledger reader leases

Stage B SHALL reuse ADR 0005's reader leases and monotonic Event version activation. An incompatible live reader SHALL block activation and Role-plus-seat writes. The write transaction SHALL reject atomically without changing Roles, seats, command results or existing work. Admission SHALL reject readers missing an activated version. A new mechanism SHALL require a demonstrated gap in the existing registry.

#### Scenario: Old and new readers overlap
- **WHEN** an old reader with a live lease lacks the Role Event version and a capable reader receives a valid Role-plus-seat command
- **THEN** the gate rejects the entire command with the existing typed unavailable classification
- **AND** no Role Event, seat, effective Role, command result or change to existing Tasks is committed

#### Scenario: Activation after old readers retire or expire
- **WHEN** incompatible readers retire or their leases expire and the registry performs activation with only compatible live readers
- **THEN** the new version becomes active and a valid Role-plus-seat command can commit atomically
- **AND** compatible readers reconstruct the same Roles, seats and continuing Tasks after restart

#### Scenario: Registration activates before the first Stage B write
- **WHEN** a compatible reader registers and durably activates the Role event version
- **THEN** an incompatible binary cannot reopen the same Ledger even if no Role event has been written
- **AND** before activation, reader admission remains available under the existing compatibility policy

#### Scenario: Old reader returns after activation
- **WHEN** an incompatible reader attempts admission after the new version is activated, including after all previous readers retire or before the first Role Event is written
- **THEN** admission fails with the existing incompatible-reader classification and the reader cannot serve the Ledger
- **AND** activation is not removed to admit the old reader

#### Scenario: Coordinator Role modification
- **WHEN** an additive request attempts to replace the coordinator or redefine an existing Role
- **THEN** it is rejected with no Role or seating changes
