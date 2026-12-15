## ADDED Requirements

### Requirement: Identify invocation mistakes safely

Argument failures SHALL identify missing canonical arguments, unknown input positions, or the canonical argument whose value has an invalid shape. They SHALL provide the nearest recognized command's help and safe canonical spelling suggestions supplied by clap. They SHALL NOT echo supplied values or unknown input text. Parsing failures SHALL remain invalid_arguments with exit 2 and retry_safe false.

#### Scenario: Missing required option

- **WHEN** `azami run status` lacks its required Run selection
- **THEN** the diagnostic names `--run` and provides `azami run status --help`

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

Definitive Member binding rejection SHALL offer available Worker help as a static next command. This version SHALL NOT advertise the unavailable `azami member current` command. Missing Run and mismatched Member outcomes SHALL remain indistinguishable in messages and structured details. Rendering SHALL perform no additional IPC, network requests, discovery or actor-switch retries and SHALL preserve failure classification.

#### Scenario: Explain proven Member verification stages

- **WHEN** Member verification stops because the local pane context is missing, there is no usable observation, the observed binding changed, or a verification deadline elapsed
- **THEN** the diagnostic reports the verified stage and offers an existing command to inspect or restore the seat
- **AND** the diagnostic omits supplied identities, observations and credentials
- **AND** server errors distinguish an observation or expired preparation only after verifying ownership of the relevant binding or proof
- **AND** missing, unknown or foreign seats and unrecognized server reasons retain the opaque rejection and its recovery guidance
- **AND** peers using older versions retain the existing transport status and can continue to verify seats

#### Scenario: Missing Run or different Member

- **WHEN** Member authority is rejected for a missing Run or a Member binding mismatch
- **THEN** both outcomes give the same safe identity guidance with client_member_credential_rejected, exit 15 and unchanged retry safety
- **AND** neither exposes Run existence, another Member's identity, nor supplied identifiers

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

#### Scenario: Omit unavailable seat discovery

- **WHEN** a definitive Operator authentication/actor or Member binding rejection is rendered
- **THEN** configuration or Worker help remains available and the unavailable member current command is absent
