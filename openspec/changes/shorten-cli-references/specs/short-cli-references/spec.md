# Short CLI references

## Purpose

Short references make ordinary seated Message and Task commands easier to
copy while preserving authorization, stable recovery, and durable identities.

## ADDED Requirements

### Requirement: Resolve short references under established authority

Exact Message read, Task read, initial explicit Task wait and first Report
SHALL accept eight ASCII hex digits or a full ID. A short reference SHALL
resolve only if unique across retained records of its type in the Ledger.
The caller SHALL select scope through the existing verified-seat rules.
Lookup SHALL apply existing authority within that scope.

#### Scenario: Read a Message from a verified seat

- **WHEN** a seated original sender or recipient runs `azami message read 1a2b3c4d` and the reference identifies one retained Message in the Ledger
- **THEN** the CLI resolves the Team from the verified seat and returns the same authorized result as the full Message ID
- **AND** body retention and the final live authority check still apply

#### Scenario: Refuse a Message collision without revealing invisible records

- **WHEN** a short Message reference collides, including with an identity whose body expired
- **THEN** the command SHALL NOT return any Message for that reference
- **AND** a collision that is not already evident from authorized records has the same diagnostic as an unavailable reference
- **AND** the CLI requires a full ID and returns no hidden record's Team, identity, count, or content
- **AND** a caller may infer the existence of another match if a previously usable reference fails while the full ID still works

#### Scenario: Refuse a Task collision outside the default list

- **WHEN** two retained Task records share a reference, including across Teams or when one is closed, canceled, expired, or off-page
- **THEN** a short selector SHALL require a full ID and SHALL NOT choose either Task, even after the caller's seat moves to the other Team
- **AND** no Reader or Report is started for the ambiguous reference
- **AND** the same nondisclosure rules apply as for Messages
- **AND** Prepare SHALL verify Report or ReadReports authority on each expanded Task before returning any canonical target IDs

#### Scenario: Preserve the original Target for reporting and continuations

- **WHEN** an authorized first Report or an initial wait uses short references from one applicable verified seat, with or without an explicit Team
- **THEN** Prepare pins the original Team and the full Task IDs
- **AND** Execute, continuations and reconciliation SHALL use those canonical identities
- **AND** a Task that changes eligibility before commit SHALL NOT redirect a Report to another Task

#### Scenario: Require explicit scope when several seats are applicable

- **WHEN** a short Message or Task reference is supplied with several applicable verified seats or without a required seat
- **THEN** the existing scope or authority diagnostic applies
- **AND** the reference is not used to search for an acting seat across Teams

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
- **THEN** the CLI prints the safely rendered body or expiry notice without an identifier heading
- **AND** an inbox listing identifies the Message and sender, and JSON keeps canonical identities

### Requirement: Keep routine native input concise

The Worker SHALL use one localized address line and omit repeated workflow
guidance from Message and Task notices. It SHALL prefer Team names on the
address line and retain immutable IDs for explicit command scope.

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

### Requirement: Shorten common invocation syntax without changing intent

Everyday help and Agent skill examples SHALL use the shortest supported
forms that preserve scope and explicit choices. The existing long forms
SHALL remain accepted.

#### Scenario: Address a Member from a verified source seat

- **WHEN** a sender runs `azami message write member member-8` with a body and one applicable verified seat
- **THEN** it has the same intent as the explicit `--member` form
- **AND** contradictory target selectors are rejected without creating a Message

#### Scenario: Reconcile a recorded Message

- **WHEN** guidance emits a seated Message write lookup
- **THEN** it uses `-c` with the original full Command ID, explicit immutable source Team and `</dev/null`
- **AND** the lookup remains read-only and accepts the equivalent `--command-id` spelling
- **AND** a short option does not authorize a different caller or change the Command ID value

#### Scenario: Look up a recorded send by its short reference

- **WHEN** the original seated sender, or the original Operator of an announcement, supplies a unique eight-digit reference with `message write -c` and empty stdin
- **THEN** the CLI returns the same recorded outcome and canonical Command ID, including in the generated lookup command, without submitting a Message
- **AND** announcements resolve only by the public root Command ID, while all retained Message identities still count toward ambiguity
- **AND** missing, conflicting, unauthorized, or uncommitted references ask for the complete Command ID without exposing other records
- **AND** Operator lookup retains explicit Operator mode and seated lookup retains the original Team

### Requirement: Complete Tasks using a short reference

Seated Task close and cancel SHALL resolve unique eight-digit Task references through the existing preparation path. Preparation SHALL pin the canonical Team and Task before execution. An ambiguous reference SHALL leave the Ledger unchanged.

#### Scenario: Complete a Task from its short reference

- **WHEN** the verified coordinator supplies a unique eight-digit Task reference to close or cancel
- **THEN** execution uses the prepared full Task ID
- **AND** the corresponding JSON receipt includes the full Task ID

#### Scenario: Two Tasks share a reference

- **WHEN** a short Task reference matches multiple retained Task IDs
- **THEN** close and cancel reject it without appending an Event
- **AND** a caller can disambiguate using an authorized full Task ID

- **AND** an uncertain write is recovered with the original canonical Team, Task and Command ID

### Requirement: Keep routine human references short

Human-facing Task and Message lists SHALL show the eight-digit reference for generated IDs. Named Task selectors and canonical JSON identities SHALL retain their original spelling.

#### Scenario: Read a Task in different output formats

- **WHEN** a caller lists the same generated Task in text and JSON
- **THEN** text shows its eight-digit reference and JSON carries the full ID
