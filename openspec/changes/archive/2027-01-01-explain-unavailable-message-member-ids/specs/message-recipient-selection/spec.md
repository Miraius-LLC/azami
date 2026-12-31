## ADDED Requirements

### Requirement: Explain a possible copied Member ID error

A Message write SHALL use the existing Server recipient lookup for both generated and custom Member IDs. When the Server reports the destination unavailable for an explicit `id=member-…` whose non-empty suffix is hexadecimal and is neither 64 nor 8 digits, the CLI SHALL append advice giving the supplied digit count and directing the sender to `azami member list`. The failure classification, exit status, retry safety, and JSON field structure SHALL remain unchanged.

#### Scenario: A copied generated ID is missing one digit

- **WHEN** the sender supplies an unavailable explicit Member ID with 63 hexadecimal digits after `member-`
- **THEN** the ordinary destination-unavailable diagnostic also reports the supplied length and how to check the ID

#### Scenario: A custom Member ID has 63 hexadecimal digits

- **WHEN** the same format identifies an existing authorized Member
- **THEN** the Message is recorded and can be read by that Member without an ID-format warning
