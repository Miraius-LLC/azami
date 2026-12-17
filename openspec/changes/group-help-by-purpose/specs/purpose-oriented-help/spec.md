# Stage 1 object-oriented help

## Purpose

Guide agents to the next supported command using the authoritative Stage 1
command tree, without changing authority or exposing deferred features.

## ADDED Requirements

### Requirement: Follow the canonical Stage 1 tree

Help and skills SHALL follow rename-run-to-team's authoritative Stage 1 table.
Root help SHALL order team, member, task, pane and skills and explain object
verbs in object help. It SHALL NOT publish obsolete forms, hidden aliases or
Stage 2 features as commands.

#### Scenario: Navigate assigned work

- **WHEN** an agent reads help or its role skill
- **THEN** task list means assigned work and cancellation notices, task write records reports, task read reads bodies, member show discovers seats, and team show inspects the Team
- **AND** --member selects a target, not the acting identity; defaults and authority come from the canonical table

#### Scenario: Keep human preparation separate

- **WHEN** root help is rendered
- **THEN** human setup is one azami help setup navigation line
- **AND** the topic covers setup objects, skill maintenance and Team-scoped input abandonment for the coordinator or owning Operator

### Requirement: Provide short and detailed help

-h SHALL show a short command list; --help SHALL provide detailed guidance.
help OBJECT SHALL match OBJECT --help. Both SHALL be local and credential-free,
retaining JSON-mode text help. Bare objects SHALL remain usage errors. Version
flags SHALL be -v and --version; -V SHALL NOT be a version alias.

#### Scenario: Explain options and placement

- **WHEN** detailed help renders options
- **THEN** each spelling/value line is followed by an indented description
- **AND** --lang is documented as accepted only immediately after azami, --json retains its global placement, and target options are scoped to accepting commands

### Requirement: Finish with agent next steps

Help SHALL end with For agents / エージェントの方へ, directing coordinators to
azami skills show coordinator, Members to azami skills show member and callers
with unknown seats to azami member show. It SHALL say already loaded relevant
skills need not be reread.

#### Scenario: Reuse loaded guidance

- **WHEN** an agent reads either root help length or object help
- **THEN** the final section gives the applicable next command without requiring redundant skill loading
- **AND** no examples or footer appear after it

### Requirement: Reference local documentation without probing

Detailed root help SHALL reference configuration files, Worker logs and the
environment-variable documentation without inspecting services, user paths or
secret values. Platform availability SHALL follow the built command tree.

#### Scenario: Locate configuration and logs

- **WHEN** detailed help is read offline
- **THEN** it states the documented XDG/HOME configuration fallback and system file, points to configuration/key documentation, and gives worker status as the platform log-command source where supported
- **AND** macOS service logs and Linux user-journal references are distinguished; unsupported platforms use setup guidance

### Requirement: Preserve safe workflow guidance

Detailed help and skills SHALL distinguish Result-only task wait from --progress,
require task write --kind progress/result and direct report-body reads to task
read. Missing work SHALL lead through task list, member show and team show before
unresolved delivery concerns go to human Worker diagnosis.

#### Scenario: Check before escalating

- **WHEN** work seems missing
- **THEN** guidance checks unread work, seats and cancellation; blocked checks go to the coordinator without Operator fallback
- **AND** absence alone does not prove failed delivery or justify another Worker

### Requirement: Keep skills bounded and consistent

Canonical skills and their draft copies SHALL use the Stage 1 paths and retain
scope, authority, stdin, retry/evidence and explicit-invocation safeguards. Each
skill body SHALL remain at most 550 words. The coordinator skill SHALL retain
specific acknowledgement of one evidenced strength in previous work.

#### Scenario: Verify the integration candidate

- **WHEN** CLI implementation and skill text are integrated
- **THEN** bundled commands parse against the canonical tree and display/install content matches in disposable HOME
- **AND** short/detailed English/Japanese help and rejected old/version forms are verified without daily services
