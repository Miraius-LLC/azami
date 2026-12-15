# Task terminology

## Purpose

Use Task consistently for Azami's bounded work while preserving existing
Ledger, transport and a clear public-interface cutover across the rename.

## ADDED Requirements

### Requirement: Name the work unit Task

The domain and current user-facing documentation SHALL call the bounded
work unit Task. The CLI SHALL expose task create, close, cancel and reports
without an assign alias. Task wait SHALL remain owned by its separate
feature and SHALL NOT be advertised before implementation.

#### Scenario: Use the new task object

- **WHEN** a caller invokes an implemented task action
- **THEN** it has the same authority and lifecycle semantics as its former assign operation
- **AND** removed assign paths fail normal argument validation without mutation

### Requirement: Preserve stored work across the rename

The rename SHALL preserve stored Event kinds, versions, payload names,
SQL schema and all existing identifiers. Task conversions SHALL occur at
read/write boundaries. New writes SHALL retain the existing compatible
encodings, including retry identities, without a migration for terminology.

#### Scenario: Replay a v0.0.2 Ledger

- **WHEN** the renamed implementation opens a supported v0.0.2 Ledger
- **THEN** replay preserves work state, ownership, reports, handovers, cancellations and delivery evidence with identical IDs
- **AND** replaying a committed command retains its result without duplicate Events

#### Scenario: Write after the rename

- **WHEN** a Task operation writes an existing supported Event version
- **THEN** its persisted kind, field names, identity and intent encoding remain compatible with the pre-rename format

### Requirement: Retain protocol v1 compatibility names

Protocol v1 RPC routes, messages, fields, enum values, type URLs and field
numbers SHALL remain unchanged by this rename. Task vocabulary SHALL map
to those transport representations without a new capability or version.

#### Scenario: Mix old and new peers

- **WHEN** v0.0.2 CLI or Worker peers communicate with a renamed server, or renamed peers use a v0.0.2 server
- **THEN** existing Task create/report/read/close/cancel and delivery/receipt operations retain their routes, payload interpretation, error classification and authentication behavior
- **AND** mixed-version Run start is outside the supported scope because Formation text is parsed by the server
- **AND** shell command compatibility is not inferred from wire compatibility

### Requirement: Expose only Task names in the new CLI

The CLI SHALL use --task instead of --assignment without an alias, and
Task-shaped JSON keys and registered error codes without duplicate legacy
names. Wire error codes SHALL remain unchanged and be mapped at CLI output.
Exit status, retry safety and unrelated output values SHALL be preserved.

#### Scenario: Read a wire response through the new CLI

- **WHEN** a response contains assignment_id or a registered assignment-shaped error code
- **THEN** CLI output exposes task_id or its registered Task code with unchanged ID value, exit and retry classification
- **AND** nested JSON names and structured enum values use the corresponding Task vocabulary

#### Scenario: Follow obsolete Worker instructions

- **WHEN** an agent uses report --assignment with the new CLI
- **THEN** ordinary argument validation rejects the obsolete selector without mutation
- **AND** current Worker instructions use --task, requiring matching CLI installation at cutover

### Requirement: Generate Task IDs without rewriting existing identity

New server creations SHALL generate IDs beginning task:. Existing IDs
SHALL be accepted unchanged, including assignment: values returned by old
servers. Retried committed creation SHALL return its original ID without
a duplicate Event or a prefix-induced intent conflict.

#### Scenario: Retry across the upgrade

- **WHEN** a creation committed before upgrade is repeated with the same command identity and intent
- **THEN** the original assignment: ID is recovered unchanged
- **AND** new work committed by the upgraded server uses task: IDs

### Requirement: Rename Formation defaults without changing version

The public Formation parser SHALL retain version 1 and accept only
task_defaults as the defaults table. Files without that table SHALL
require no edit. The CLI SHALL reject assignment_defaults with its source
line/column and instructions to rename it to task_defaults while retaining
version 1. Stored definitions SHALL decode through frozen storage DTOs.

#### Scenario: Explain the obsolete key to the CLI user

