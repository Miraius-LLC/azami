## Purpose

Provide a single staged command contract for Team-based agent workflows while
preserving verified authority, readable history and honest help.

## ADDED Requirements

### Requirement: Stage 1 syntax and help
The CLI SHALL implement the Stage 1 command table in design.md as its sole syntax contract, with shared operational verb meanings and member add/delete/move, member show and task list/write/read. Obsolete run, member current/self, root report/inbox, task report/reports and caller-supplied actor flags SHALL NOT remain aliases. Unimplemented Stage 2 commands SHALL NOT appear in help or completion.

#### Scenario: Help follows the shipped tree
- **WHEN** root help is displayed
- **THEN** it begins with self-default and --team narrowing guidance, shows azami --version and points human preparation to help setup
- **AND** it does not advertise message, rename, title or readable naming features before they ship

### Requirement: Verified context and multiple-seat reads
Authority SHALL derive from verified seats unless supported --operator is explicit. Writes SHALL require one eligible seat and retain its binding through execution. Reads SHALL not choose arbitrarily among own seats. member show SHALL return all matching verified own seats when its Member target is omitted, including an empty result with guidance.

#### Scenario: Multiple own seats
- **WHEN** member show omits selectors and two verified seats exist
- **THEN** both seats appear with Team/Member scope and --team narrowing guidance

#### Scenario: Ambiguous write
- **WHEN** a write cannot resolve one eligible acting seat
- **THEN** it stops before mutation and never selects authority from --member or --task

#### Scenario: Binding changes
- **WHEN** the verified pane/session binding changes before a write
- **THEN** execution stops without writing through a replacement seat

### Requirement: Explicit operation targets
team close and team abandon-input SHALL require explicit Team targets. task cancel, task close and task wait SHALL require explicit Tasks. task create SHALL require an explicit recipient Member. In Stage 2, irreversible Team writes, including close, rename and abandon-input, SHALL require an explicit immutable Team ID. A unique default SHALL NOT satisfy these requirements.

#### Scenario: One Task is not implicit cancellation
- **WHEN** task cancel omits its Task and only one eligible Task exists
- **THEN** it rejects the invocation with explicit-target guidance

#### Scenario: Coordinator accepts or monitors work
- **WHEN** a coordinator invokes task close or task wait without a Task
- **THEN** it asks for explicit Tasks rather than choosing work created or held by that coordinator

### Requirement: Owned Task default
task write/read SHALL infer an omitted Task only from exactly one open non-canceled Task currently assigned to the verified actor in an unambiguous Team context. Created-by history SHALL NOT define ownership. Explicit IDs SHALL retain the verb's existing historical access rules.

#### Scenario: Held versus created
- **WHEN** a coordinator has created multiple Tasks for others and holds no Task
- **THEN** task write/read without --task stops instead of selecting a created Task

#### Scenario: One held Task has a Result
- **WHEN** exactly one held Task remains open with a recorded Result
- **THEN** it remains eligible for inference subject to normal authorization

### Requirement: Selectors and positional equality
The common selectors SHALL be --team, --member, --task, --machine and --operator as admitted by the table. The primary positional target SHALL equal its named form; conflicting forms SHALL fail before action. Stage 1 team create SHALL reject a positional source Team; --team alone selects its source, and future positional content is a new name.

#### Scenario: Equal or conflicting Task inputs
- **WHEN** positional and --task inputs are provided together
- **THEN** equal resolved targets are accepted and different targets fail without mutation

#### Scenario: Administrative evidence
- **WHEN** team abandon-input names an explicit Team and --delivery
- **THEN** the operation verifies that evidence belongs to the current coordinator’s or owning Operator’s Team
- **AND** --delivery remains a local recovery input, not a global sixth selector

### Requirement: Authorized listings and lookup-only coordinator
team list SHALL include all active same-owner Teams across Nodes visible to an Operator or current coordinator. pane list SHALL retain its existing visibility. Both SHALL reject --team and apply optional --machine only as an authorized Node filter. member show coordinator SHALL be lookup-only in Stage 1; cross-Team contact and message operations are deferred.

#### Scenario: Machine filter
- **WHEN** team list filters by an immutable Node ID
- **THEN** it matches the coordinator's Node, not any ordinary Member, without exposing foreign-owner Teams

#### Scenario: Coordinator stdin cannot send
- **WHEN** nonempty redirected stdin is supplied to member show coordinator
- **THEN** it rejects the body without sending or creating work

### Requirement: Stable data and truthful compatibility
Stage 1 SHALL preserve immutable IDs, historical payloads, snapshots, wire tags and recorded intent. Team public output SHALL translate only defined schema vocabulary, preserving user text, exit status and retry safety. Unsupported new read capabilities SHALL report unsupported rather than fabricated empty results. Stage 2 persistence changes SHALL require separate compatibility gates.

#### Scenario: Seated creation retry after source Team end
- **WHEN** the original seated actor retries recorded creation with its original command ID and content after the source Team ends and no current seat can establish that actor
- **THEN** the CLI refuses the write with team show guidance, including explicit Operator inspection
- **AND** it preserves the recorded result and creates no Team

#### Scenario: General write replay across renamed syntax
- **WHEN** Task create/write/close/cancel or Team create/close is retried through the new CLI with verified original authority, the original command ID and unchanged recorded content
- **THEN** it returns the recorded result using the existing replay contract, without adding an intent version or changing the storage/wire contract
- **AND** changing the recorded content with the same command ID produces a conflict without another write

#### Scenario: Legacy server and deferred names
- **WHEN** a server lacks new directory support
- **THEN** the client reports unsupported
- **AND** Stage 1 never invents a stored Team or machine name to fill unavailable fields

