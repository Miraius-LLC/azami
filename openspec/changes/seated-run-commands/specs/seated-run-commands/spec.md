## Purpose

Enable intentional use of seated authority for Run operations and let a coordinator add colleagues without interrupting current Tasks.

## ADDED Requirements

### Requirement: Select authority before credential lookup

Dual-authority commands SHALL require explicit Member-mode intent and SHALL preserve Operator defaults. `run seat --add` SHALL use the same authority selection as normal `run seat`: explicit `--as-member` selects Member mode; otherwise Operator credentials are required. Omitted selectors SHALL follow verified member-current resolution; failures SHALL NOT switch actors, distribute Operator tokens, or retry with another credential.

#### Scenario: Unique current seat
- **WHEN** an intentionally Member-mode command omits selectors and exactly one active seat is verified
- **THEN** missing selectors are filled from that seat and normal credential and authority validation follows

#### Scenario: Ambiguous omitted selection
- **WHEN** a Member-mode command omits either selector and there are zero or multiple verified active seats matching the supplied selectors
- **THEN** dispatch stops with typed guidance and does not choose between multiple matching seats

#### Scenario: Mismatched or unverified explicit selection
- **WHEN** supplied selectors do not match the caller's verified current binding or verification fails
- **THEN** dispatch stops without overwriting the selection or switching actors

#### Scenario: Coordinator explicitly selects one of two Runs
- **WHEN** the same caller has coordinator seats in two active Runs and supplies both Run and Member selectors for one of those seats
- **THEN** normal binding and authority validation permits an otherwise valid coordinator command in the selected Run
- **AND** the other seat does not cause an ambiguity rejection and the other Run remains unchanged

#### Scenario: Operator authentication fails
- **WHEN** an Operator-mode Run command lacks usable Operator credentials
- **THEN** it preserves the failure and gives static member-current guidance without executing as a Member

### Requirement: Allow minimal pane discovery by active Members

An active Member SHALL be able to read minimal pane inventory for the deployment through its Run-scoped authority. Output SHALL expose only Node/pane IDs, labels, freshness, eligibility and bounded guidance; it SHALL NOT expose other Runs' seating, Task bodies, raw session identifiers or credentials. This permission SHALL NOT grant seating mutation authority.

#### Scenario: Ordinary Member lists new panes
- **WHEN** a verified ordinary Member intentionally lists panes
- **THEN** available unseated panes on enrolled Nodes are visible with readiness guidance and no Operator token is required

#### Scenario: Old server or stale authority
- **WHEN** the read capability is absent or the Member no longer has a current seat
- **THEN** the read fails with the owning typed compatibility or authority failure without an Operator fallback

### Requirement: Expose coordinator Run authority

The current coordinator SHALL be able to seat Members, end its Run subject to existing lifecycle rules, and start a same-Formation follow-on using the source Run. Ordinary Members SHALL remain unable to perform these mutations. Operator permissions SHALL remain unchanged. The original verified actor SHALL be recorded for each write and revalidated at commit.

#### Scenario: Coordinator starts a follow-on
- **WHEN** the current coordinator starts a definition with the same Formation ID and an active authorized source Run
- **THEN** the new Run inherits the owner and records the coordinator actor and source Run
- **AND** output distinguishes source and new Run without migrating Tasks or silently switching context

#### Scenario: Coordinator loses authority during preparation
- **WHEN** the caller's coordinator seat changes before commit
- **THEN** the write is rejected and no mutation is recorded under an Operator identity

#### Scenario: Ordinary Member attempts a write
- **WHEN** an ordinary Member attempts start, seat, end or add-only seating
- **THEN** authority is denied without changing Run or seating state

### Requirement: Add Members to vacant Roles in one command

`run seat --add` SHALL support one atomic addition of multiple ready panes to existing vacant Roles, authorized by the current coordinator or explicit owning Operator. It SHALL return Run, command and added identities. It SHALL NOT vacate occupied seats, end or replace the Run, close/cancel Tasks, or change existing Task and Delivery ownership.

#### Scenario: Add four ready panes
- **WHEN** the coordinator selects four unique ready panes and four existing vacant Roles
- **THEN** all four Members are added to the same Run in one command
- **AND** existing Tasks, reports, bindings and Delivery states remain unchanged

#### Scenario: Added Member completes the normal work loop
- **WHEN** the coordinator assigns a new Task to an added Member and that Member runs inbox and report from its own verified pane
- **THEN** inbox returns the new Task and its report is accepted under that Member in the same Run without an Operator token
- **AND** pre-existing Tasks remain open with their original identities, assignees and Delivery ownership and can continue receiving reports

#### Scenario: Added Member authority is used from another binding
- **WHEN** a caller on another Node or in another pane attempts inbox or report using the added Member's selectors
- **THEN** binding verification denies access without returning that Member's inbox or recording a report
- **AND** no Operator credential fallback occurs

