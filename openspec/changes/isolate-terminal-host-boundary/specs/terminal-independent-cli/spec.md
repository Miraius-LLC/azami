## ADDED Requirements

### Requirement: Support the core CLI workflow without a terminal plugin

Azami SHALL provide CLI entry points to run an owned provider, select
verified execution targets, establish a Member seat, read and write
Tasks and Messages, wait, and submit Results without an installed
terminal plugin. A Member operation SHALL require current proof of
the caller and placement.

#### Scenario: A verified launch identifies its own target

- **GIVEN** multiple vacant targets, including targets with identical display labels
- **WHEN** a verified unseated caller runs `azami pane list`
- **THEN** only its current launch is marked as the caller's target, with `is_self: true` in JSON
- **AND** the returned target ID is usable as a selector and grants no authority

#### Scenario: The first pane list precedes publication of the caller's window

- **WHEN** the current Worker inventory has not yet published the caller's window
- **THEN** the CLI reports that the window observation is unavailable and suggests running `azami pane list` again
- **AND** a different observed conversation still causes the request to be refused without returning any pane inventory

#### Scenario: Create a Team and complete a Task through the CLI

- **GIVEN** two verified vacant CLI-owned targets and an enrolled Worker in an environment without a terminal plugin or Operator credential
- **WHEN** a verified caller from the unseated lead launch lists the available targets and creates a new Team through the enrolled Worker
- **THEN** the creation seats the invoking launch as coordinator and the other eligible vacant launch as Member without additional approval
- **AND** the coordinator can assign a Task, the Member can list it and submit the Result, and the coordinator can read that Result and close the Task

#### Scenario: First Team creation lacks a verified unseated caller

- **GIVEN** both target references resolve to eligible vacant targets
- **WHEN** a shell outside the owned launch invokes the CLI creation command using those references
- **THEN** the CLI refuses the invocation and no Team, seats, Events or Command range are created

#### Scenario: Initial seating differs from the verified source or vacancy

- **WHEN** a verified unseated caller selects another launch as coordinator or an occupied target as an initial Member
- **THEN** creation is refused without any Ledger effects

#### Scenario: An unseated caller attempts an operation beyond initial seating

- **WHEN** a verified unseated caller uses enrolled creation authority for an existing Team, Worker revocation or Ledger administration
- **THEN** Azami refuses the operation

#### Scenario: A target or caller cannot act as the CLI-owned coordinator

- **WHEN** the proposed placement lacks current CLI-owned proof or a command lacks the matching foreground caller and placement
- **THEN** Azami refuses the placement or command without a new Ledger effect
- **AND** the existing two-tool owned MCP cannot act as the coordinator

#### Scenario: A verified coordinator uses the CLI in a terminal host

- **WHEN** a verified owned Codex caller seated as coordinator uses a Team or Task command in a host-managed window
- **THEN** Azami authorizes the CLI through the same current Worker generation, launch, placement, and Role checks as in an ordinary terminal
- **AND** the existing assigned Task list and Result are the only operations exposed by the owned MCP

### Requirement: Migrate the target inventory command for v0.0.3

Azami SHALL expose verified execution targets through `azami pane list`
and preserve the caller's authorized visibility and target eligibility
checks. The final release SHALL remove `azami target list` and the previous inventory JSON.

#### Scenario: Use the target inventory in the final v0.0.3 release

- **WHEN** a caller uses the final v0.0.3 build
- **THEN** the target inventory is available through `azami pane list` and its neutral JSON
- **AND** the old command and its JSON are unavailable

### Requirement: Preserve foreground verification for owned seats

For an owned Codex launch, the proof SHALL cover launch and caller
identity, foreground and terminal incarnation, and the enrolled Worker
generation. Azami SHALL withhold Member authority where it cannot
establish that proof.

#### Scenario: A launch or caller can no longer prove the seat

- **WHEN** proof is missing, ambiguous or stale, including after foreground loss or Worker replacement
- **THEN** Azami refuses new operations that require that proof with a typed diagnostic
- **AND** a refused mutation creates no additional Ledger effect

### Requirement: Isolate optional terminal capabilities

Azami SHALL own verification, authorization, provider supervision and
the Worker service. Terminal adapters SHALL supply terminal facts,
guarded actions, presentation, setup and connection settings through
public plugin contracts. The executable's composition boundary SHALL
register and wire optional adapters.

#### Scenario: Bundled adapter with settings but without enablement

