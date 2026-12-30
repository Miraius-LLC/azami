## MODIFIED Requirements

### Requirement: Print short commands and keep full identifiers available

The CLI and Worker SHALL prefer a verified short reference in routine
human-facing output where that form is safely resolvable. Machine identity
fields, generated reconciliation commands, and delivery correlation values
SHALL keep canonical IDs.

#### Scenario: Use a short read command in a Message notice

- **WHEN** the Worker renders a read-command notice and the Message reference is unique and the recipient window selects the destination Team uniquely
- **THEN** the notice includes `azami message read 1a2b3c4d` without a Team flag, type prefix, or body
- **AND** the offer retains the original canonical ID and the hook recovers it from the frame

#### Scenario: A short reference is unavailable for display

- **WHEN** the reference is ambiguous or the unique recipient Team cannot be established
- **THEN** a copyable notice uses the full ID and explicit immutable Team
- **AND** canonical JSON identity fields keep their original values in either case

#### Scenario: Recover a Message after a later collision

- **WHEN** a previously emitted short Message reference becomes ambiguous or unavailable after a seat change
- **THEN** guidance directs the recipient to select the original Team and page through its authorized JSON inbox, asking the sender for the Team when needed to find the full Message ID
- **AND** recovery commands retain an explicitly selected Team and do not substitute an inferred Team for the original one
- **AND** guidance directs the sender to the original immutable Team and full Command ID for a read-only receipt lookup with `</dev/null`

#### Scenario: Shorten routine Task Delivery instructions

- **WHEN** a Task reference is unique and the receiving window selects the destination Team uniquely
- **THEN** the Result and scope commands omit the Team and the Result command uses the short Task reference
- **AND** when these conditions cannot be confirmed, the commands use full IDs and explicit Team

#### Scenario: Display one exact Message read

- **WHEN** a verified user reads one Message by short or complete ID as text
- **THEN** the CLI identifies a recorded Member sender by Team and Member and prints the safely rendered body or expiry notice
- **AND** inbox history identifies the Message and the same sender, and JSON keeps canonical identities
- **AND** a generated sender Team ID is shown using its first eight hexadecimal digits
- **AND** an Operator Message does not acquire a sending Team

### Requirement: Keep routine native input concise

The Worker SHALL use one localized address line and omit repeated workflow
guidance from Message and Task notices. Message sender attribution SHALL include the first eight hexadecimal digits of a generated Team ID on the existing address line. Immutable IDs are retained for explicit command scope.

#### Scenario: Correlate a compact Delivery frame

- **WHEN** the Worker injects a native Message or Task notice
- **THEN** the trailer carries a fresh eight-digit hexadecimal Delivery reference registered as part of the bind
- **AND** a conflicting registration uses the complete Delivery ID and independent challenge
- **AND** the ledger verifies durable input admission against the registered bind for either ID spelling, and receipt processing verifies the authenticated Worker, native session, and matching challenge
- **AND** an unreadable Azami marker never qualifies as ordinary user input for continuation classification

#### Scenario: Identify the Message sender in the notice

- **WHEN** the recorded sender's Member ID has `member-` followed by 64 lowercase hexadecimal digits
- **THEN** the address line shows that prefix and the first eight digits followed by an ellipsis
- **AND** the full Member ID remains available in JSON reads for addressing replies

#### Scenario: Send a Message notice to Claude Code

- **WHEN** the Worker delivers a Message notice through the verified Claude Code session socket
- **THEN** the notice includes the address, the whole Message body and the Delivery receipt trailer
- **AND** if the body is unavailable, the notice carries the scoped read command in its place
- **AND** admission validity is capped by the notice deadline, including without a Message body
- **AND** if that deadline passes before the socket write, the Worker reports definitive non-submission

#### Scenario: Send a private Message to Codex

- **WHEN** admission succeeds for the verified Codex queue route and a live body is available
- **THEN** the Worker includes the body in the native input without placing it in process arguments or diagnostics
- **AND** if the body is unavailable, the notice retains its read command
- **AND** the Worker sends private text only before both the notice deadline and body expiry, including after native connection setup
- **AND** native enqueue alone does not establish a TurnStarted receipt