#### Scenario: Added Member attempts normal work after Run end
- **WHEN** the added Member attempts inbox or report after its Run has ended
- **THEN** active-seat authorization rejects the command without returning inbox contents or recording a report
- **AND** existing exceptional late-Receipt handling is not broadened to these commands

#### Scenario: Role is absent or occupied
- **WHEN** Stage A receives an unknown or occupied Role
- **THEN** the whole command is rejected with guidance identifying the authorized selection problem and no hidden follow-on Run

### Requirement: Separate automatic additions from explicit seating plans

`run seat --add ROLE@LABEL ...` SHALL generate Member IDs deterministically and
add only to existing vacant Roles. It SHALL reject combination with `--seat`,
`--vacate` or `--reseat` before I/O. Normal `--seat ROLE=MEMBER@LABEL` SHALL
retain its explicit-ID plan semantics and SHALL NOT infer automatic IDs.
The public `member add` command SHALL be removed when this design is implemented;
`member current` SHALL remain available.

#### Scenario: Reject a mixed plan before dispatch
- **WHEN** `--add` is combined with `--seat`, `--vacate` or `--reseat`
- **THEN** parsing fails without credential lookup or a seating mutation
- **AND** no flag ordering can turn additions into replacements

#### Scenario: Keep syntax and occupied-seat rejection distinct
- **WHEN** an auto-ID `ROLE@LABEL` is passed to `--seat`, or an occupied Role is selected with `--add`
- **THEN** the command rejects the respective invalid syntax or occupied Role without replacement

#### Scenario: Explain all three intents in one help page
- **WHEN** a caller reads `run seat --help` in English or Japanese
- **THEN** it distinguishes add-only automatic IDs, explicit replacement and removal, with valid examples
- **AND** it shows four additions, vacant-Role prerequisites, `pane list --as-member`, evidence-based identity preparation and explicit Run selection

### Requirement: Preserve retry and concurrency semantics

Membership additions SHALL retain one command identity and canonical selection intent. Committed retries SHALL return the original result before resolving changed labels. Changed intent SHALL conflict. Fresh binding and seating preconditions SHALL be checked atomically; no partially added batch SHALL be visible.

#### Scenario: Response is lost and labels change
- **WHEN** an authorized caller retries a committed addition with its original command ID and selection intent
- **THEN** the recorded result is returned without creating extra Members or depending on the labels' current meaning

#### Scenario: Replay an addition recorded under the old command spelling
- **WHEN** an authorized caller supplies the original command ID, actor scope and ordered additions through `run seat --add` for an operation recorded by `member add`
- **THEN** the unchanged canonical add-only intent and ID derivation return the original Member/Node/pane identities before label resolution
- **AND** no new seating Events or duplicate Members are created, while changed intent still conflicts

#### Scenario: Concurrent selection changes
- **WHEN** a target binding changes or another command occupies a selected Role before commit
- **THEN** the complete addition fails under existing conflict rules without altering unrelated Tasks

### Requirement: Share actionable pane readiness guidance

Pane listing and `run seat --add` SHALL reuse expose-formation-cli readiness states and evidence-based remedies. Pending identity, stale observations and ambiguous labels SHALL prevent affected mutations. Terminal guidance SHALL be localized; JSON SHALL expose stable codes and English next actions without secrets.

#### Scenario: Agent has not established identity
- **WHEN** an observed target lacks a verified agent identity
- **THEN** it cannot be seated and guidance recommends a first agent turn only when supported by observation evidence

#### Scenario: Duplicate pane labels
- **WHEN** a requested label identifies more than one pane
- **THEN** the batch is rejected without guessing and guidance requests unique labels and a refreshed pane list

### Requirement: Extend effective Roles in Stage B after Stage A

In Stage B, after Stage A, `run seat --add` SHALL accept explicit new non-coordinator Roles and their initial seats in one atomic command. It SHALL preserve original Formation start facts and existing work, record additive versioned Role facts, and replay effective Roles deterministically. Without Stage B support, this operation SHALL fail without creating Roles or seats.

#### Scenario: No vacant Roles remain
- **WHEN** Stage B is enabled and the coordinator explicitly requests four new non-coordinator Roles with ready seats
- **THEN** all Roles and seats are added in the existing Run without migrating or stopping current Tasks

#### Scenario: Historical replay and incompatible reader
- **WHEN** a reader opens a Ledger containing Role additions
- **THEN** a supported reader reconstructs the same effective Roles, seats and unchanged Tasks
- **AND** an incompatible reader refuses under the declared storage compatibility policy rather than ignoring the additions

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

#### Scenario: Old reader returns after activation
- **WHEN** an incompatible reader attempts admission after the new version is activated, including after all previous readers retire or before the first Role Event is written
- **THEN** admission fails with the existing incompatible-reader classification and the reader cannot serve the Ledger
- **AND** activation is not removed to admit the old reader

#### Scenario: Coordinator Role modification
- **WHEN** an additive request attempts to replace the coordinator or redefine an existing Role
- **THEN** it is rejected with no Role or seating changes
