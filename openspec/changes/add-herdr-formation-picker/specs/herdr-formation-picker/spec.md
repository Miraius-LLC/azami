# Herdr Formation picker delta

## Purpose

Create a named Team with its initial seating and inspect authorized Team and
setup information from a single Herdr popup.

## ADDED Requirements

### Requirement: Open one Herdr-managed popup

The plugin SHALL expose one Herdr action that opens a centered terminal popup.
Its internal tabs SHALL be Picker, Teams and Settings. The user SHALL control
the launch binding. Herdr SHALL own host focus and the popup lifecycle.

#### Scenario: Open and navigate from an existing pane

- **WHEN** the user invokes the action from a pane
- **THEN** the popup uses the invoking workspace and pane as context and provides keyboard tab navigation
- **AND** changing tabs preserves the Picker draft and closing restores the previous Herdr focus
- **AND** the invoking context supplies no credentials or authority

#### Scenario: Herdr is already showing a modal

- **WHEN** Herdr refuses to open the popup because another modal is active
- **THEN** the launcher explains the refusal and asks the user to close the modal before trying again

### Requirement: Create a named Team from one confirmed draft

Picker SHALL use one explicitly selected Formation TOML, its declared Role order,
a required Team name and optional one-line purpose. Picker SHALL submit the confirmed draft under the
existing enrolled Worker's create authority. The initial seats and Team
creation SHALL commit as one command.

#### Scenario: Review and create a Team

- **WHEN** the user supplies a valid definition and name on an enrolled machine, selects eligible panes and confirms the placements
- **THEN** Picker submits one create request with the full initial seating and shows the resulting Team name and ID
- **AND** it uses the binding revision for each target and writes no partial seating if validation fails

#### Scenario: Keep Role choices while navigating

- **WHEN** the user moves between pane rows or tabs
- **THEN** Picker retains choices and cycles each eligible pane through Unassigned and the Roles in declaration order with Left and Right
- **AND** the reverse order is available and the coordinator Role keeps its declared label

#### Scenario: Require valid inputs and a valid draft

- **WHEN** the TOML or name is missing or invalid, the coordinator is unseated, or Role or pane selections conflict
- **THEN** Picker identifies the input or rows that need correction and offers a next step without submitting a write

#### Scenario: Cancel before submission

- **WHEN** the user exits the draft before confirming a create request
- **THEN** Picker discards it and the server receives no write

#### Scenario: Name conflict preserves the draft

- **WHEN** the server definitively refuses creation before commit because the name is occupied
- **THEN** Picker preserves the Formation input, name, purpose and seat choices and focuses the name field
- **AND** a corrected name requires another explicit confirmation and a new Command ID

#### Scenario: Record the user's purpose on the Team

- **WHEN** Picker or CLI creates a Team with an optional purpose of up to 160 Unicode scalar values after trimming
- **THEN** the Server commits the purpose with the Team and includes it in exact retry matching
- **AND** authorized `team show` displays the purpose or says that no purpose was recorded when blank or omitted
- **AND** the notice and directory omit it

### Requirement: Use the shared observations and reject stale placements

Picker SHALL use the shared client's `ReadPickerView` for pane observations.
Only current eligible bindings with a revision SHALL be placement targets.
The Worker SHALL own native observation I/O.

#### Scenario: Observation is missing, pending or stale

- **WHEN** a pane has no usable observation, requires agent interaction, or has lost continuity
- **THEN** Picker distinguishes these conditions and gives the corresponding recovery step
- **AND** the pane cannot be confirmed while its binding is unavailable

#### Scenario: A selected binding changes

- **WHEN** the server finds a selected binding stale or changed while validating a new create before commit
- **THEN** the server rejects the whole draft
- **AND** Picker refreshes the view and requests another review and confirmation
- **AND** an unrelated observation change leaves valid choices intact

### Requirement: Recover creation under the original authority

