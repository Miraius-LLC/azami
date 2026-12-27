# cli-failures Specification

## Purpose

Define stable failure codes, exit statuses, retry safety, and actionable diagnostics for the Azami CLI.

## Requirements

### Requirement: Stable invocation failure classification

A failure report SHALL use the code, process status, and retry safety for its
failure kind. Exit status 0 is reserved for successful outcomes.

| Failure kind | Code | Exit status | Retry safe |
| --- | --- | ---: | --- |
| Invalid arguments | `invalid_arguments` | 2 | No |
| Server command failed | `server_failed` | 1 | No |
| Readiness probe failed | `readiness_check_failed` | 4 | Yes |
| Server still starting | `readiness_starting` | 16 | Yes |

#### Scenario: Classify a failed server startup

- **WHEN** the server command fails during startup without a more specific classification
- **THEN** the executable reports `server_failed` and exits with status 1

#### Scenario: Preserve server operational logs

- **WHEN** server startup rejects conflicting API and health ports
- **THEN** the CLI reports `server_failed` on standard error
- **AND** the server log on standard output retains its `port_conflict` code

#### Scenario: Retry an unsuccessful readiness probe

- **WHEN** the server settings load successfully but the readiness probe fails without a starting response
- **THEN** the executable reports `readiness_check_failed` as retry-safe and exits with status 4

#### Scenario: Retry a readiness check while the server starts

- **WHEN** the readiness probe receives HTTP 503 with `azami-readiness: starting`
- **THEN** the executable reports `readiness_starting` as retry-safe and exits with status 16
- **AND** the next command repeats `azami server show` and includes the effective deployment file as `--config` when supplied by flag or `AZAMI_CONFIG`

#### Scenario: Reject combined migration and readiness actions

- **WHEN** the caller requests the former `server migrate` action, either alone or with a readiness action
- **THEN** the executable reports `invalid_arguments` and exits with status 2 before loading server settings

#### Scenario: Direct an operator to run migrations

- **WHEN** a supported Ledger needs schema changes before serving requests
- **THEN** the deployment guidance directs the operator to start the Server with the intended configuration and check readiness
- **AND** any required backup and compatibility checks remain part of the upgrade procedure

#### Scenario: Classify a failed Ledger migration

- **WHEN** Server startup encounters a typed Ledger migration failure
- **THEN** the CLI and structured server log report the same stable migration code
- **AND** a migration timeout offers the original startup command after contention clears when the command can be represented safely
- **AND** the command preserves the effective deployment file and original listener overrides and directs the caller to reuse any original Ledger URL environment override without exposing its value
- **AND** if the command cannot be represented safely, the CLI directs the caller to reuse the original startup settings
- **AND** other failures describe the applicable manual recovery, including complete backup restoration or selecting a compatible release, without marking the operation retry-safe

#### Scenario: Diagnose a Ledger connection failure

- **WHEN** Server startup cannot connect to its configured Ledger
- **THEN** the executable reports `ledger_unavailable` and exits with status 1
- **AND** the JSON diagnostic includes a stable cause and the terminal diagnostic explains the cause
- **AND** connectivity, deadlines, and SQLite lock contention are retry-safe
- **AND** configuration, name resolution, TLS, authentication, missing databases, inaccessible SQLite files, and unknown causes direct the operator to inspect the effective deployment file or server environment before retrying
- **AND** the diagnostics and server log omit the connection URL and raw driver error

### Requirement: Stable Worker enrollment failure classification

Worker enrollment failures SHALL use the following stable classifications.

| Failure kind | Code | Exit status | Retry safe |
| --- | --- | ---: | --- |
| Replacement requires approval | `worker_replacement_required` | 78 | No |
| Concurrent local enrollment or recovery | `worker_enrollment_busy` | 75 | Yes |

#### Scenario: Require explicit approval to replace an enrollment

- **WHEN** join stops because the existing enrollment has not been approved for replacement
- **THEN** the CLI reports `worker_replacement_required` and offers both join and recovery help

#### Scenario: Wait for the enrollment lock

