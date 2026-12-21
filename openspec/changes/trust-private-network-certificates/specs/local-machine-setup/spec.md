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
machine SHALL be able to complete local setup and optional registration
in one interactive `azami setup` invocation. Registration SHALL use an
already verified Server origin, store the approved origin, and grant the
selected scopes with one approval, including an explicit combined request.

#### Scenario: Set up and register a new machine

- **WHEN** an eligible user runs setup and chooses to register a Client, Worker or both
- **THEN** the machine is ready for the selected roles after registration without manual origin file edits, bearer transfer, or separate component installer commands

### Requirement: Offer registration after local setup

Interactive setup SHALL offer short-code registration for missing roles at
the confirmed Server. It SHALL start enrollment only after the user confirms
the Server and selects a role. It SHALL offer the original scopes of a
pending attempt for that Server. Non-interactive setup SHALL provide
standalone guidance for outstanding registration using local credentials
and pending records. Registration checks SHALL use credentials scoped to
the confirmed origin.

#### Scenario: Installers partially fail before registration

- **WHEN** one installer fails and registration prerequisites are met
- **THEN** setup still offers optional registration after reporting the results

#### Scenario: Continue with one missing role

- **WHEN** the selected Server already has working credentials for one requested role
- **THEN** setup offers registration for the missing role and preserves the working credentials

#### Scenario: Skip or retry registration

- **WHEN** the user skips registration, cancels it, or an approval or enrollment operation fails after local installation
- **THEN** installed components remain in place and setup identifies the standalone registration or resume command

#### Scenario: Finish a non-interactive installation

- **WHEN** a script runs `azami setup --yes` and a role still needs registration
- **THEN** setup identifies the next standalone command from local state without contacting the Server for registration

#### Scenario: Use a loopback HTTP Server

- **WHEN** the person confirms a loopback HTTP URL or non-interactive setup resolves one
- **THEN** setup omits all code registration choices and commands
- **AND** setup explains that short codes require HTTPS and points to the local SQLite trial's legacy pairing instructions

#### Scenario: Select a different Server

- **WHEN** an Operator environment token belongs to the configured Server and the person enters a different Server
- **THEN** setup does not use that token to check registration at the entered Server
- **AND** setup explains which local prerequisite blocks a role and omits its registration choice and standalone command

### Requirement: Select setup mode and target explicitly

Without `--yes` (`-y`), setup SHALL require terminal input and a terminal for
the checklist, show detected components, and obtain the user's selection before
mutation. With `--yes`, setup SHALL apply the detected or filtered plan
without prompting. It SHALL honor each installer's own consent and
ownership requirements. An explicit provider filter SHALL narrow both
modes to that provider's integrations. Neither `CI` nor `--json` SHALL
substitute for explicit consent.

#### Scenario: Continue setup after terminal input is unavailable

- **WHEN** setup suggests a follow-up command because terminal input is unavailable or ends
- **THEN** the command preserves the selected provider, display language, and output format

#### Scenario: Confirm a grouped checklist

- **WHEN** the user runs interactive setup
- **THEN** setup shows the applicable components in one checklist, with skills and hooks grouped by detected provider, a group for available plugins, and an automatic-start option for the applicable Worker service
- **AND** only applicable components appear and every visible checkbox starts checked
- **AND** Up and Down move between checkboxes, Space toggles the focused checkbox, and Enter opens the review

#### Scenario: Review and submit the setup plan

- **WHEN** the person opens the review
- **THEN** setup lists the checked components and the preference values it will write to `config.toml`
- **AND** Backspace returns to the checklist with the same choices
- **AND** setup leaves settings and installations unchanged until the person presses Enter on the review
- **AND** after submission, setup saves the indicated changes and runs only the checked installers in dependency order, subject to their consent and ownership rules
- **AND** if the current terminal cannot display review contents and confirmation controls together, Enter SHALL leave the plan unapplied

#### Scenario: The Worker receipt socket path is too long

- **WHEN** applying a hook installer would require a receipt socket path that exceeds the platform limit
- **THEN** setup reports the path and how to correct the runtime directory, including when only Claude Code is selected
- **AND** setup preserves the affected hook settings and does not report that hook as ready

#### Scenario: Local prerequisites change before Complete

- **WHEN** a pending enrollment has not started Complete and a local prerequisite blocks its scope
- **THEN** setup omits the resume choice and the standalone command refuses before contacting the Server

#### Scenario: Resume a partially saved combined registration