Before dispatch, Picker SHALL save one protected recovery record outside the
popup, scoped to the original Server, enrolled Node and source pane, with
the immutable Team ID and Command ID. The record SHALL durably contain the
complete confirmed intent for exact replay and SHALL omit credentials and
other secrets.
Picker SHALL resolve pending recovery before a new create.

#### Scenario: Confirm and resume with a normalized purpose

- **WHEN** Picker normalizes an optional purpose before confirmation
- **THEN** it shows that value in the review and checks it for secrets before saving the complete draft
- **AND** a resumed submission uses the same saved purpose

#### Scenario: Stop when recovery cannot be saved

- **WHEN** the complete secret-free retry input cannot be safely persisted or its slot contains an unresolved create
- **THEN** Picker sends no create request and explains what prevented dispatch and the next step without revealing secrets

#### Scenario: Reopen after saving but before dispatch

- **WHEN** the popup closes just after persisting the complete record and before sending the request
- **THEN** Picker reopens in recovery and inspection does not establish a committed result
- **AND** an explicit retry with the saved input, original authority and IDs creates exactly one Team if the request is valid

#### Scenario: Reopen after a create response is lost

- **WHEN** the popup closes with an uncertain create outcome and reopens
- **THEN** Picker first inspects the original Team and command under the recorded Server and enrolled Node authority
- **AND** an empty read, refusal to read, or failed read leaves the outcome uncertain
- **AND** Picker blocks a new create and offers a manual retry only after inspection and with the exact original intent, authority and IDs
- **AND** a retry after a committed create returns the original result and leaves exactly one Team for that command

#### Scenario: A committed response is delayed while observations or name ownership change

- **WHEN** a create commits but its response is delayed or lost, and a binding changes or another Team later takes the original name
- **THEN** Picker keeps the outcome pending until it can establish the result
- **AND** the server returns a matching committed result before rechecking live bindings or name availability
- **AND** only a definitive pre-commit refusal can return the operation to an editable draft

#### Scenario: The Worker credential or create authority is unavailable

- **WHEN** the selected authority cannot perform creation or local policy disallows it
- **THEN** Picker identifies the enrollment or pane check, preserves the draft and submits no write after a definitive pre-dispatch refusal
- **AND** it does not switch credentials

#### Scenario: Resolve a pending creation after permanent revocation

- **WHEN** the original enrollment was revoked and a different Node now runs Picker
- **THEN** an existing Operator can inspect the original Command ID and Team ID within the same owner scope to recover a matching committed result or prove absence after revocation under the writer fence
- **AND** either conclusive result clears the slot without replay; an inconclusive read leaves it pending

### Requirement: Authorize a fresh Team through an existing Worker enrollment

The Server SHALL authorize a fresh Team and its initial seats from a
valid durable Worker registration at the current origin and a verified
source pane. The owning Operator SHALL come from the enrollment. No
Operator token, additional approval or repeat pairing SHALL be required.
This authority SHALL be limited to creation and its scoped reads.

#### Scenario: Use Picker or an unseated CLI pane without an Operator token

- **WHEN** a verified invoking pane uses Picker, or a verified unseated agent runs `team create NAME` without an Operator flag or source Team and selects its own pane as coordinator
- **THEN** the existing enrollment authorizes fresh creation, including for registrations issued before this feature on the same admitted Ledger
- **AND** explicit Operator and Member follow-on paths keep their current authority and do not fall back into Worker create

#### Scenario: A Worker requests authority outside the enrollment

- **WHEN** the credential is missing, revoked, unjoined, for a different origin, or an unenrolled shared credential
- **THEN** the Server rejects creation without writing
- **AND** Worker create credentials confer no authority to change another Team, revoke an enrollment or administer the Ledger

#### Scenario: An enrolled Worker authenticates outside the create surface

- **WHEN** a valid Worker credential calls existing Team writes, ordinary reads, registration revocation or Ledger administration
- **THEN** those operations remain denied and write nothing
- **AND** the create inventory returns only same-owner vacant panes from the Server without other Team information

