# Worker connection delta

## ADDED Requirements

### Requirement: Identify the Worker pairing result

In terminal output mode, `azami worker pairing SERVER` SHALL label the
Node ID and pairing input on standard output. The pairing input SHALL
appear alone on the line immediately following its label. The command
SHALL continue to reject JSON mode or nonterminal standard output before
issuing a pairing input.

#### Scenario: Copy the pairing input without its label

- **WHEN** an authorized Operator issues a pairing input with standard output attached to a terminal
- **THEN** the result identifies the Node ID and pairing input separately
- **AND** the secret line contains only the pairing input, without a label, quote, command, indentation, or decoration

#### Scenario: Reject a machine-output request

- **GIVEN** the server endpoint and configuration validated before output-mode checks are valid
- **WHEN** pairing is invoked with JSON mode or redirected standard output
- **THEN** it returns the existing invalid-arguments failure without issuing a pairing input
- **AND** neither output stream contains a pairing secret

### Requirement: Explain the next enrollment action without secrets

Pairing SHALL write next-action guidance to standard error, including
`azami worker join SERVER` for the validated server origin and instructions
to paste only the pairing input. Guidance SHALL contain no credential.
Human labels, guidance, and prompts SHALL follow the existing presentation
language rules. JSON diagnostics SHALL remain English without prose prompts.

#### Scenario: Continue enrollment on the Worker machine

- **WHEN** pairing succeeds in terminal output mode
- **THEN** standard error tells the user to run the join command on the Worker machine and paste the pairing input when prompted
- **AND** the displayed command preserves the validated origin as a single shell argument without including either the Client token or the pairing input
- **AND** standard error contains no pairing secret even when redirected

#### Scenario: Use the selected presentation language

- **WHEN** the caller selects Japanese or English through the existing display preference rules
- **THEN** labels and human guidance use the resolved language
- **AND** command names, the Node ID, origin, and pairing input are not translated

### Requirement: Hide terminal input for Worker join

When join reads terminal stdin, it SHALL disable input echo and read one
pairing input on Enter, with a prompt on standard error in terminal output
mode. This behavior SHALL apply only to join. It SHALL restore terminal
settings after completion, cancellation, or a handled input failure, and
SHALL fail without enrollment if hidden input cannot be established.

#### Scenario: Paste a secret on a terminal

- **WHEN** join reads terminal stdin in terminal output mode
- **THEN** it prompts on standard error to paste the pairing input and press Enter, explaining that the input will not appear on screen
- **AND** it accepts the pairing input without echoing it
- **AND** pressing Enter completes input without requiring EOF
- **AND** stdout contains no prompt or submitted pairing input

#### Scenario: Keep JSON diagnostics parseable

- **WHEN** join uses JSON mode with terminal stdin
- **THEN** input remains hidden and no prose prompt is written
- **AND** any failure uses the existing JSON diagnostic contract without including the submitted input

#### Scenario: Cancel or fail hidden input

- **WHEN** terminal input is cancelled or a handled terminal-input operation fails
- **THEN** join restores any terminal settings it changed and performs no enrollment
- **AND** a reported failure has a typed code, retry safety, next command, and exit status without secret text
- **AND** failure to disable echo does not fall back to visible input

#### Scenario: Interrupt the enrollment response wait

- **WHEN** terminal join has finished input and receives SIGINT, SIGTERM, SIGHUP or SIGQUIT while awaiting enrollment
- **THEN** it stops waiting and reports a typed, non-retry-safe interrupted outcome without saving a new credential
- **AND** it explains that registration may have completed remotely and provides verification and Operator revocation guidance rather than claiming no attempt occurred
- **AND** the same signal receivers remain active across input and network wait

#### Scenario: Terminal disappears or termination is uncatchable

- **WHEN** the input terminal disappears or SIGKILL terminates join
- **THEN** restoration is not guaranteed and documentation states this limitation
- **AND** handled terminal disappearance does not fall back to visible input or start enrollment after an input failure

#### Scenario: Preserve Operator administration input

- **WHEN** an Operator invokes pairing or revoke
- **THEN** the existing Client-token stdin behavior remains unchanged
- **AND** the join-only hidden-input prompt is not used

### Requirement: Preserve redirected Worker join input

For nonterminal stdin, join SHALL preserve its existing bounded first-line
reader, CR/LF removal, empty-input rejection, and input-size validation.
It SHALL issue no interactive prompt, change no terminal settings, and
open no controlling terminal. Enrollment authentication, TLS verification,
protected storage, and recovery SHALL retain their existing contracts.

#### Scenario: Read a pipe without waiting for its closure

- **WHEN** a pipe supplies a complete first line and remains open
- **THEN** join reads that line without waiting for EOF and does not combine subsequent lines with the input

#### Scenario: Preserve redirected input edge cases

- **WHEN** redirected stdin supplies LF, CRLF, or a nonempty first line terminated by EOF
- **THEN** join applies the existing newline removal and size rules without trimming other whitespace
- **AND** empty input and inputs rejected by the existing size validation still fail without enrollment

#### Scenario: Retain an existing credential after rejection

- **WHEN** the server rejects a supplied pairing input or TLS verification fails
- **THEN** join preserves the prior saved credential under the existing enrollment contract
- **AND** neither diagnostics nor guidance expose the input

### Requirement: Confirm Worker administration without exposing credentials

Successful join SHALL acknowledge the Node ID and validated server origin
after saving the credential and origin. Successful revoke SHALL acknowledge
the requested Node ID and server origin after the server confirms revocation.
Human acknowledgments SHALL be localized. JSON SHALL contain one success
record with `result.node_id`, `result.server_url`, and `result.status`
(`enrolled` or `revoked`). Neither format includes credentials.

#### Scenario: Reject an empty credential before enrollment or administration

- **WHEN** supported stdin for pairing, join, or revoke supplies EOF or a first line containing only whitespace
- **THEN** the CLI reports `worker_input_empty` with a command-specific next action and makes no request
- **AND** JSON diagnostics contain no prompt or submitted value
- **AND** pairing secrets remain restricted to intentional terminal pairing output
