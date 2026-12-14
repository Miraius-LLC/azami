## Purpose

Provide recognizable Team commands and authorized Member inspection while
preserving existing identities, stored history, and transport compatibility.

## ADDED Requirements

### Requirement: Team command surface
The CLI SHALL expose team start, status, seat, end and abandon-input, use --team selectors, and expose member self for own-seat discovery. It SHALL reject obsolete run commands, --run flags and member current rather than accepting aliases.

#### Scenario: Seating mode survives the rename
- **WHEN** a coordinator invokes team seat --add with valid vacant roles
- **THEN** existing atomic seating and command replay rules apply unchanged
- **AND** mixing add with replacement or removal remains rejected

#### Scenario: Discovery and obsolete spelling
- **WHEN** an agent invokes member self
- **THEN** it resolves its unique verified seat or stops with selection guidance if zero or multiple seats match
- **AND** the old member current spelling is not an alias

### Requirement: Persisted identities and history
The system SHALL preserve stored payloads, snapshots, command fingerprints, identifiers and transport contracts. Existing and newly generated Team IDs SHALL retain the existing run: format. Public terminology changes SHALL NOT rewrite user text or opaque values.

#### Scenario: Recorded creation replay after rename
- **WHEN** the original actor repeats a recorded creation with the same command ID and content after the rename, including after the Team ends
- **THEN** the original recorded identity and result are returned without another Team

#### Scenario: Existing Formation and ledger
- **WHEN** the new version opens an existing supported ledger and Formation file
- **THEN** stored history and definitions remain readable without renaming their keys or editing IDs

### Requirement: Public structured terminology
Public schema-defined Run names SHALL become Team names, including run_id to team_id, source_run_id to source_team_id and status scope run to team. Error codes SHALL use the corresponding Team vocabulary while preserving exit status and retry safety. Public legacy fields SHALL NOT be duplicated as aliases.

#### Scenario: Structured result contains an old ID
- **WHEN** an existing run: identifier is rendered in a new CLI result
- **THEN** it appears unchanged under team_id
- **AND** user-authored report text, numeric values and null semantics remain unchanged

### Requirement: Targeted Member visibility
The CLI SHALL support member show --member MEMBER_ID using the selected Team's authorized status projection. The target SHALL NOT select the acting identity. Coordinators and owning Operators can inspect currently seated Members; ordinary Members can inspect only themselves. Authority selection SHALL NOT fall back between Member and Operator modes.

#### Scenario: Ordinary Member requests another identity
- **WHEN** an ordinary Member requests a different Member ID
- **THEN** the same permission failure is returned whether the target exists or not
- **AND** no other Member's row or existence is disclosed

#### Scenario: Coordinator selects a row
- **WHEN** an authorized coordinator requests a currently seated Member
- **THEN** the result contains that Member's shared status row, including its seat, open Tasks and latest authored report metadata
- **AND** report-body redaction, cancellation, observation and ended-Team rules match the shared status policy

#### Scenario: Symbolic target
- **WHEN** --member coordinator resolves to the selected Team's coordinator
- **THEN** the caller remains the verified actor and gains no coordinator authority

### Requirement: Honest compatibility limits
Existing operations SHALL retain their wire compatibility. A targeted Member read SHALL report an unavailable overview when the server lacks the shared status capability, rather than inventing a row or reporting the target absent. Syntax upgrades SHALL document coordinated CLI, Worker and skill replacement.

#### Scenario: Older server lacks summary support
- **WHEN** a valid target read encounters a server without the shared overview capability
- **THEN** the result identifies unsupported availability and does not claim the target does not exist

### Requirement: Server-wide active-Team directory
The system SHALL provide team list for all started, non-ended Teams on the configured server. Authenticated Operators and current verified coordinators SHALL see the complete directory, not only their own Teams. Ordinary Members and invalid seats SHALL be denied. Directory access SHALL NOT grant detail or mutation authority.

#### Scenario: Coordinator sees another owner's Team
- **WHEN** a current coordinator lists Teams and another owner has an active Team
- **THEN** that Team appears with only its ID and Formation display name
- **AND** its Member, Task, report and configuration details remain protected

#### Scenario: Ordinary Member is denied
- **WHEN** an ordinary Member requests the directory
- **THEN** authorization fails independently of whether other Teams exist
- **AND** the result is not a filtered own-Team list

#### Scenario: Lifecycle and shared Formation
- **WHEN** two active Teams use the same Formation and a third Team has ended
- **THEN** the two active Teams have separate directory rows and the ended Team is absent

### Requirement: Explicit and complete directory reads
Directory reads SHALL disclose their selected authority, enforce it server-side on every page and preserve bounded pagination without silent truncation. Unsupported servers SHALL return unsupported, not an empty or own-Team listing. Existing wire contracts SHALL remain unchanged by the additive directory capability.

#### Scenario: Explicit coordinator source
- **WHEN** team list uses --team to disambiguate a verified coordinator seat
- **THEN** that Team supplies authority but does not filter directory rows
- **AND** no Operator fallback occurs

#### Scenario: Page failure
- **WHEN** a complete directory read cannot retrieve a subsequent page
- **THEN** it reports failure rather than claiming the partial listing is complete

