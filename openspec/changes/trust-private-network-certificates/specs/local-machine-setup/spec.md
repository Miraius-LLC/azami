# Local machine setup

## Purpose

Prepare the installed Azami binary and selected local integrations
with one command. Use the same setup entry
point to reconcile those integrations after a package upgrade.

## ADDED Requirements

### Requirement: Prepare selected integrations through one setup command

After the binary is installed, `azami setup` SHALL detect the OS, PATH,
Claude Code, Codex, and Herdr. It SHALL plan the applicable hooks, skills,
Herdr plugin, and Worker service for the selected roles and providers.
It SHALL invoke the selected component installers in dependency order,
respect component consent and ownership checks, and report the outcome
of each operation.

#### Scenario: Prepare a supported fresh machine

- **WHEN** the user runs setup and accepts the plan for the detected environment
- **THEN** the selected integrations are prepared without separate component commands or a Server credential
- **AND** an unenrolled Worker awaits registration before starting

#### Scenario: An optional provider or component is absent

- **WHEN** setup detects that an optional provider or host integration is unavailable
- **THEN** it skips the affected component and explains which supported roles can be prepared

### Requirement: Offer two stages for a new machine

Once the supported binary and prerequisites are available, a clean
machine SHALL be able to complete local setup and register against an
already verified Server origin in two user-facing stages. Registration
SHALL store the approved origin and grant the selected scopes with one
approval, including an explicit combined request.

#### Scenario: Set up and register a new machine

- **WHEN** an eligible user runs setup and chooses to register a Client, Worker or both
- **THEN** the machine is ready for the selected roles after registration without manual origin file edits, bearer transfer, or separate component installer commands

### Requirement: Preserve independent component installers

The component install entry points SHALL remain available for standalone
install, update, and diagnosis. Setup SHALL invoke the same component
operations and honor their existing ownership and recovery rules.
Register SHALL be callable without a prior successful setup. Setup
SHALL rely on each installer's own state for repeat runs.

#### Scenario: A component fails during setup

- **WHEN** one installer reports a failure
- **THEN** setup identifies the component and reports the corresponding standalone command with the relevant non-secret selection
- **AND** failure of an optional installer leaves unrelated steps eligible to run
- **AND** the user can retry the failed step independently

### Requirement: Reconcile local installation after a package upgrade

The same setup command SHALL work for initial preparation and after an
external package upgrade. It SHALL preserve saved enrollment, local
choices, and operator-owned edits. Worker activation SHALL use the
managed compatibility and drain checks.

#### Scenario: Repeat setup with the same build and configuration

- **WHEN** the same installed build, component selections, and local configuration are already reconciled
- **THEN** setup leaves owned component files unchanged and neither duplicates integrations nor restarts the Worker

#### Scenario: Reconcile a changed package

- **WHEN** the user upgrades the package and runs setup again
- **THEN** the component installers reconcile verified owned integrations to the newly installed build
- **AND** existing credentials and the selected Server origin remain usable without re-enrollment