### Requirement: Verify same-owner vacant panes and record the creating window

Worker-authorized creation SHALL recheck same-owner enrollment, current
bindings and vacancy across active Teams under the create transaction's
writer fence. It SHALL record the owning Operator separately from the
creating Node and verified pane, and expose the source through authorized
`team list` output.

#### Scenario: Seat panes on several machines

- **WHEN** a valid draft selects current vacant panes on other enrolled Nodes of the same Operator
- **THEN** the Server may seat them in the same commit, including a remote coordinator selected in Picker
- **AND** a stale, occupied, revoked or foreign selection rejects the whole create without exposing other Team membership

#### Scenario: Two creates race for one pane

- **WHEN** concurrent Worker-authorized creates select the same vacant pane
- **THEN** the writer fence permits at most one create to seat that pane
- **AND** a new native session in an already occupied pane does not bypass vacancy

#### Scenario: A remote binding changes between vacancy validation and commit

- **WHEN** registration revocation wins the Ledger writer fence or generation or session replacement wins the final observation guard
- **THEN** the stale create commits no Team, seat or notice
- **AND** after final verification the guards order subsequent conflicting changes after commit

#### Scenario: A same-user agent invokes creation

- **WHEN** a programmatic caller under the enrolled OS account submits a valid create with a verified source pane
- **THEN** the same authorization rules apply and the Server records the observed Node and pane
- **AND** existing directory authorization still governs access to that attribution and does not treat it as proof of human presence

#### Scenario: Replay after a successful create now occupies the original pane

- **WHEN** the original enrolled authority retries the same request and Command ID after a commit
- **THEN** matching outcome recovery precedes current vacancy and binding validation for fresh writes
- **AND** it leaves the original Team, seats and initial notice unchanged
- **AND** CLI reconciliation for that explicit ID cannot silently become a fresh follow-on create

### Requirement: Register one initial coordinator notice with Team creation

Shared Team creation SHALL atomically record one notice registration and
original Delivery ID when it commits an initial coordinator seat. Picker
and CLI SHALL use the same rule. The notice SHALL bind to the original
Team, coordinator Member and placement epoch. A replay SHALL return the
original result without creating a second notice.

#### Scenario: A named Team is created in Picker or CLI

- **WHEN** either entry point commits a name and initial coordinator seat
- **THEN** the same commit records the coordinator notice or its typed capacity skip
- **AND** both entry points explain the notice before creation and report its evidence separately from the committed Team

#### Scenario: Create or dispatch reply is lost

- **WHEN** create commits and the Server stops before dispatch or the client loses the result
- **THEN** the notice is recoverable independently of the popup and continues under its original Delivery ID
- **AND** exact create replay and competing scans cannot create another notice or initial reservation

#### Scenario: No initial coordinator or create is refused

- **WHEN** an allowed CLI create has no initial coordinator, or either entry point cancels or is refused before commit
- **THEN** it registers no native notice
- **AND** later seating or renaming does not retrospectively send it

### Requirement: Deliver initial coordinator notices through fenced native routes

The Server and Worker SHALL reuse bounded notice dispatch, input admission
and Receipt evidence for the initial coordinator's verified binding. They
SHALL keep uncertain input fenced and SHALL only reoffer the original
Delivery after affirmative evidence of non-submission permits it.

#### Scenario: Coordinator is busy or temporarily offline

- **WHEN** the original coordinator still owns the verified placement but is busy or disconnected
- **THEN** the notice uses safe native queuing or remains pending within the shared notice deadline
- **AND** the current turn is undisturbed and no simulated typing occurs

#### Scenario: The native route returns in the same generation

- **WHEN** a temporary failure definitively prevented submission and the original route recovers before the notice deadline
- **THEN** the original Delivery can proceed under the existing recovery checks
- **AND** possible input remains fenced and cannot trigger another attempt

#### Scenario: Coordinator moves or provider input becomes uncertain