- **WHEN** a concurrent local enrollment or recovery holds the enrollment lock
- **THEN** the CLI reports `worker_enrollment_busy` and advises waiting before retrying

### Requirement: Actionable failure reports

A failure report SHALL provide a readable message and at least one next command
in addition to the classification. The executable SHALL write its terminal
failure report to standard error and exit with the reported status. Help and
version output SHALL remain successful and go to standard output. JSON
serialization SHALL represent the same classification and next commands as
the terminal report. It SHALL use the English message for that failure.

#### Scenario: Correct an invalid invocation

- **WHEN** the executable rejects its arguments
- **THEN** it writes `invalid_arguments` with a help command to standard error and exits with status 2

### Requirement: Report failures writing command results

If writing a completed command's result fails, the CLI SHALL report the
output failure on standard error and mark retry as unsafe. The command may
already have taken effect.

#### Scenario: Fail to write a command result

- **WHEN** a command completes and its result cannot be written to standard output
- **THEN** the CLI reports `output_failed` on standard error and exits with status 74
- **AND** the diagnostic marks retry as unsafe because the command may already have taken effect

#### Scenario: Check an incompatible protocol version

- **WHEN** a protocol incompatibility is reported without a received handshake
- **THEN** it suggests the available `azami --version` command and directs the operator to use the original installation channel to update the incompatible component

### Requirement: Abbreviate home paths in shared configuration diagnostics

When a shared configuration failure identifies a file at or below the current
user's absolute home directory, the CLI SHALL display that home prefix as
`~` in terminal and JSON diagnostics. It SHALL keep the remaining path, any
available line and column, and the existing failure classification and recovery
guidance. A path outside the home directory SHALL retain its original label.

#### Scenario: Share a diagnostic about an invalid user configuration

- **WHEN** a shared configuration file below the user's home directory
  contains an invalid value
- **THEN** the terminal and JSON diagnostics identify it with a `~/` path
- **AND** both preserve the location and report `invalid_configuration`

### Requirement: Identify invocation mistakes safely

Argument failures SHALL identify missing canonical arguments, unknown input positions, or the canonical argument whose value has an invalid shape. They SHALL provide the nearest recognized command's help and safe canonical spelling suggestions supplied by clap. They SHALL NOT echo supplied values or unknown input text. Parsing failures SHALL remain invalid_arguments with exit 2 and retry_safe false.

#### Scenario: Missing required option

- **WHEN** `azami task write` lacks its required report kind
- **THEN** the diagnostic names `--kind` and provides `azami task write --help`

#### Scenario: Unknown option or command

- **WHEN** an option or command is misspelled
- **THEN** the diagnostic identifies its argument-vector position without printing the unknown text, offers safe canonical candidates supplied by clap, and provides help for the nearest recognized command
- **AND** no independent suggestion search, automatic execution or legacy alias is introduced; absent safe clap candidates, help remains the next action

#### Scenario: Invalid numeric shape

- **WHEN** a known numeric option receives a value outside its accepted shape or range
- **THEN** the diagnostic names that option and its expected shape or range without displaying the supplied value

### Requirement: Explain hyphen-leading value syntax

For a missing option value followed by an unexpected hyphen-leading argument, the diagnostic SHALL identify the value-taking option and explain equals syntax using a fixed example. It SHALL present this as a possible correction, not infer the caller's intent or include their value.

#### Scenario: Acceptance text begins with a hyphen

- **WHEN** `--acceptance` is followed by an unrecognized hyphen-leading token instead of an accepted value
- **THEN** guidance includes the fixed example `--acceptance='--example'` and the relevant command help

#### Scenario: Do not consume the next option as prose

- **WHEN** `--acceptance` has no value and is followed by the known `--touching` option
- **THEN** parsing rejects the missing value rather than accepting `--touching` as acceptance text
- **AND** the parser does not dispatch a mutation

#### Scenario: Accept explicit hyphen-leading prose

- **WHEN** a free-text value is supplied as `--acceptance=-dev` followed by a valid `--touching` option and value
- **THEN** the parser accepts the prose and keeps the following option separate
- **AND** this change does not enable general separated hyphen-leading values

