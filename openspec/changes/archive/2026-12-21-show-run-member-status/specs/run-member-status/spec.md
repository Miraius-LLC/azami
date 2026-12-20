# Run Member status

## Purpose

Let authorized callers inspect Member ownership, report evidence and window
observations together in the existing Run status command without inferring
Task progress from agent activity.

## ADDED Requirements

### Requirement: Extend the existing status snapshot

Run status SHALL preserve existing output fields and add a Member overview.
Each visible seated Member SHALL have one logical entry containing seat identity, all
currently owned open Task IDs, latest authored report metadata, latest
canceled Task metadata and window observation. Ordering SHALL be deterministic.

#### Scenario: Eight seated Members

- **WHEN** a coordinator reads a Run with eight seated Members
- **THEN** the text output has eight Member entries, including Members without open Tasks
- **AND** each row identifies its Role, Node and pane and matches the JSON overview
- **AND** at 80 and 120 display columns, long Roles and multiple Tasks wrap into Member blocks without truncating or aliasing IDs

#### Scenario: Result without closure

- **WHEN** an owned Task has a Result but has not been closed
- **THEN** it remains in open Tasks with `has_result` true
- **AND** the output does not equate open with actively working

### Requirement: Preserve cancellation and authorship distinctions

Canceled Tasks SHALL be excluded from open Tasks. The latest authored report
SHALL retain its author's identity and its Task's current state, including
cancellation. Each row SHALL retain the latest cancellation for its assigned
Tasks separately from active work. Latest SHALL be ordered by ledger sequence.

#### Scenario: Questions about canceled work

- **WHEN** two seated Members have canceled Tasks and no open Tasks, one authored Progress before cancellation and the other never reported the question
- **THEN** both rows show no open Tasks, the canceled Task ID and their window locator
- **AND** the first shows Progress associated with a canceled Task and a report-reading command
- **AND** the second shows no report without claiming no question exists
- **AND** neither row diagnoses the Member as stopped or waiting

#### Scenario: Handover preserves authors

- **WHEN** a Task with a report is handed to another Member
- **THEN** its open ownership moves to the successor
- **AND** the Task report retains the original author and is not shown as a report authored by the successor

### Requirement: Enforce overview visibility on the server

The owning Operator and active coordinator SHALL see all seated rows in their
Run. An ordinary current Member SHALL see only their own row and metadata for
Tasks they can read. Existing authorization failures and the ended Run
late-receipt exception SHALL remain unchanged. Credentials SHALL never be
substituted to obtain a broader view.

#### Scenario: Ordinary Member reads status

- **WHEN** an ordinary Member requests status
- **THEN** the overview has scope `self` and only their row
- **AND** no other Member's Task, report or activity is serialized
- **AND** existing aggregate fields retain their existing meanings
- **AND** text explicitly labels the following details as self-only and distinguishes them from the existing summary without changing its visibility

#### Scenario: Ended Run

- **WHEN** an owning Operator reads an ended Run
- **THEN** final seated rows contain historical facts with live observation unavailable
- **AND** a final coordinator admitted only for late receipts receives no overview rows

### Requirement: Show observation provenance without a work verdict

Observations SHALL match the seated Node, pane and session. Output SHALL
distinguish no observation, stale continuity, unknown activity and unknown
age. It SHALL show receipt age when known, including for current continuity.
Silence, idle, blocked and working SHALL NOT be interpreted as Task progress,
completion, stopping or a request for help.

#### Scenario: Old continuous observation

- **WHEN** a pane's last accepted observation is twelve minutes old and the Worker remains live
- **THEN** the output shows current continuity and twelve-minute receipt age separately
- **AND** it does not describe the observation as recently sampled

#### Scenario: Missing and stale observations

- **WHEN** one pane has never been observed, another has stale retained evidence and a third has no activity value
- **THEN** they display no observation, stale evidence and unknown activity respectively
- **AND** unknown age is not rendered as zero or recent

#### Scenario: Replaced session

- **WHEN** the observed pane session differs from the seat's recorded session
- **THEN** the row shows unavailable observation with session mismatch
- **AND** it does not attribute the replacement's activity to the seated Member

### Requirement: Receipt timing reflects accepted pane evidence

Receipt time and age SHALL be volatile server evidence, not ledger facts or
provider sample time. Only an accepted snapshot or update for that pane SHALL
refresh receipt timing. Unknown timing SHALL remain unknown.

#### Scenario: Heartbeats and unrelated changes

- **WHEN** heartbeats, duplicate reports or updates for other panes arrive
- **THEN** the pane's receipt age is not refreshed
- **AND** an accepted snapshot for that pane can refresh receipt age without claiming a new provider sample

#### Scenario: Restart

- **WHEN** the server restarts before receiving new observations
- **THEN** ledger ownership and reports remain readable but observation is unavailable

### Requirement: Provide authorized inspection targets

Every row SHALL identify its window by Node and pane and provide supported
follow-up commands within the caller's authority. Member callers SHALL receive
commands for readable Tasks' reports; Operators SHALL receive pane inventory
guidance without an invented Operator-mode report command. Commands
SHALL preserve caller scope and explicit origin, quote identifiers safely,
and omit credentials. Bodies and window transcripts SHALL NOT be fetched.

#### Scenario: Evidence is insufficient

- **WHEN** a row shows idle activity and no Result
- **THEN** the caller can identify the window and inspect authorized reports
- **AND** the output explains that activity does not establish Task progress
- **AND** it makes no claim to detect an unreported question inside the window

### Requirement: Preserve baseline compatibility

The overview SHALL be an additive optional protocol and JSON field gated by
`formation.run-member-status`. Unsupported servers SHALL retain successful
baseline status with explicit overview unavailability. No stored Event,
database schema or Worker message SHALL change.

#### Scenario: Older development server

- **WHEN** a new CLI reads a 0.0.3-dev server without the capability
- **THEN** baseline status succeeds and overview is `unavailable` with reason `unsupported`
- **AND** it is not represented as an empty supported Run

#### Scenario: Old client and stored data

- **WHEN** an old client reads a new server using an existing database
- **THEN** existing status fields and stored records retain their meanings
- **AND** the client can ignore the new optional field

#### Scenario: Inconsistent capability advertisement

- **WHEN** a server advertises the capability but omits its overview message
- **THEN** the client returns a typed protocol-incompatibility failure instead of an empty success