- **WHEN** setup inspects the confirmed Server and finds a protected combined attempt whose Client credential is already promoted
- **THEN** it offers the original combined registration for resume
- **AND** a local restriction on one credential scope does not prevent recovery of the other after the Server activates the attempt
- **AND** cancelling an already started attempt preserves its recovery state and shows the exact standalone resume command

#### Scenario: Review the plan in a narrow terminal

- **WHEN** the terminal is too narrow for the controls or plan to fit on one line
- **THEN** setup wraps the controls and the review text
- **AND** the person can scroll the review to see the selected components and preference changes

#### Scenario: Cancel before submission

- **WHEN** the person presses Esc or Ctrl-C on the checklist or review
- **THEN** setup exits without writing configuration or invoking installers

#### Scenario: Input ends during interactive setup

- **WHEN** the terminal disconnects during setup input or while setup prepares the registration choices, or the person presses Ctrl+D on the checklist or review or at an empty Server URL or registration role prompt
- **THEN** setup exits with a nonzero status and explains how to restart when it can still write to the terminal
- **AND** if a component or preference save has already failed, setup keeps the installation failure's exit status
- **AND** an incomplete line does not confirm a Server or select a role
- **AND** setup applies nothing before confirmation and preserves components already installed after confirmation
- **AND** the person can still explicitly skip optional registration

#### Scenario: No terminal and no consent flag

- **WHEN** setup cannot use a terminal for input and prompts and neither `--yes` nor `-y` is supplied, including when `CI` is set or `--json` is requested
- **THEN** it reports how to select non-interactive mode and leaves components unchanged

#### Scenario: Automation selects one provider

- **WHEN** a script runs `azami setup --yes --agent codex`
- **THEN** setup reports the plan and invokes only applicable Codex component installers without prompting
- **AND** a component that still requires separate consent is reported for individual resolution

#### Scenario: Enable a locally linked Herdr plugin before starting Herdr

- **WHEN** setup has linked the plugin in disabled mode and Herdr is not running
- **THEN** the explicit enablement command in the setup result works offline
- **AND** accepting the same enablement in interactive setup works offline

### Requirement: Report component check and installation failures

Setup SHALL show components whose status could not be verified with the
reason and prevent their selection. Check failures and installer failures
SHALL identify the affected operation and known target and return the
typed failure and standalone recovery command. Setup SHALL continue
independent steps and report the failed operation in terminal and JSON
output with a nonzero exit status.

#### Scenario: A component has unreadable settings

- **WHEN** the read-only check for a detected provider fails
- **THEN** the checklist shows the affected component and reason with selection disabled
- **AND** after submission, setup reports that failure without invoking its installer

#### Scenario: An installer fails to write

- **WHEN** a selected installer cannot update its target
- **THEN** the terminal result and JSON diagnostic preserve the underlying failure and the standalone retry command
- **AND** the other eligible installers can finish

### Requirement: Follow the shared CLI presentation language

Interactive setup SHALL use the shared CLI presentation language rules
for detection summaries, checklist labels and controls, and results.
Non-interactive JSON output SHALL follow the shared CLI JSON contract
and remain independent of the display language.

#### Scenario: Localize an interactive setup

- **WHEN** the OS locale is Japanese and no higher-priority language preference is set
- **THEN** setup shows its checklist labels, controls, and results in Japanese
- **AND** an explicit English preference takes precedence under the shared CLI rules

#### Scenario: Keep automation output stable across languages

- **WHEN** equivalent non-interactive setup runs request JSON with Japanese and English display preferences
- **THEN** their JSON results and diagnostics have the same fields, values, and diagnostic text

### Requirement: Choose and preserve interactive setup preferences

Interactive setup SHALL initialize preferences using their existing
resolution rules and save only confirmed changes through the user
configuration writer. It SHALL preserve unrelated settings and leave
preferences unchanged on cancellation or with `--yes`. The first field
SHALL be the Japanese or English selector, initialized by the shared
CLI resolver and saved as top-level `lang`.

#### Scenario: Confirm or cancel a language change

- **WHEN** the person switches the selector with Tab or a horizontal arrow
- **THEN** the checklist immediately uses that language and setup uses it for subsequent output
- **AND** only submitting the final review saves the change
- **AND** confirming the initial choice leaves the configuration unchanged

#### Scenario: Bypass language selection

- **WHEN** setup is invoked with explicit `--lang` or with `--yes` (`-y`)
- **THEN** setup uses the shared resolved language without showing the selector or writing a language preference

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