### Requirement: Preserve identity concealment while offering recovery

Definitive Member binding rejection SHALL offer available Worker help as a static next command. Guidance SHALL use supported commands. Missing Team and mismatched Member outcomes SHALL remain indistinguishable in messages and structured details. Rendering SHALL perform no additional IPC, network requests, discovery or actor-switch retries and SHALL preserve failure classification.

#### Scenario: Explain proven Member verification stages

- **WHEN** Member verification stops because the local pane context is missing, there is no usable observation, the observed binding changed, or a verification deadline elapsed
- **THEN** the diagnostic reports the verified stage and offers an existing command to inspect or restore the seat
- **AND** the diagnostic omits supplied identities, observations and credentials
- **AND** server errors distinguish an observation or expired preparation only after verifying ownership of the relevant binding or proof
- **AND** missing, unknown or foreign seats and unrecognized server reasons retain the opaque rejection and its recovery guidance

#### Scenario: Missing Team or different Member

- **WHEN** Member authority is rejected for a missing Team or a Member binding mismatch
- **THEN** both outcomes give the same safe identity guidance with client_member_credential_rejected, exit 15 and unchanged retry safety
- **AND** neither exposes Team existence, another Member's identity, nor supplied identifiers

#### Scenario: Uncertain result

- **WHEN** a request has an uncertain transport outcome rather than a definitive identity rejection
- **THEN** it is not reclassified as a Member mismatch and no operation is retried

### Requirement: Explain credential failure provenance

The diagnostic SHALL distinguish credentials absent locally from credentials rejected by the server using only already established failure provenance. It SHALL retain existing codes, exit statuses and retry safety, disclose no credential values, and explain that a Member seat does not supply Operator credentials.

#### Scenario: No local Operator credential

- **WHEN** an Operator invocation finds no configured local credential
- **THEN** guidance states that a local credential is missing rather than claiming the server rejected it, and asks the Operator to use their configured terminal and offers configuration help
- **AND** client_authentication_failed and exit 12 remain unchanged

#### Scenario: Remote rejection

- **WHEN** the server rejects a supplied credential
- **THEN** guidance identifies remote rejection without displaying the credential or claiming it was absent locally
- **AND** the existing failure code and exit status are retained

#### Scenario: Reject an Operator token read by Worker pairing

- **WHEN** the server rejects the Operator token supplied on standard input to `azami worker pairing`
- **THEN** the diagnostic identifies the rejected input as the Operator token from standard input and offers `azami worker pairing --help`
- **AND** no part of the supplied value is displayed

#### Scenario: Receive an unresolved reference at pairing

- **WHEN** standard input to `azami worker pairing` starts with the 1Password reference prefix and local token format validation rejects it
- **THEN** the diagnostic explains that the reference was not resolved or sent and asks for the resolved token value on standard input
- **AND** it offers `azami worker pairing --help` and displays no part of the supplied value

#### Scenario: Enter a Worker credential on standard input

- **WHEN** Worker pairing or revocation reads an Operator token, or Worker join reads a pairing input, from terminal standard input
- **THEN** it disables echo before prompting, reads hidden input, and restores the terminal on completion or handled cancellation
- **AND** cancellation during input, including a terminal suspend signal, sends no request
- **AND** redirected input remains available on platforms without a hidden terminal reader
- **AND** if hidden input cannot be established, it fails without reading visible input and explains how to use redirected standard input safely

#### Scenario: Interrupt pairing while awaiting its response

- **WHEN** Worker pairing is interrupted after submitting a request without confirming a response, or the response is lost
- **THEN** the diagnostic says issuance may have happened and explains that a user who received no pairing input can request a fresh one and any unseen input expires on the server

#### Scenario: Lose the result of Worker revocation

- **WHEN** revocation is interrupted while waiting for the server or the response is lost
- **THEN** the diagnostic says revocation may have completed and explains how to repeat it safely for the same server and Node

#### Scenario: Fail to save a Worker credential after enrollment