- **WHEN** a local Formation file contains assignment_defaults
- **THEN** CLI validation fails before Run start dispatch and identifies the key's line/column and replacement task_defaults
- **AND** human and JSON diagnostics provide the correction without printing the whole file
- **AND** the server independently validates direct requests; no new protocol detail is required

#### Scenario: Keep defaults-free files usable

- **WHEN** a valid version 1 file omits defaults or uses task_defaults
- **THEN** the new parser preserves the existing empty or supplied defaults semantics
- **AND** old stored assignment_defaults snapshots still replay without TOML parsing

### Requirement: Resolve unknown creations before crossing versions

Upgrade and rollback guidance SHALL require resolving unknown Run start
and Task creation outcomes with the current toolchain and original intent
before replacing binaries. It SHALL NOT suggest fresh command IDs to bypass
uncertainty. Raw Formation edits SHALL NOT be described as identical Run
start retries. Task creation retries across upgrade SHALL still recover
the committed original ID after authority and intent validation.

#### Scenario: The Run start result is unknown

- **WHEN** the original Run start may have committed before a planned upgrade or rollback
- **THEN** the user checks the affected Run and reconciles the original command under the current toolchain before continuing
- **AND** changing the defaults key or creating a fresh command is not prescribed as recovery

#### Scenario: Roll back after creating new-prefix work

- **WHEN** a new server has created task-prefixed work and rollback is planned
- **THEN** unknown creations are settled before reverting and old readers preserve those IDs
- **AND** guidance states that an unmodified old server is not guaranteed to replay new-prefix creation commands
- **AND** an empty Report list is not treated as proof that creation failed

### Requirement: Distinguish Azami Tasks from runtime tasks

Azami-authored native delivery headers SHALL identify the work as Azami
Task in English or Azami の Task in Japanese, with Run, Member and Task
IDs. User-authored content and correlation evidence SHALL remain verbatim.

#### Scenario: Deliver to a Codex or Claude Code session

- **WHEN** the Worker renders the work instruction
- **THEN** the header distinguishes Azami's Task from the runtime's own Task features
- **AND** report instructions use --task with the exact Task ID, and bodies and delivery markers are unchanged

### Requirement: Document one coordinated cutover

Release guidance SHALL provide one procedure for old Worker instructions,
open work, Formation files and scripts consuming JSON or error codes.
It SHALL distinguish wire connectivity from agent-command compatibility
and preserve open work and stored evidence during recovery.

#### Scenario: Resume after upgrading the toolchain

- **WHEN** an operator follows the cutover procedure
- **THEN** it covers finishing or safely recovering open work, stopping/upgrading/restarting Workers, and updating scripts and Formation files
- **AND** it explains that already delivered --assignment instructions need explicit correction and must not cause duplicate work or delivery

#### Scenario: Upgrade across separate client and server machines

- **WHEN** the Worker and CLI run on a different machine from the server
- **THEN** guidance stages artifacts from the same commit for each OS and architecture before stopping processes
- **AND** it distinguishes client-side operations from server-side deployment, readiness, and consistent Ledger backup/restore
- **AND** rollback explains that restoring the server backup loses every record written after that backup

### Requirement: Preserve usable develop revisions through the cutover

A and B MAY land separately with unchanged visible behavior. C+D and
organize-cli-by-noun SHALL enter develop in one integration candidate and
ship in the same version. This change SHALL own task create/close/cancel/
reports; organize-cli-by-noun SHALL own other command rearrangements.
Every develop revision SHALL build and support its documented workflow.

#### Scenario: Land internal preparation

- **WHEN** compatibility fixtures or internal Task identifiers land before the cutover
- **THEN** existing commands, IDs, Formation inputs and generated instructions remain usable together
- **AND** frozen fixtures verify renamed Rust fields retain persisted and wire names
- **AND** final-cutover documentation is not presented as already available

#### Scenario: Switch public interfaces

- **WHEN** new Task IDs and public Task interfaces land on develop
- **THEN** ID recovery, CLI, Worker guidance, Formation parsing and current documentation are included together
- **AND** organize-cli-by-noun is included in the same integration candidate
- **AND** no develop revision exposes a partially switched daily workflow