- **WHEN** the plugin has no enabled registration and the installation still supplies an override, saved endpoint or bundled executable
- **THEN** setup, Worker start, native launch and hooks operate without contacting the terminal host
- **AND** an override selects an endpoint only after the adapter is explicitly enabled

#### Scenario: Worker-held target identity is available

- **WHEN** the CLI needs the current caller, target or terminal fact held by the Worker
- **THEN** the CLI consumes the authenticated Worker view without querying the host itself
- **AND** a target ID or label cannot supply the verified target kind

#### Scenario: An adapter reports a target with a native-looking identifier

- **WHEN** the adapter reports a foreground target whose identifier resembles a native target
- **THEN** only proof verified by the Worker can establish its kind and qualify it for a seat or Delivery

#### Scenario: A Receipt arrives after its original target is withdrawn

- **WHEN** valid Receipt evidence arrives for an admitted attempt after the target was withdrawn or rebound
- **THEN** the original persisted Bind and admission determine whether the Receipt settles that attempt
- **AND** a Receipt without matching persisted evidence is refused

#### Scenario: No terminal adapter is installed

- **WHEN** a user runs setup or starts the Worker without a terminal adapter
- **THEN** core setup and Worker service operations are available
- **AND** core commands and recovery guidance use neutral target vocabulary

#### Scenario: An adapter renders a seating picker

- **WHEN** a user confirms a proposed seat through the adapter
- **THEN** the bundled popup passes the reviewed selection through the executable composition boundary
- **AND** core verifies the actor, target and placement through the existing seating authority path

#### Scenario: The private Popup entry is invoked with the adapter disabled

- **WHEN** the existing manifest entry is invoked without an enabled plugin
- **THEN** it does not open the popup or contact the host

#### Scenario: A session start hook runs without a terminal adapter

- **WHEN** a supported hook reports a session start in a build without the adapter
- **THEN** Azami forwards the native session report without a host target hint
- **AND** an optional hint from a bundled adapter provides no authority by itself

#### Scenario: A replacement terminal has a different incarnation

- **WHEN** the reconnect path verifies a different terminal incarnation
- **THEN** Azami refuses reconnect with a host-neutral reason and preserves the existing seat

### Requirement: Keep independently verified targets during adapter withdrawal

The Worker SHALL publish an ordered view of current independently
verified and adapter-backed targets. Each published ID SHALL have
one evidence source at the Worker. Only that source may update or
withdraw it. Existing adapter IDs SHALL retain their values. The
Worker SHALL withdraw only targets
whose evidence depends on an adapter that gaps or disconnects. A
Worker generation change SHALL invalidate evidence from both sources.

#### Scenario: An adapter disconnects while an independent seat is active

- **WHEN** an optional adapter cannot connect or loses its observation stream
- **THEN** the Worker publishes its independently verified targets without waiting for that adapter
- **AND** any previous target that depended on the lost adapter is withdrawn until fresh proof exists

#### Scenario: An adapter claims an independently verified target ID

- **GIVEN** a published CLI-owned target and a distinct target with the adapter's existing public ID
- **WHEN** the adapter claims the CLI-owned ID and then disconnects
- **THEN** the Worker rejects the conflicting claim before publication and withdraws only the distinct adapter-backed target
- **AND** the CLI-owned target and its revision remain current, including after delayed updates or removals from the disconnected adapter

### Requirement: Present optional plugin installation after core setup

Interactive setup SHALL present agent skills, hooks and Worker service
options in a core stage independent of plugin availability. If any
plugins report available setup items through the public contract, setup
SHALL present those items in a following stage. Enabling a new or
disabled plugin SHALL require explicit confirmation of its item or an
explicit lifecycle operation. Skipping an item or running general
`setup --yes` SHALL leave plugin activation unchanged.

#### Scenario: Herdr reports that it is available

- **WHEN** the Herdr plugin reports that it is usable in the current environment and has no explicit disablement
- **THEN** interactive setup offers the Herdr item for explicit confirmation
- **AND** general `setup --yes` keeps an uninstalled plugin inactive

#### Scenario: An existing installation was explicitly disabled

- **WHEN** the available plugin has an explicit disabled state
- **THEN** its item is initially unchecked and general setup with `--yes` preserves that state
- **AND** only a confirmed selection or explicit enable operation activates it

#### Scenario: Herdr reports that it is unavailable

- **WHEN** the Herdr plugin reports that it is unavailable
- **THEN** interactive setup omits its item and setup with `--yes` performs no Herdr installation action

#### Scenario: No plugin contributes an available item

- **WHEN** the user completes the core stage and there are no available plugin setup items
- **THEN** setup omits the plugin stage and completes successfully if the core steps succeeded
- **AND** it directs the user to the CLI getting-started guide

