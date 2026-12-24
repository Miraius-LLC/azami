## Purpose

Keep one current spelling for each CLI intent while preserving the
authority, output, and recovery needed by a matching deployment.

## ADDED Requirements

### Requirement: Accept one spelling for each covered target or mode

The CLI SHALL reject the retired spellings before entering the command
handler. Covered operation targets SHALL use positional arguments. An
acting or source Team SHALL still be selectable with `--team` when it
serves a separate purpose. Irreversible operations SHALL retain their
existing explicit target and immutable-ID requirements.

#### Scenario: Use the current Task and Member forms

- **WHEN** a caller supplies positional Task or Member targets, including a supported batch
- **THEN** the command retains the same scope checks and atomicity
- **AND** `task write` and `task read` still infer a single eligible assigned Task under existing rules
- **AND** the existing all-open Task wait mode remains available
- **AND** the corresponding duplicate `--task`, `--member`, `--add`, or `--move` is refused

#### Scenario: Select a target Team or a distinct acting Team

- **WHEN** the caller supplies the Team that a verb inspects or changes
- **THEN** the Team is positional wherever the old option duplicated that position
- **AND** a Team selected as a source or acting scope remains a separate `--team` value

#### Scenario: Infer a Team from the verified seat

- **WHEN** a caller lists Members, reads a selected Member, or shows a Team without a Team
- **THEN** one matching verified seat supplies the Team
- **AND** several matching seats require explicit Team selection before returning Member data

#### Scenario: Preserve exact Message recipients

- **WHEN** a sender uses the positional recipient `id=MEMBER_ID`
- **THEN** the CLI requests that exact Member in the acting Team
- **AND** an absent ID fails even if the same text names a Role in that Team

#### Scenario: Remove aliases and obsolete modes

- **WHEN** a caller uses a plural object, an `ls` alias, a plural help topic, the retired Team seating verb or explicit acting-Member flag, `worker join --code`, or `message list --sent`
- **THEN** the parser rejects it before requesting credentials, reading a body, or sending an RPC
- **AND** `message list` lists the acting Member's sent Messages
- **AND** sent-list `--undelivered` retains its existing meaning

#### Scenario: Reject manual Delivery input abandonment

- **WHEN** a caller invokes the former `team abandon-input` command
- **THEN** the CLI refuses it before dispatch
- **AND** the Server owns expired unknown-input settlement without another CLI command

#### Scenario: Accept the approved installation aliases

- **WHEN** a caller uses `add` or `update` for hooks, skills, or a configured plugin
- **THEN** parsing and execution use the corresponding `install` action with the same arguments and checks
- **AND** `remove` uses the corresponding `uninstall` action with the same arguments and checks, and the parser rejects `delete` for these objects
- **AND** help shows one row per action as `install (add, update)` and `uninstall (remove)`
- **AND** help prose and generated next commands use the canonical `install` and `uninstall` spellings

#### Scenario: Accept the hidden Node update alias

- **WHEN** a caller uses `node update`
- **THEN** parsing and execution use `node add` with the same arguments and checks
- **AND** Node enrollment help presents `node add` and the parser rejects `node install` and `node uninstall`

#### Scenario: Accept the approved Member move aliases

- **WHEN** a caller uses `member bind` or `member rebind`
- **THEN** the CLI runs `member move` with the same arguments and authorization
- **AND** Member help shows the single row `move (bind, rebind)`
- **AND** generated next commands use `member move`

#### Scenario: Move a seat with one invocation

- **WHEN** an enrolled Node calls `member move MEMBER [PANE]` under the selected Team
- **THEN** the writer verifies the original binding and destination, using the verified calling pane when `PANE` is omitted
- **AND** it refuses the move while the original conversation is observable or its termination is unconfirmed
- **AND** once the original conversation has ended, it can move the seat in this invocation without a preview or eight-digit confirmation
- **AND** the CLI rejects `--operator` and `--reconcile` for this action

#### Scenario: Resolve an uncertain seat move

- **WHEN** a caller repeats the move with the original `--command-id` and intent after losing the response
- **THEN** the CLI returns the recorded outcome if present without moving the seat again

#### Scenario: Verify an existing Node registration

- **WHEN** a caller runs `node add SERVER` and the Server accepts the saved credential for that exact origin
- **THEN** the CLI restores the local origin and converges on the current version using the same Node identity
- **AND** it starts no enrollment attempt and needs no interactive approval, including in JSON mode

#### Scenario: Enroll with approval when there is no usable registration

- **WHEN** a fresh setup uses `node add SERVER`
- **THEN** the CLI uses the existing interactive HTTPS approval-code flow
- **AND** an interrupted attempt resumes with its original identity
- **AND** after a compatible Server definitively rejects a saved credential, the CLI starts a new attempt only after the caller confirms in an interactive terminal
- **AND** a declined confirmation, noninteractive call, or indeterminate verification starts no new attempt

#### Scenario: Manage plugins through the top-level object

- **WHEN** a caller uses `plugin install ID` or `plugin uninstall ID`
- **THEN** the CLI installs or removes the specified integration
- **AND** `config show` is the sole action under `config`
- **AND** the parser refuses the former `config plugin` routes and a request to keep the registration on uninstall

#### Scenario: Inspect hook status with effective configuration

- **WHEN** a caller runs `config show`
- **THEN** the output includes hook status and its source alongside the effective settings, with existing redaction
- **AND** the command leaves settings unchanged and the parser refuses `hooks show`

#### Scenario: Select a deployment file

- **WHEN** a Worker action outside the Operator work has no use for a supplied deployment file
- **THEN** its parser rejects `--config`
- **AND** the actions that load or install a Worker deployment still accept `--config` and use the selected file

