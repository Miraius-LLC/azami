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
The system SHALL provide team list for all started, non-ended Teams of the authenticated Operator owner on the configured server. Authenticated Operators and current verified coordinators SHALL see the owner-scoped directory, not only their own seated Teams. Ordinary Members and invalid seats SHALL be denied. Directory access SHALL NOT grant detail or mutation authority.

#### Scenario: Coordinator sees another same-owner Team
- **WHEN** a current coordinator lists Teams and another Team with the same Operator owner is active
- **THEN** that Team appears with its ID, Team name, Formation display name and coordinator Node display name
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
The planned Member discovery interface SHALL use member coordinator [--team TEAM] and member list [--team TEAM]. Coordinator discovery SHALL follow the owner-scoped policy. Member list implementation SHALL wait for its explicit access policy; directory permission alone SHALL NOT grant roster access.

#### Scenario: Policy remains undecided
- **WHEN** member list authorization has not been approved
- **THEN** member list remains planned and are not exposed as available executable operations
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

### Requirement: Five identity and authority options
The CLI SHALL use --team, --member, --task, --machine and --operator for identity and authority. The actor SHALL come from a verified seat, never --member; --as-member and --as-team SHALL be rejected. Omitted Team/Member targets SHALL mean own context. Zero or multiple matching seats SHALL stop with guidance. Operator mode SHALL be explicit without credential fallback.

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
- **THEN** the listing remains all active same-owner Teams rather than filtering to that Team
- **AND** offline skills remain usable without seat discovery

### Requirement: Active Team name allocation
Team start SHALL accept --name and otherwise allocate from Formation id, using the lowest available -2, -3 and later suffixes on collision. Names SHALL be unique across active Teams on the server, match lowercase ASCII alphanumeric segments separated by single hyphens, and fit 63 bytes. Explicit invalid or occupied names SHALL fail without silent adjustment.

#### Scenario: Two starts from one Formation
- **WHEN** two concurrent starts omit --name for Formation azami-mini-2
- **THEN** they atomically receive distinct names azami-mini-2 and azami-mini-2-2 when neither name was occupied
- **AND** each result includes the assigned name and immutable ID

#### Scenario: Invalid default seed
- **WHEN** the Formation id cannot form a valid name seed
- **THEN** start stops with explicit --name guidance without creating a Team

#### Scenario: Ended name is reused
- **WHEN** a Team ends and another start requests its released name
- **THEN** that name can be allocated to the new Team without changing either immutable ID

### Requirement: Authorized replayable rename
Team rename SHALL accept a Team selector, --name and --command-id. Only the active Team's current coordinator or owning Operator SHALL rename it. Rename SHALL atomically record the change and release the previous name without changing seats, Tasks or existing history. Same-name rename SHALL succeed as a recorded no-op.

#### Scenario: Rename preserves ongoing work
- **WHEN** the owning coordinator renames a Team with open Tasks
- **THEN** its immutable ID, Task IDs and ongoing delivery targets remain unchanged

#### Scenario: Lost response and reused name
- **WHEN** the same actor retries the same recorded rename command after the old name has been reused or the Team ended
- **THEN** the original receipt is returned without resolving the old name to another Team
- **AND** different content under the same command ID is rejected

#### Scenario: Unauthorized rename
- **WHEN** an ordinary Member or another Team's coordinator attempts rename
- **THEN** the request fails before disclosing name-conflict details

### Requirement: Stable resolution of mutable names
Team selectors SHALL accept current active names or immutable IDs under existing visibility checks. After resolution operations SHALL pin the ID through retries. An unbound old name SHALL NOT redirect automatically; an authorized unambiguous current-name suggestion can be shown. Fresh resolution of a reused name SHALL address its current Team, and historical access SHALL use IDs.

#### Scenario: Rename during contact
- **WHEN** a contact resolves a name and that Team is renamed before submission
- **THEN** the contact retains the resolved Team ID subject to normal authority and lifecycle checks

#### Scenario: Unbound old name
- **WHEN** a caller submits an old name that no longer has an active binding
- **THEN** no operation runs through a historical alias
- **AND** guidance reveals a former Team only if the caller may discover it

### Requirement: Naming data compatibility
Name facts SHALL be versioned, with transactional uniqueness and command receipts in storage. Existing payloads and immutable IDs SHALL remain readable. Legacy unnamed Teams SHALL remain ID-addressable without read-time backfill. Unsupported servers SHALL reject name-dependent operations, and reader compatibility gates SHALL prevent unsafe naming writes or rollback.

#### Scenario: Legacy Team gains a name
- **WHEN** an authorized rename targets an active unnamed Team by ID
- **THEN** its first name is recorded without rewriting its historical start event

#### Scenario: Old server cannot name Teams
- **WHEN** a new client requests a name-dependent operation from an unsupported server
- **THEN** it fails as unsupported rather than silently creating an unnamed Team