- **WHEN** the server confirms Worker enrollment but the CLI cannot save the new credential
- **THEN** the diagnostic identifies the enrolled Node ID and the failed step, and directs the Operator to revoke that Node before obtaining new pairing input
- **AND** it omits the credential and pairing input and does not mark the original join as safe to retry

#### Scenario: Lose the result of Worker enrollment

- **WHEN** Worker join is interrupted while awaiting enrollment or the enrollment result is unknown
- **THEN** the diagnostic states that server enrollment may have completed and tells the user not to reuse the pairing input
- **AND** it distinguishes recovering a prior saved credential from confirming this attempt and directs the Operator to revoke the Node from the pairing output before issuing fresh input
- **AND** structured guidance includes the Operator revocation help and the optional recovery help

#### Scenario: Fail to save the origin of an enrolled Worker

- **WHEN** the credential is saved but the CLI cannot save the selected server origin
- **THEN** the diagnostic identifies the enrolled Node ID and directs the user to recover with the saved credential on the same server
- **AND** it omits the credential and pairing input and does not mark the original join as safe to retry

#### Scenario: Read from a terminal without a seat

- **WHEN** a Member read has no local pane context or discovery verifies no current seats for that pane
- **THEN** it explains that the terminal has no verified Member seat
- **AND** if the command supports an Operator form, it offers that form to an authorized Operator
- **AND** own-seat `member show` directs the caller to a seated pane, while Operator guidance for inspecting another Member requires explicit Team and non-self Member targets
- **AND** Operator guidance for `team show` and `member list` requires an explicit Team
- **AND** for a Member-only read it directs the caller to a seated pane
- **AND** observation failures and failures to match an explicit Team after discovery retain their own diagnostic scope
- **AND** a verified unseated pane with an explicit Team still gets the unseated guidance, while an observed seat on a different Team remains an ordinary selection miss

### Requirement: Add equivalent structured repair details

Scoped JSON diagnostics SHALL add only an optional diagnostic object: required string-enum reason, optional nonempty canonical-name string array arguments, or optional positive-integer input_position. The latter two SHALL be mutually exclusive and omitted when inapplicable. Unsupported failures SHALL omit diagnostic. Existing fields, types, codes, exits and retry safety SHALL remain unchanged. Terminal guidance SHALL be localized; JSON text SHALL remain English.

#### Scenario: Same repair across output modes

- **WHEN** the same failure is rendered in Japanese, English or JSON
- **THEN** all modes identify the same cause and repair; JSON adds only cause and argument identification, with explanations and candidates in message and actions in next_commands
- **AND** message text may become more specific without removing or renaming existing fields

#### Scenario: Secret-like input

- **WHEN** rejected input contains a credential, personal path, arbitrary identifier or terminal control characters
- **THEN** neither terminal nor JSON diagnostics nor diagnostic logs repeat that input, including raw parser or remote error text

### Requirement: Prioritize the actionable next command

Parser failures SHALL put the nearest recognized command's help first in next_commands. Credential and binding rejections SHALL retain available configuration or Worker help; unavailable identity commands SHALL NOT be suggested. Other existing commands SHALL follow in their original relative order without duplicates. Rendering SHALL NOT add communication or automatic retries.

#### Scenario: Prefer specific help

- **WHEN** a parser failure has command-specific help
- **THEN** that help precedes generic help in terminal and JSON next commands

#### Scenario: Offer help for definitive credential rejection

- **WHEN** a definitive Operator authentication/actor or Member binding rejection is rendered
- **THEN** configuration or Worker help remains available and unsupported commands are omitted

### Requirement: Restart Team directory paging after an invalid token

A rejected Team directory cursor SHALL give a first-page command with the original authority and filters and without the rejected token. Invalid filter values SHALL retain the ordinary argument diagnostic.

#### Scenario: Continue using a cursor from a different filter context

- **WHEN** the Team directory rejects the supplied page token
- **THEN** the next command omits the token and preserves the original machine and page-size filters

### Requirement: Explain known ledger write rejections

