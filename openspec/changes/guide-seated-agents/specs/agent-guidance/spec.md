## Purpose

Help agents unfamiliar with Azami proceed from a delivered Task to a recorded result using concise, localized guidance available in their installed version.

## ADDED Requirements

### Requirement: Explain the delivered Task workflow

The Worker SHALL provide localized guidance with the Team, Member, and Task IDs and scoped commands for checking the Task and submitting an actual result on stdin. It SHALL explain receipt handling, progress, and blocker reporting. It SHALL preserve the original request, trailing delivery frame, and receipt evidence rules.

#### Scenario: Start from a delivered Task

- **WHEN** a seated agent receives a Task in English or Japanese
- **THEN** its guidance tells it to inspect scope and acceptance through the supplied inbox command before working
- **AND** it directs the agent to send its actual result on stdin
- **AND** the receipt guidance says only that no manual receipt operation is needed
- **AND** the report command carries the delivered Team and Task identifiers while the CLI verifies the Member's seat
- **AND** the optional Member skill and getting-started guide carry a quoted heredoc example and warn the reader to replace its body
- **AND** progress or blockers use the same report command with `--kind progress`, including the blocker and assistance needed
- **AND** when reporting is unavailable, the agent is directed to tell the coordinator in the current conversation

#### Scenario: Preserve evidence and request text

- **WHEN** guidance is prepended to a Task delivery
- **THEN** the original request body remains verbatim and the existing trailing frame remains separate
- **AND** reading guidance or submitting a Report does not create or substitute for a Delivery Receipt
- **AND** missing hook evidence remains unconfirmed under existing rules

### Requirement: Bound recurring guidance

The generated Task guidance SHALL contain at most 16 logical lines, including example and blank lines, excluding the original request and delivery frame. It SHALL remain usable without help or the skill guide. Explanatory prose SHALL target at most 120 English words or 300 Japanese characters, excluding IDs and command syntax.

#### Scenario: Repeat guidance without repeating a manual

- **WHEN** a Task is rendered in either supported language
- **THEN** the generated guidance fits the line budget and its prose target is reviewed
- **AND** it does not embed the full agent guide or require an unavailable command
- **AND** arbitrary request length is not truncated to satisfy the guidance budget

### Requirement: Show a version-matched agent help section

Top-level help SHALL end with a localized agent section of at most six logical lines. Detailed help SHALL explain Task scope discovery and safe recovery. The footer SHALL point to the role guides and seat discovery implemented by the same executable.

#### Scenario: Ship help with the skill guide

- **WHEN** a binary provides both the agent help section and `skills show`
- **THEN** its final agent section points to the local guide and retains a direct next action for a received Task

### Requirement: Display a local guide for agents

`azami skills show [coordinator|member]` SHALL display the canonical role bodies owned by install-agent-skills, both when no role is selected. It SHALL work offline without a seat, credentials, installation or mutation, writing stdout with exit zero. The role-selection introduction SHALL follow CLI language selection. The role bodies SHALL remain canonical English with requested-language response guidance. Each role SHALL target 350–550 words and at most 90 logical lines.

#### Scenario: Read the guide without a configured deployment

- **WHEN** an agent invokes `azami skills show` without network access or deployment credentials
- **THEN** it receives canonical role content with a selected-language role introduction and exits zero
- **AND** no installation, configuration, provider registration, or ledger write occurs

#### Scenario: Distinguish Member and coordinator responsibilities

- **WHEN** an agent reads the guide
- **THEN** it can find inbox, stdin result/progress reporting, blocker escalation, and safe recovery
- **AND** the coordinator section explains checking `team show`, creating bounded Tasks, reading `task read`, and closing accepted work
- **AND** coordinator participation is explained as a Member role, without directing a Member to use Operator credentials
- **AND** only implemented command forms are presented as usable

### Requirement: Support an untrained seated agent

Routine validation SHALL use one fresh set per changed stage; pre-release validation SHALL use fresh Codex and Claude Code sets with Japanese/English split. Delivery-only and display-only evidence SHALL remain separate from installed-skill evidence. Each set SHALL cover success, blocked work, unavailable reporting, a second Task and post-compaction use. Automated tests SHALL cover rendering, quoting, budgets and availability.

#### Scenario: Separate test inputs

- **WHEN** delivery-only or display-only behavior is evaluated
- **THEN** neither has installed Azami skills or extra command coaching
- **AND** delivery-only uses only delivery guidance, while display-only explicitly reads skills show
- **AND** after compaction it uses a new delivery or rereads skills show respectively, checking fresh scope and IDs
- **AND** each mode has its own results, and unavailable compaction is recorded as unexecuted

#### Scenario: Complete the workflow on either provider

- **WHEN** a fresh Codex or Claude Code agent receives a bounded Task through its normal seated delivery path
- **THEN** it reads the recorded scope, stays within the allowed paths, and reports the requested result through stdin
- **AND** the result contains actual findings rather than the example body or replacement marker
- **AND** the ledger associates the result with the intended Task and Member
- **AND** ordinary receipt evidence is verified independently of the result

#### Scenario: Explain a blocker

- **WHEN** the representative set presents a Task whose required input is unavailable
- **THEN** the agent reports progress identifying the blocker and assistance needed without claiming completion
- **AND** it does not fabricate inputs, credentials, or receipt evidence

#### Scenario: Reporting is unavailable

- **WHEN** reporting is unavailable in the representative set
- **THEN** the agent tells the coordinator in the current conversation what prevents reporting
- **AND** it does not claim that the report was recorded