### Requirement: Owner-scoped discovery
Directory and cross-Team coordinator lookup SHALL be scoped to the same stored Operator owner. Unknown ownership SHALL fail closed. Ordinary Members SHALL discover only their own coordinator. Foreign-owner and unknown targets SHALL be indistinguishable, including historical name suggestions. Filtering SHALL precede pagination and projection.

#### Scenario: Foreign Team is hidden
- **WHEN** a coordinator lists Teams or looks up a coordinator owned by another Operator
- **THEN** no foreign row is listed and lookup returns the same unavailable outcome as an unknown target

#### Scenario: Owner-bound cursor
- **WHEN** a directory cursor is used under a different owner context
- **THEN** it is rejected without exposing rows from the original owner

### Requirement: Task display titles
Task create SHALL accept an optional --title independent of summary and body. Authorized Task lists and team status SHALL show the nullable title alongside task_id. Existing Tasks SHALL remain readable with null title. Titles SHALL NOT change authority or trigger Herdr window changes. Explicit titles SHALL NOT be silently discarded by unsupported servers.

#### Scenario: Title and command replay
- **WHEN** a coordinator creates a Task with a title and repeats the same command ID
- **THEN** identical intent returns the original Task and changing the title conflicts

#### Scenario: Legacy and multiple Tasks
- **WHEN** authorized status contains a legacy Task and multiple titled Tasks
- **THEN** the legacy title is null and each titled Task retains its own ID and title without body-derived fallback

### Requirement: Cross-machine directory labels
The same-owner Team directory SHALL include Teams across all Nodes on the configured server. Each row SHALL expose nullable coordinator_node_name from the current coordinator's registered Node. It SHALL NOT expose window/pane names, session identifiers or extra Node metadata. Node display names SHALL NOT imply availability or act as identifiers.

#### Scenario: Coordinator on another machine
- **WHEN** a coordinator lists Teams and a same-owner active Team has its coordinator on another Node
- **THEN** that Team appears with the other Node's readable name, without window or session data

#### Scenario: Missing or disconnected coordinator Node
- **WHEN** an active Team has no seated coordinator or no readable registered Node name
- **THEN** coordinator_node_name is null with honest unavailable guidance
- **AND** a disconnected but registered Node retains its readable name without claiming readiness

#### Scenario: Coordinator moves
- **WHEN** a committed coordinator replacement moves the seat to another Node
- **THEN** subsequent directory rows use that coordinator's Node name without mixing old and new seat identities

### Requirement: Readable machine registration names
Worker join SHALL accept --name and otherwise use a valid short hostname with Team-style suffix allocation. Machine names SHALL use the Team name grammar in a separate namespace unique among non-revoked registrations. Registration IDs and credentials SHALL remain unchanged; disconnected registrations SHALL retain their names.

#### Scenario: Default machine name collision
- **WHEN** join omits --name and its valid short hostname is already registered
- **THEN** it atomically allocates the lowest available suffixed name and reports that name and immutable Node ID

#### Scenario: Invalid hostname or failed allocation
- **WHEN** the default hostname is invalid or an explicit name conflicts
- **THEN** join stops with --name guidance without consuming pairing input into a partial registration

### Requirement: Authorized machine rename
Worker rename SHALL accept --machine or equivalent positional input, --name and --command-id. Local Worker authority SHALL rename only its own saved registration; explicit Operator authority SHALL rename only owned registrations. Rename SHALL preserve IDs, bindings and replay results, and release the previous name without alias redirection.

#### Scenario: Local rename
- **WHEN** worker rename omits its machine target and has a valid saved Worker credential
- **THEN** it renames only that registration without a service restart or seat mutation

#### Scenario: Reused name retry
- **WHEN** the same machine rename command is retried after name reuse
- **THEN** it returns the original recorded result rather than resolving a different Node

### Requirement: Authorized machine filtering
--machine SHALL accept a current readable name or immutable Node ID on team list and pane list. Filters SHALL narrow existing authorized results without selecting actor authority. Team filtering SHALL match the coordinator's Node. Omission SHALL retain all authorized machines. Resolution SHALL be pinned across pages and retries.

#### Scenario: Coordinator rather than Member location
- **WHEN** team list --machine mini filters a Team whose ordinary Member is on mini but coordinator is elsewhere
- **THEN** that Team is excluded, while a Team with its coordinator on mini is included under the same-owner policy

#### Scenario: Pane visibility stays bounded
- **WHEN** pane list uses --machine for a foreign-owner or unauthorized Node
- **THEN** it reveals no new panes or registration details

#### Scenario: Rename during pagination
- **WHEN** a registered machine name changes after the first directory page
- **THEN** subsequent pages retain the resolved Node ID instead of following a reused name