Formation writes SHALL preserve a recognized invalid Command or invalid Event rejection, and leave unrecognized errors on the generic path. A Report rejected for size SHALL include its byte count and limit, and show how to submit shortened text with the same Command ID. The diagnostic SHALL omit the input and SHALL mark automatic retry unsafe.

#### Scenario: Reject an oversized Report

- **WHEN** the server definitively rejects a Report for size
- **THEN** the CLI shows the size limit and a command preserving the same Command ID, Team, Task and Report kind
- **AND** it instructs the caller to shorten the input before executing that command

### Requirement: Explain unavailable Role creation

When a compatible server handshake omits the required Role addition capability, the CLI SHALL name the missing capability and explain that the server must be updated before sending the seating operation. The diagnostic SHALL preserve the existing public compatibility code, exit status and retry classification.

#### Scenario: An older server cannot add a Role

- **WHEN** Role creation requires `formation.role-addition` and the negotiated peer does not advertise it
- **THEN** the CLI explains the server upgrade and the client sends no picker or seating request

### Requirement: Identify recorded writes when output fails

If the server returns success for a Task write or Team creation and writing its result fails, the CLI SHALL report the completed action and its Command ID with a read-only inspection command. It SHALL keep the `output_failed` code, exit status 74 and unsafe retry classification.

#### Scenario: Output fails after a Task has been recorded

- **WHEN** a Task creation result cannot be written after a successful response
- **THEN** the diagnostic identifies the recorded Task and its Command ID
- **AND** the next command inspects the Team

#### Scenario: Output fails after Team creation

- **WHEN** a Team creation result cannot be written after a successful response
- **THEN** the diagnostic identifies the new Team and its Command ID
- **AND** the next command reads the new Team with explicit Operator authority

### Requirement: Identify receipt hook settings failures

A hook settings failure SHALL identify the affected provider and the local reason when known, without exposing settings contents. Syntax errors, permission failures, a held settings lock and a concurrent file edit SHALL remain distinguishable. A failure after publication has changed the first provider SHALL describe that partial update.

#### Scenario: Refuse invalid Codex settings

- **WHEN** Codex hooks settings cannot be parsed as JSON
- **THEN** the diagnostic identifies Codex and the JSON error position
- **AND** the instruction directs the caller to fix the settings and repeat the intended hooks command

### Requirement: Refuse unavailable local protected state on Windows

On Windows, a valid invocation requiring an unsupported protected-state
operation SHALL report `local_protected_state_unsupported`, exit 69, and
`retry_safe: false` in terminal and JSON. Refusal SHALL precede terminal
checks, input reads, backend access, locks, file changes, RPCs, and credential
fallback. Existing protected state SHALL remain intact.

#### Scenario: Use protected state with approval codes and the foreground Worker

- **WHEN** a standard Windows user starts or resumes approval-code enrollment for a Client, a Worker, or both
- **THEN** the CLI uses Credential Manager for active credentials and protected LocalAppData for pending registration
- **AND** Worker recovery and foreground startup can use the saved Worker credential and origin

#### Scenario: Preserve argument syntax failures

- **WHEN** Clap rejects the arguments for an operation that would require protected local state
- **THEN** the CLI reports the ordinary parser failure

#### Scenario: Refuse legacy Worker join

- **WHEN** a Windows invocation starts a legacy Worker join without an approval code
- **THEN** the CLI reports the typed refusal before preparing local state, checking for a terminal, or sending a handshake, lookup, or mutation RPC
- **AND** an existing attempt can still be recovered on its supported environment

#### Scenario: Import private CA trust for the Worker

- **WHEN** a Windows user imports a valid Worker trust bundle for an exact HTTPS origin
- **THEN** the CLI stores it under protected LocalAppData for Worker connections to that origin
- **AND** an unusable matching Worker trust slot causes a typed trust failure before connecting

#### Scenario: Keep a private trust requirement for other connections

- **WHEN** a Windows connection outside the supported Worker trust path finds a matching private trust slot that is present, broken, or unreadable
- **THEN** the CLI reports the unsupported-state failure before opening the connection
- **AND** the client uses public roots only when absence of the matching slot is established

