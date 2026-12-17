# Short CLI references

## Purpose

Short references make ordinary seated Message and Task commands easier to
copy while preserving authorization, stable recovery, and durable identities.

## ADDED Requirements

### Requirement: Resolve short references under established authority

Exact Message read, Task read, initial explicit Task wait and first Report
with an immutable Team SHALL accept eight ASCII hex digits or a full ID.
Short references SHALL resolve against retained identities after selecting
the Team and actor, with the operation's existing authority in the same
storage snapshot. A reference SHALL NOT substitute another identity or Team.

#### Scenario: Read a Message from a verified seat

- **WHEN** a seated original sender or recipient runs `azami message read 1a2b3c4d` and the reference identifies one retained Message in the Ledger
- **THEN** the CLI resolves the Team from the verified seat and returns the same authorized result as the full Message ID
- **AND** body retention and the final live authority check still apply

#### Scenario: Refuse a Message collision without revealing invisible records

- **WHEN** a short Message reference collides, including with an identity whose body expired
- **THEN** the command SHALL NOT return any Message for that reference
- **AND** a collision that is not already evident from authorized records has the same diagnostic as an unavailable reference
- **AND** the CLI supplies a recovery hint that uses an authorized full ID, without exposing hidden identities or counts

#### Scenario: Refuse a Task collision outside the default list

- **WHEN** two Task IDs in the selected Team share a reference and one is closed, canceled, or off-page
- **THEN** a short selector SHALL NOT choose the other Task
- **AND** no Reader or Report is started for the ambiguous reference
- **AND** a unique authorized full Task ID can be supplied instead

#### Scenario: Preserve the original Target for reporting and continuations

- **WHEN** an authorized first Report uses a short Task reference with an explicit immutable Team, or a wait starts with short references
- **THEN** the resolved full IDs are pinned before dispatch
- **AND** revalidation, recovery help and wait continuations SHALL use the original Team and canonical targets
- **AND** if Report scope is missing or a Task changes eligibility before commit, the CLI and Server fail without recording a Report against another Task

#### Scenario: Require explicit scope when several seats are applicable

- **WHEN** a short Message or Task reference is supplied with several applicable verified seats or without a required seat
- **THEN** the existing scope or authority diagnostic applies
- **AND** the reference is not used to search for an acting seat across Teams

### Requirement: Print short commands and keep full identifiers available

The CLI and Worker SHALL prefer a verified short reference in routine
human-facing output where that form is safely resolvable. Machine identity
fields, generated reconciliation commands, and delivery correlation values
SHALL keep canonical IDs.

#### Scenario: Send a short native Message notice

- **WHEN** the standard Message notice targets a verified seat, the short reference is eligible, and the advertised syntax is supported
- **THEN** the notice includes `azami message read 1a2b3c4d` without a Team flag, type prefix, or body
- **AND** the offer and handoff correlation frame keep the original canonical IDs

#### Scenario: A short reference is unavailable for display

- **WHEN** a reference is ambiguous, ineligible, or unsupported by the selected notice path
- **THEN** human-facing output uses the canonical reference, and a copyable notice retains explicit Team scope
- **AND** canonical JSON identity fields keep their original values in either case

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