### Requirement: Atomic Member batch operations
member add/delete/move SHALL apply one complete seating plan atomically. Repeated entries SHALL not become independent writes. Add SHALL never evict implicitly; delete SHALL retain history and existing removal guards; move SHALL retain Member/session identity. Stage 1 SHALL reject --plan and mixed operations. Move SHALL reject Members with unfinished Tasks and use destination-first ROLE=MEMBER entries.

#### Scenario: Swap two Members
- **WHEN** member move contains two valid entries swapping occupied Roles
- **THEN** both moves commit together with unchanged Member IDs, or neither commits

#### Scenario: Failed batch addition
- **WHEN** one entry conflicts with an occupied Role in an add batch
- **THEN** the entire plan fails without adding any other Member

#### Scenario: Legacy seating command retry
- **WHEN** new membership syntax attempts a recorded legacy command ID
- **THEN** it rejects the old intent version without mutation and does not translate replay intent

#### Scenario: Mixed plan is unavailable
- **WHEN** --plan is supplied in Stage 1
- **THEN** it is rejected without any seat change

#### Scenario: Unfinished work prevents moving
- **WHEN** a Member in a move batch holds an unfinished Task
- **THEN** the entire batch is rejected

### Requirement: Common verbs and coordinator target
The operational CLI SHALL use the shared twelve verb meanings. team create/show/close SHALL replace start/status/end, task list SHALL replace inbox, and member show coordinator SHALL replace a coordinator verb. team seat SHALL be removed. Task list SHALL retain incoming Task and cancellation visibility under existing authorization.

#### Scenario: Coordinator lookup is a show
- **WHEN** member show coordinator is invoked
- **THEN** it resolves the symbolic target under the same rules as --member coordinator and never sends content

### Requirement: Hidden finite aliases
The CLI SHALL accept ls for list on team/member/task/pane and plural teams/members/tasks/panes for those objects. Aliases SHALL compose and preserve normalized command intent, authority and results. No rm or removed-command compatibility aliases SHALL be added. User-facing generated surfaces SHALL use only canonical singular objects and verbs.

#### Scenario: Combined aliases
- **WHEN** azami teams ls is parsed
- **THEN** it selects the same operation and permissions as azami team list
- **AND** output and generated follow-up commands use the canonical spelling

#### Scenario: Hidden completion entries
- **WHEN** help, command documentation or completion suggestions are generated
- **THEN** no plural-object or ls alias entries are emitted
- **AND** completion after an explicitly typed alias still supplies canonical child options

### Requirement: Object help equivalence and no implicit operation
help OBJECT SHALL render the same localized object help as OBJECT --help, including accepted plural inputs, without remote access. A bare object SHALL return a missing-subcommand usage error without performing an operation. Removed commands SHALL NOT receive dedicated migration routing or destination guidance.

#### Scenario: Plural object help
- **WHEN** azami help members is invoked
- **THEN** it renders canonical member --help content and successful help exit status without seat discovery

#### Scenario: Bare object
- **WHEN** azami tasks is invoked without a verb
- **THEN** it returns missing-subcommand usage/help and does not list Tasks or select a seat

#### Scenario: Removed command
- **WHEN** an obsolete run command is invoked
- **THEN** normal parser rejection applies without a custom destination hint or compatibility dispatch

### Requirement: Reserved targets and explicit Task semantics
The CLI SHALL reject self and coordinator as new Member IDs regardless of case, including in team create --seat. task list SHALL expose only the caller's assigned work and cancellation notices in Stage 1. task write SHALL require --kind progress/result. task close SHALL require a Task ID, not a separately selected Result. Only add/delete/move/wait SHALL accept multiple primary positional entries.

#### Scenario: Reserved Member ID
- **WHEN** initial seating assigns coordinator as a Member ID
- **THEN** creation fails, without rejecting a Role merely named coordinator

#### Scenario: Enforce reservations for older clients
- **WHEN** a new seating write would introduce a Member ID equal to self or coordinator by ASCII case-insensitive comparison
- **THEN** the server rejects the entire write with `reserved_member_id`, including fills for new Roles and Transfer successors
- **AND** the CLI classifies the failure as exit 2 without automatic retry and points to the relevant command help

#### Scenario: Preserve stored Member IDs
- **WHEN** a read, an authorized exact retry, or an operation on an existing Member references a historical reserved ID
- **THEN** the server retains the recorded Member identity and applies the existing authorization and replay rules

#### Scenario: Explicit blank target

- **WHEN** the caller explicitly supplies an empty or whitespace-only target
- **THEN** the CLI rejects the input before seat selection and points to the verb's help

#### Scenario: Task creation has redirected input

- **WHEN** input is already available on Unix stdin when task create starts
- **THEN** it rejects the invocation before writing and asks for the details in --summary, without waiting for input

#### Scenario: Another Member's work
- **WHEN** task list targets another Member
- **THEN** it rejects the target without returning that Member's work

### Requirement: Complete Stage 1 surface cutover
Implementation SHALL align help, docs, README, both skills, delivered Task text, error next commands and CONTEXT.md with the sole table. An automated Azami check SHALL reject removed syntax in current docs/skills with narrow explicit historical exceptions. Recovery abandon-input SHALL be hidden from routine help/completion but documented in help setup.

#### Scenario: Obsolete skill example
- **WHEN** a removed command remains in a current skill example
- **THEN** the automated check fails

#### Scenario: Hidden recovery help
- **WHEN** routine Team help is generated
- **THEN** abandon-input is absent, while its explicit --help and help setup recovery guidance remain accessible

#### Scenario: Upgrade retry guidance
- **WHEN** upgrade guidance explains in-flight command recovery
- **THEN** it requires legacy seating retries to finish with the old CLI
- **AND** it permits general writes through the new CLI with the original command ID and unchanged content, while the original authority can still be verified