#### Scenario: Use explicit invocation credentials without local storage

- **WHEN** a Windows Operator invocation accepts an explicit credential and its connection needs no protected local trust
- **THEN** the client uses stdin and then the environment where accepted, ahead of saved credentials, and can make the RPC without creating local protected state

#### Scenario: Preserve the noninteractive missing-credential diagnostic

- **WHEN** a noninteractive Operator invocation has no explicit credential and skips saved credential lookup
- **THEN** the CLI reports the existing missing-credential failure

### Requirement: Identify the stage of a temporary Member observation refusal

When a command reports `member_observation_unavailable` from a known
observation stage, the CLI SHALL identify the stage in the terminal
message and in JSON `diagnostic.observation_stage`. The values SHALL be
`local_herdr`, `server_prepare`, or `server_execute`. The report SHALL
preserve the existing classification, retry safety, and next commands.
The CLI SHALL omit this field if it cannot establish a stage.

#### Scenario: Distinguish local and Server observation refusals

- **WHEN** a local Herdr read fails or the Server gives an explicit
  observation refusal during Prepare or Execute
- **THEN** text and JSON identify the failing stage
- **AND** the CLI preserves the original refusal and invocation deadline
- **AND** neither output includes a pane identifier, session identifier, or credential

### Requirement: Guide retries after a Delivery input lease refusal

For a recognized `delivery_input_lease_active` refusal, the CLI SHALL report
exit status 5 and `retry_safe: true`. The caller can repeat the same operation
after the lease and grace period expire.

#### Scenario: The Server includes a deadline

- **WHEN** the caller receives an active input lease diagnostic with a deadline
- **THEN** terminal output tells the caller to wait approximately the remaining whole seconds before repeating the same command
- **AND** the abandonment JSON diagnostic preserves `abandon_after_unix_ms`

#### Scenario: The Server omits the deadline

- **WHEN** the caller receives an active input lease diagnostic without a deadline
- **THEN** terminal output tells the caller to repeat the same command after the lease and grace period expire

### Requirement: Guide a Member after a Result seat binding refusal

When a seated Member's Result write is refused with `seat_binding_changed`, the CLI SHALL explain that the seat used for the request could no longer be verified. The failure SHALL retain its classification and `retry_safe: false`. It SHALL offer the Team and Task's Report history as its next command and tell the Member which Report ID to look for across the available pages.

#### Scenario: Resubmit an unrecorded Result

- **WHEN** the Member confirms that the Report is absent from the complete history
- **THEN** the diagnostic's resubmission command uses the original Team, Task, kind, and Command ID, and the diagnostic instructs the Member to supply the original Report body on standard input

#### Scenario: History cannot confirm the outcome

- **WHEN** the Member cannot confirm the outcome from history
- **THEN** the diagnostic directs the Member to ask the coordinator to check the original Command ID before resubmitting

### Requirement: Retain the Command ID in an uncertain terminal failure

The CLI SHALL include the known Command ID in double quotes immediately after the
`client_outcome_unknown` code on the first terminal error line. It SHALL use
a brief localized explanation and preserve the recovery commands, process
exit status, retry safety, and JSON report.

#### Scenario: Record only the first line of an uncertain write failure

- **WHEN** the CLI reports an unknown outcome and knows the original Command ID
- **THEN** its first terminal error line includes the code and the original Command ID in double quotes
- **AND** it directs the caller to check the outcome before resending
- **AND** the next commands and JSON fields retain their existing behavior

#### Scenario: Time out before receiving a Message preparation response

- **WHEN** Message preparation times out before the CLI receives a Command ID or submits the Message
- **THEN** the CLI does not display a Command ID
- **AND** it reports that the Message was not sent without changing the exit status or retry safety

### Requirement: Actionable closure refusals

Closure and Member removal diagnostics SHALL explain the blocker in English and Japanese and direct the caller to an applicable existing command.

#### Scenario: Task closure lacks a Result or is waiting for an input outcome

- **WHEN** Task closure is refused for a missing Result
- **THEN** the diagnostic explains that cancellation can end the Task when no Result will follow
- **AND** when input is still unresolved, the diagnostic explains when to repeat the original close and includes its original Command ID and target