#### Scenario: Unsupported directory
- **WHEN** the server lacks the active-Team directory capability
- **THEN** the CLI reports unsupported and does not substitute discovered seats

### Requirement: Object-local agent operations
The CLI SHALL expose task report and member inbox and reject the obsolete root report and inbox commands without aliases. The move SHALL preserve report stdin, Task selection, command replay, authority, exit status and retry safety, and inbox's scope across the Member's incoming Tasks.

#### Scenario: New report path
- **WHEN** a Member submits a report through task report with --task and stdin
- **THEN** the existing report contract applies using the new --team selector
- **AND** the root report spelling is rejected

#### Scenario: Member inbox scope
- **WHEN** a Member invokes member inbox
- **THEN** incoming work is not narrowed to a single Task
- **AND** the root inbox spelling is rejected

### Requirement: Reserved Team-scoped Member command shapes
The planned Member discovery interface SHALL use member coordinator [--team TEAM] and member list [--team TEAM]. Their implementation SHALL wait for an explicit access policy defining authorized callers and visible fields. Directory permission alone SHALL NOT authorize either operation.

#### Scenario: Policy remains undecided
- **WHEN** Team-scoped Member discovery authorization has not been approved
- **THEN** these shapes remain planned and are not exposed as available executable operations
- **AND** no cross-Team Member disclosure is inferred from team list access

### Requirement: Coordinator lookup defaults to the caller's Team
When coordinator or member list omits --team, the CLI SHALL use verified seat selection to resolve exactly one eligible Team. Zero seats or seats in multiple Teams SHALL stop with explicit-Team guidance without choosing a target. Resolution SHALL preserve binding checks and SHALL NOT grant authorization or trigger authority fallback.

#### Scenario: Unique own Team
- **WHEN** coordinator or member list omits --team and verified seat selection resolves one Team
- **THEN** that Team becomes the displayed lookup target, subject to the approved access policy

#### Scenario: Multiple Teams
- **WHEN** coordinator or member list omits --team and the caller has seats in multiple Teams
- **THEN** it stops and asks the caller to specify TEAM rather than selecting one

#### Scenario: No seat
- **WHEN** coordinator or member list omits --team and no verified seat exists
- **THEN** it stops with selection guidance and does not look up an arbitrary Team

### Requirement: Four identity and authority options
The CLI SHALL use --team, --member, --task and --operator for identity and authority. The actor SHALL come from a verified seat, never --member; --as-member and --as-team SHALL be rejected. Omitted Team/Member targets SHALL mean own context. Zero or multiple matching seats SHALL stop with guidance. Operator mode SHALL be explicit without credential fallback.

#### Scenario: Target cannot select actor
- **WHEN** --member is supplied while the acting seat remains ambiguous
- **THEN** the command stops rather than acting as the target

#### Scenario: Team narrows local seats
- **WHEN** --team narrows the caller's verified seats to exactly one
- **THEN** that seat supplies authority and its binding is preserved through execution
- **AND** zero or multiple eligible seats stop without action

### Requirement: Unique owned Task default
For verbs addressing existing Tasks, omitted --task SHALL resolve only when the actor owns exactly one open non-canceled Task in the selected Team. Zero or multiple candidates SHALL stop with --task guidance. Resolution SHALL NOT use the target Member's Tasks, bypass permissions or change a resolved command during retry.

#### Scenario: One Task with a Result
- **WHEN** the actor owns exactly one open Task that already has a Result
- **THEN** omitted --task selects that Task, subject to the verb's existing authorization

#### Scenario: Ambiguous or empty work
- **WHEN** the actor owns zero or multiple eligible Tasks
- **THEN** omitted --task stops without choosing by recency

### Requirement: Primary target shorthand
Each verb SHALL have at most one primary positional target kind, equivalent to its named option. Both forms SHALL be resolved in the same verified context; equal identities SHALL be accepted and different identities rejected before action. Other identity kinds SHALL use flags. Offline skills and global listings SHALL retain their declared scope.

#### Scenario: Equal target spellings
- **WHEN** task close task:x --task task:x is parsed
- **THEN** it selects one Task with the same meaning as either spelling alone

#### Scenario: Conflicting target spellings
- **WHEN** member show member-3 --member member-4 is parsed
- **THEN** it stops with usage guidance before lookup or mutation

#### Scenario: Multi-Task wait
- **WHEN** positional Tasks and repeated --task are supplied together
- **THEN** they must resolve to the same ordered list rather than silently combining different targets

### Requirement: Symbolic Member targets and fixed intent
--member self SHALL resolve to the caller, and --member coordinator to the target Team's coordinator under its access policy. Resolution SHALL NOT select authority. Fixed-self and coordinator verbs SHALL reject incompatible Member targets. Existing literal-ID collisions SHALL NOT silently resolve to another person.

#### Scenario: Coordinator does not become actor
- **WHEN** an ordinary Member selects --member coordinator
- **THEN** existing permissions still apply to the ordinary Member as actor

#### Scenario: Directory and offline scope
- **WHEN** team list receives --team to select the calling seat context
- **THEN** the listing remains all active Teams rather than filtering to that Team
- **AND** offline skills remain usable without seat discovery