#### Scenario: Distinguish an enrolled Node from its Worker process

- **WHEN** a caller enrolls, inspects, removes, or selects a Node
- **THEN** the CLI, help, diagnostics, and next commands use Node terminology
- **AND** the pane inventory's `--node` selector uses the existing immutable identifier and authorized scope
- **AND** Worker process and service operations use Worker terminology and preserve the Node's identity

### Requirement: Control a local configured Server process

On Linux and macOS, the CLI SHALL send Server stop and restart requests
over the selected deployment's private local administration socket.
The Server SHALL acknowledge an accepted request and use its normal
graceful shutdown path before stopping or restarting.

#### Scenario: Stop or restart the running local instance

- **WHEN** the service user requests a stop or restart for the running deployment
- **THEN** the private endpoint verifies the deployment and running instance
- **AND** stop exits after shutdown and restart relaunches with the original invocation
- **AND** the request acknowledgment is distinct from shutdown completion or replacement readiness

### Requirement: Administer Nodes from the protected Server-local CLI

The protected Server-local entry point SHALL expose Node operations
through `server node`. Node administration SHALL preserve the existing
local authorization boundary.

#### Scenario: Inspect Node registrations

- **WHEN** an authorized caller runs `server node list`
- **THEN** it shows pending approvals and registered Nodes without modifying them or exposing credentials

#### Scenario: Approve, revoke, or cancel Node enrollment

- **WHEN** an authorized caller runs `server node add`, `server node delete NODE`, or `server node cancel ATTEMPT`
- **THEN** add retains the existing code review and confirmation, delete revokes the selected Node, and cancel closes the selected enrollment attempt without enrolling it

#### Scenario: Retire the Operator credential operations

- **WHEN** the deployment removes enrolled Operator credentials
- **THEN** the former Client status and revocation commands are refused before dispatch

#### Scenario: Delete restored Node registrations in recovery mode

- **WHEN** an authorized Server-local caller runs `server node delete --all` in backup recovery mode
- **THEN** the Server revokes the restored Node registrations and closes pending approvals under the existing reset checks
- **AND** Team history stays intact
- **AND** outside backup recovery mode, the same invocation performs no deletion

### Requirement: Apply required Ledger schema changes at Server startup

`server start` SHALL apply required schema changes for a supported Ledger
before reporting readiness. The CLI SHALL reject the standalone migration
command. Offline configuration validation and live readiness inspection
SHALL retain their distinct read-only behavior.

#### Scenario: Start with a Ledger that requires supported schema changes

- **WHEN** the caller starts the Server with an empty or supported Ledger that requires schema changes
- **THEN** startup validates the destination and performs the required changes under its existing lock, transaction, and deadline rules
- **AND** the Server remains unready if the changes fail or the destination is incompatible

### Requirement: Discover seating targets through Pane list

`pane list` SHALL serve both window inspection and discovery of verified
seating targets. `target list` SHALL be rejected. A caller authorized only
for unseated target discovery SHALL see only the eligible targets already
available to that caller, including the identity of its own launch.

#### Scenario: Inspect panes from a verified seat

- **WHEN** a seated caller lists panes under the existing scope
- **THEN** existing inventory and ineligibility information remain available
- **AND** an eligible pane provides the identifier needed by the seating command

#### Scenario: Discover the current owned launch before seating

- **WHEN** an authorized unseated caller uses the owned native route
- **THEN** it can identify its current launch and select an eligible target without Operator credentials
- **AND** it gains no access to unrelated, unverified, or stale panes

### Requirement: Address a Message with one positional destination

The CLI SHALL accept Message recipients through a positional destination.
Within the existing Team scope, a bare Member selector SHALL retain
Member-ID-first resolution and the unambiguous Role fallback. A
positional exact-ID selector SHALL resolve only to an occupied Member ID.
Neither selector SHALL grant authority to enter a different seat. The
announcement audience SHALL have one explicit positional spelling that
cannot also be a Team name or Team ID.

#### Scenario: An ID and a Role share a spelling

- **WHEN** the caller uses the positional exact-ID selector
- **THEN** it resolves only the exact Member
- **AND** if that Member is absent, a Role of the same spelling receives no Message
- **AND** a bare selector still uses the established Member-first selection and unique Role fallback

#### Scenario: Announce to coordinators or address a similarly named Team

- **WHEN** the caller names the explicit announcement destination
- **THEN** the existing audience authorization and recorded recipients apply
- **AND** the Team name `all-coordinators` still addresses only that Team's coordinator
- **AND** both `--all-coordinators` and `--all` are rejected for Message writes

#### Scenario: Inspect the outcome of an earlier write

- **WHEN** an authorized sender provides the original Command ID and scope with empty stdin
- **THEN** lookup is read-only and keeps the original identity and outcome

### Requirement: Keep current operation guidance and wait routes

Help, completions, agent skills, diagnostics, and generated next commands
SHALL use the same current syntax. Configuration and enrollment failures
SHALL point to a reachable correction. Unix seated Task wait SHALL use
shared Prepare and Execute without probing for a preceding peer or falling
back to a standalone reader. The current independent non-Unix reader
SHALL retain its wait behavior.

#### Scenario: Correct enrollment input without reviving pairing

- **WHEN** setup requires HTTPS or the Worker is bound to another origin
- **THEN** the guidance uses the current HTTPS enrollment or original-origin recovery
- **AND** it does not suggest pairing input or a cross-origin `join --replace`

#### Scenario: The peer does not implement the current route

- **WHEN** a shared command reaches an unimplemented route
- **THEN** the CLI gives the current route-specific refusal without a legacy Handshake or an alternate operation
- **AND** no standalone Unix wait begins and no mutation is sent