#### Scenario: Team closure or Member removal is blocked

- **WHEN** open Tasks prevent Team closure or Member removal
- **THEN** the diagnostic points to Team status and explains which Tasks to close or cancel
- **AND** a missing target, an ambiguous name, and an occupied Role are described distinctly

### Requirement: Reconcile routine writes with their original identity

The CLI SHALL settle eligible writes with the original Command ID and
input, within the configured invocation deadline. If an eligible write
remains uncertain, the CLI SHALL identify the exact repeat command
without changing the existing `retry_safe` classification.

#### Scenario: Member addition commits before the response is lost

- **WHEN** the server records a Member addition and its response is lost
- **THEN** the CLI returns the recorded result after a successful replay
- **AND** the Ledger contains a single record for the command

#### Scenario: Exact repeat remains available

- **WHEN** recovery of an eligible command cannot settle the outcome
- **THEN** the CLI returns `client_outcome_unknown` with exit code 9 and `retry_safe: false`
- **AND** it provides `retry_same_command` with the original Command ID and input options
- **AND** it instructs the caller to supply the original stdin when required

#### Scenario: Seat verification fails after Prepare

- **WHEN** a prepared Member write fails the local seat recheck before sending Execute
- **THEN** the CLI reports the original typed verification failure and its recovery guidance
- **AND** a temporary observation failure or verification timeout is retry-safe
- **AND** the CLI sends neither Execute nor an outcome lookup

### Requirement: Preserve the registered Server when reusing enrollment

The CLI SHALL check the existing registration before contacting a Server with a reused Worker credential or changing the saved registration.

#### Scenario: A Node is already registered with a different Server

- **WHEN** the user requests `node add` for another Server without an enrollment for it that may already have completed
- **THEN** before requesting a terminal or contacting the Server, the CLI retains the current registration and gives `azami node delete` followed by `azami node add` for the requested Server
- **AND** it identifies any conflicting configuration file and environment variable to update or clear

#### Scenario: The user deletes the local registration

- **WHEN** the user runs `azami node delete` successfully
- **THEN** the CLI explains how to register a Server of the user's choice and leaves existing URL settings untouched

### Requirement: Report unsupported receipt hook installation

Windows setup SHALL report receipt hooks as unavailable and continue installing supported components. The direct hook installer SHALL refuse on Windows. Hook removal SHALL remain available.

#### Scenario: Set up a supported agent on Windows

- **WHEN** the user runs setup with a detected Claude Code or Codex installation on Windows
- **THEN** the CLI explains that receipt hooks are unavailable on Windows and does not change hook settings

#### Scenario: Manage an existing hook on Windows

- **WHEN** the user tries to install receipt hooks directly on Windows
- **THEN** the CLI refuses installation and leaves the settings unchanged
- **AND** the user can still uninstall existing hooks

### Requirement: Explain handshake incompatibility using received compatibility data

The CLI SHALL preserve the failure code, exit status, retry safety, and JSON fields when reporting an incompatible handshake. Received compatibility information SHALL NOT grant authority. The terminal diagnostic SHALL support English and Japanese.

#### Scenario: Valid wire ranges are disjoint

- **WHEN** the CLI or Worker receives a Server wire range that does not overlap the local wire range
- **AND** both ranges are valid
- **THEN** the diagnostic identifies the component whose maximum wire version is below the other's minimum and shows both ranges
- **AND** it suggests running `azami --version` for that component

#### Scenario: A negotiated Server omits a required capability

- **WHEN** the wire version is negotiated but the Server does not advertise a capability required for the operation
- **THEN** the diagnostic names the missing capability without inferring that either component is older
- **AND** it suggests running `azami --version` for the Server

#### Scenario: The handshake cannot establish the older component

- **WHEN** the handshake is incompatible and its available data does not establish which side is older or identify a missing capability
- **THEN** the diagnostic says the older side cannot be identified and shows the available wire ranges
- **AND** it suggests checking both installations with `azami --version`