#### Scenario: An available plugin is skipped

- **WHEN** the user continues without selecting an available plugin
- **THEN** setup performs no installation action for that plugin
- **AND** subsequent setup output and guidance omit that plugin

#### Scenario: Herdr installation is selected

- **WHEN** the user confirms the Herdr item in the plugin stage
- **THEN** setup applies the plugin registration and its declared skill as one selected contribution
- **AND** it reports any partial outcome and offers the relevant retry guidance

#### Scenario: The plugin registers and skill installation fails

- **WHEN** registration is confirmed and installation of the declared skill fails
- **THEN** setup reports the registration and skill outcomes and marks the item incomplete
- **AND** retry addresses the same plugin and reuses the confirmed matching registration

#### Scenario: Setup directs the user to the getting-started guide

- **WHEN** setup reports the next step
- **THEN** the core guide describes the CLI workflow
- **AND** any selected plugin supplies its own optional getting-started guidance

### Requirement: Provide one command family for ongoing plugin management

Azami SHALL use `azami plugin install <id>` (`add`, `update`) to
activate or refresh an integration and `azami plugin uninstall <id>`
(`remove`) to deactivate it and remove its managed registration.
`azami setup` SHALL use the same installation operation after confirmation.

#### Scenario: Install with an existing registration from another source

- **WHEN** the user installs the integration and Herdr already has a registration for it
- **THEN** Azami keeps the existing registration source, enables it if needed, and saves the Worker approval
- **AND** it reports the preserved registration and the installation result separately

#### Scenario: Homebrew removes a previously linked release

- **WHEN** Homebrew replaces Azami and removes the keg used at registration
- **THEN** a managed Herdr registration prepared by Azami still loads its manifest and opens the Picker through the current Azami on PATH
- **AND** running `azami plugin install herdr` refreshes the bundled plugin files and migrates a registration that still points to an old Azami keg

#### Scenario: Uninstall while the adapter is serving a running Worker

- **WHEN** the user uninstalls a plugin with an active subscription
- **THEN** the operation withdraws the adapter and stops its subscription through the existing Worker service lifecycle
- **AND** a restart uses current registration and does not resolve the old saved adapter endpoint
- **AND** uninstall preserves local skill edits and leaves other plugins alone

### Requirement: Manage plugin-owned skills through the public contract

The Herdr plugin SHALL package its dedicated skill under
`plugins/herdr/skills/` and declare it through the public plugin
contract. The shared installer SHALL reconcile the declared bundle on
an explicit install or uninstall. Core role skills
SHALL cover the CLI-only workflow, and their assets, revision
inventory and installation code SHALL contain no Herdr skill
identifiers or content.

#### Scenario: Install and uninstall the adapter

- **WHEN** the user enables the adapter through the managed installation workflow
- **THEN** the installer installs its declared skill through the existing ownership mechanism
- **AND** on uninstall it deletes the unchanged installation it owns and preserves user edits

### Requirement: Verify the terminal boundary in the workspace check

The workspace check SHALL reject Herdr references in core-owned
source, tests and current public surfaces outside the single
composition boundary. Core commands, configuration, diagnostics,
setup, skills and documentation SHALL use neutral target vocabulary.
The check SHALL build and smoke-test the CLI without Herdr and verify
the bundled integration separately.

#### Scenario: Build the CLI without the bundled terminal adapter

- **WHEN** the plugin-excluded build and CLI smoke test run
- **THEN** the resolved product dependencies exclude the Herdr adapter
- **AND** the CLI completes the qualified owned workflow without an adapter, its executable or its configuration

### Requirement: Use managed Codex for each Unix launch mode

On macOS and Linux, Azami SHALL open standard Codex for an interactive
launch, including launches with an explicit Team or Member. An explicit
selection SHALL retain the existing placement restrictions for that launch.
Agents in that conversation SHALL use the seated CLI for Task work and Results.

#### Scenario: Resume with an explicit placement

- **WHEN** a macOS or Linux caller supplies an explicit Team and a Codex `resume SESSION-ID` command to the interactive launcher
- **THEN** Azami keeps the Team and any explicit Member restriction on the launch
- **AND** the Worker can verify the resume intent for seat continuation before the first prompt

#### Scenario: Qualify Codex through JSON

- **WHEN** a caller launches Codex with JSON output
- **THEN** the launcher opens a single conversation without an interactive terminal, a seat, or member tools
- **AND** the result contains the thread ID and launch generation and the launcher reaps the App Server