- **WHEN** the original placement changes before admission or a native write may already have occurred
- **THEN** the Server suppresses the ineligible notice or reports the uncertain outcome as appropriate
- **AND** the notice cannot follow a successor or produce another input based on a timeout or missing Receipt

### Requirement: Give the coordinator a first action and show notice evidence separately

The notice SHALL contain the immutable Team ID, the fixed statement that the
recipient is this Team's coordinator, and the next read commands
in English or Japanese. CLI create and authorized Team detail SHALL distinguish
notice state from Team existence and show a usable next step if notice
delivery was unconfirmed or unsuccessful.

#### Scenario: The coordinator receives a notice for a new Team

- **WHEN** the notice reaches the verified coordinator, including one with other seats
- **THEN** it points to the bundled coordinator skill and names the new Team ID for scoped inspection
- **AND** even lengthy or multiline Role labels cannot change the notice text or displace the commands

#### Scenario: Notice settlement fails after create

- **WHEN** the Team exists and the notice is pending, skipped, expired, unconfirmed or has a Receipt
- **THEN** the CLI and authorized Team detail show the relevant notice state without claiming the agent read or replied
- **AND** notice failure preserves the successful Team result and its inspection guidance

### Requirement: Inspect only authorized Teams

Teams SHALL list authorized active Teams by their authoritative names and
immutable IDs using the shared directory read. It SHALL fetch detail only for
the selected Team ID using the shared status read.

#### Scenario: Inspect a selected Team

- **WHEN** a caller selects a Team in an authorized directory page
- **THEN** the detail shows the permitted state, Roles, Members and vacancies available from the status read
- **AND** selection and refresh do not modify a Team

#### Scenario: Distinguish empty and unavailable data

- **WHEN** the directory or detail is empty, refused, fails to load, or contains unavailable observations
- **THEN** Teams renders the distinct outcome without broadening access or interpreting absent observations as stopped work

### Requirement: Inspect public settings and setup guidance

Settings SHALL display the effective public endpoint, language, authority mode
and settings sources or correction locations. It SHALL perform no writes to
local configuration or Herdr.

#### Scenario: Set up a launch binding and coexist with Auto Title

- **WHEN** the user reads setup guidance
- **THEN** it explains how to choose an unused binding and omits `prefix+f` and `prefix+a` as recommended bindings
- **AND** separate optional coexistence guidance describes `HERDR_AUTO_TITLE_PANES=false` without changing the environment or a pane label

### Requirement: Document one first-install path through Team creation

The release SHALL document the verified Herdr version, install source and
command, keyless open action, existing Worker enrollment or initial pairing, and a
sample Formation file in one procedure available outside the popup.

#### Scenario: Create the first Team from an uninstalled environment

- **WHEN** a user follows the published procedure in a fresh environment with no plugin or custom binding
- **THEN** they can install the plugin, open it without a keybinding and confirm a named Team with an initial seat
- **AND** the originating popup shows the scoped create result and the coordinator can inspect the Team and seat under Member authority
- **AND** the procedure offers recovery for installation, launch and configuration without requiring changes to Auto Title
- **AND** the initial coordinator receives the first notice and can follow it using Member authority

#### Scenario: Public cutover uses a fresh Ledger

- **WHEN** a deployment starts on the fresh public v0.0.3 Ledger
- **THEN** the documented setup lets the Operator prepare one pairing link per Node and complete joining and origin verification in one pass per machine
- **AND** existing deployments continuing on the same admitted Ledger need no new pairing for this feature

### Requirement: Keep typed data and localized diagnostics at the UI boundary

The popup SHALL use typed shared client and configuration data. It SHALL
localize controls and diagnostics in English and Japanese and omit credentials,
session IDs and internal revisions.

#### Scenario: Explain a failed action without exposing internals

- **WHEN** a popup action, read or creation fails
- **THEN** the selected language describes what stopped, why and what to do next
- **AND** any authorization-sensitive data remains within the existing access rules
