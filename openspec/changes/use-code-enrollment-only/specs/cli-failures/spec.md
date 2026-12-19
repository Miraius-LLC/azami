## ADDED Requirements

### Requirement: Explain failures of enrolled credentials

Diagnostics for supported operations SHALL retain established failure
classifications and distinguish missing credentials, remote rejection, and
unverified Member seats. They SHALL disclose no credential values.

#### Scenario: No local Operator credential

- **WHEN** an Operator invocation finds no enrolled credential at its resolved origin
- **THEN** the CLI retains `client_authentication_failed` and exit 12 and guides the caller to code enrollment

#### Scenario: Remote rejection

- **WHEN** the Server rejects an enrolled credential
- **THEN** guidance identifies the remote rejection without displaying the credential or claiming it was absent locally

#### Scenario: Lose the result of Worker revocation

- **WHEN** revocation is interrupted while waiting for the Server or the response is lost
- **THEN** guidance says revocation may have completed and directs the Operator to repeat it for the same origin and Node

#### Scenario: Interrupt or lose the result of code enrollment

- **WHEN** the Worker bearer or its origin cannot be saved, or completion may have run without returning its result
- **THEN** guidance directs the requester to resume the same attempt and distinguishes that action from recovering an already stored bearer
- **AND** it discloses no bearer, code, or verification phrase

#### Scenario: Cancel hidden enrollment input

- **WHEN** a code or verification-phrase prompt is interrupted before dispatch
- **THEN** Azami restores the terminal, sends no decision, and does not expose the input

#### Scenario: Read from a terminal without a seat

- **WHEN** a Member read has no local pane context or discovery verifies no current seats for that pane
- **THEN** Azami explains that the terminal has no verified Member seat
- **AND** if the command supports an Operator form, it offers that form to an authorized Operator
- **AND** own-seat `member show` directs the caller to a seated pane, while Operator guidance for inspecting another Member requires explicit Team and non-self Member targets
- **AND** Operator guidance for `team show` and `member list` requires an explicit Team
- **AND** for a Member-only read it directs the caller to a seated pane
- **AND** observation failures and failures to match an explicit Team after discovery retain their own diagnostic scope
- **AND** a verified unseated pane with an explicit Team still receives unseated guidance, while an observed seat on a different Team remains an ordinary selection miss

### Requirement: Diagnose a retired Operator environment input

An explicitly selected Operator invocation, credential-resolving
`config explain`, or enrollment invocation including Worker-only join
SHALL reject a present `AZAMI_TOKEN` before credential selection, input,
RPC dispatch, or protected-state changes. Help, version, and offline
skills SHALL bypass the check. Text and JSON SHALL use
`legacy_operator_token_configured`, exit 78 and `retry_safe: false`.

#### Scenario: Protect the caller's choice of Operator credential

- **GIVEN** an enrolled Client credential is stored and `AZAMI_TOKEN` is present, including an empty value
- **WHEN** an affected invocation runs
- **THEN** it returns the same diagnostic classification in human or JSON output and makes no request with either credential
- **AND** it guides the user to unset the variable and use code enrollment or a saved account without showing the value
- **AND** with the variable unset, an explicit Operator operation uses the saved Client, `config explain` identifies the saved source, and Worker-only join can start approved-code enrollment
- **AND** help, version, and offline skills remain available with a nonempty, empty, or unset variable

#### Scenario: Lose the result of Client self-revocation

- **WHEN** the connection is lost after dispatch and Client self-revocation cannot be confirmed
- **THEN** text and JSON report an unknown outcome with the canonical origin and non-secret Client credential ID and guide the caller to the read-only status check on the protected local management entry
- **AND** the result discloses no credential value
- **AND** guidance does not direct the caller to retry using the possibly revoked Client credential

## REMOVED Requirements

### Requirement: Explain credential failure provenance

**Reason**: The v0.0.3 cutover removes the pairing and manual bearer paths described by this requirement.
**Migration**: The enrolled-credential requirement retains the diagnostics for supported operations and covers code-enrollment recovery.
