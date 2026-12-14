## Purpose

Help agents unfamiliar with Azami proceed from a delivered Task to a recorded result using concise, localized guidance available in their installed version.

## ADDED Requirements

### Requirement: Explain the delivered Task workflow

Task delivery guidance SHALL identify the Run, Member, and Task; provide a scoped inbox command and a shell-safe stdin result-report example using `--task`; explain that manual receipt submission is unnecessary; and explain progress and blocker reporting. It SHALL use the Worker's presentation language and preserve the original request, trailing delivery frame, and receipt evidence rules.

#### Scenario: Start from a delivered Task

- **WHEN** a seated agent receives a Task in English or Japanese
- **THEN** its guidance tells it to inspect scope and acceptance through the supplied inbox command before working
- **AND** it warns not to run the example unchanged and marks the report body as a replacement placeholder
- **AND** the receipt guidance says only that no manual receipt operation is needed
- **AND** the result example supplies the delivered Run, Member, and Task identifiers and a quoted heredoc delimiter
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

Top-level help SHALL end with a localized agent section of at most six logical lines. It SHALL point to Task scope discovery and safe recovery using available commands. It SHALL mention `azami --skill` only when that same executable implements it, and `member current` only when available.

#### Scenario: Ship help before the skill guide

- **WHEN** a binary provides the agent help section but not `--skill`
- **THEN** its help provides usable inbox and error-recovery guidance without mentioning `--skill`

#### Scenario: Ship help with the skill guide

- **WHEN** a binary provides both the agent help section and `--skill`
- **THEN** its final agent section points to the local guide and retains a direct next action for a received Task

### Requirement: Display a local guide for agents

`azami --skill` SHALL print a version-matched guide to stdout and exit successfully without a seat, credentials, network access, setup, or state mutation. It SHALL follow existing CLI language selection and contain common guidance, Member steps, and coordinator steps. It SHALL target 60–90 logical lines and 500–800 English words or 1,200–2,000 Japanese characters of explanatory prose, excluding command syntax.

#### Scenario: Read the guide without a configured deployment

- **WHEN** an agent invokes `azami --skill` without network access or deployment credentials
- **THEN** it receives the selected-language guide with exit zero
- **AND** no installation, configuration, provider registration, or ledger write occurs

#### Scenario: Distinguish Member and coordinator responsibilities

- **WHEN** an agent reads the guide
- **THEN** it can find inbox, stdin result/progress reporting, blocker escalation, and safe recovery
- **AND** the coordinator section explains checking `run status`, creating bounded Tasks, reading `task reports`, and closing accepted work
- **AND** coordinator participation is explained as a Member role, without directing a Member to use Operator credentials
- **AND** only implemented command forms are presented as usable

### Requirement: Support an untrained seated agent

Routine validation SHALL use one fresh-agent set for the changed stage. Pre-release validation SHALL use the shipping configuration with one fresh Codex set and one fresh Claude Code set, assigning Japanese to one and English to the other. Each set SHALL cover success, blocked work, and unavailable reporting without coaching or installed Azami skills. Automated tests SHALL cover line counts, rendering, quoting, and command availability.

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
