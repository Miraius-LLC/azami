## ADDED Requirements

### Requirement: Refuse retired native Delivery markers

The native hook SHALL reject v1 Delivery marker evidence at the retired
intake boundary. It SHALL keep supported v2 and v3 framing, native session
matching and input admission. A rejected Azami marker SHALL NOT be
treated as an ordinary prompt or authorize a new Delivery.

#### Scenario: A provider resumes an archived conversation

- **WHEN** the provider reports an old prompt containing a retired v1 marker
- **THEN** there is no new input, binding, or Receipt for that marker
- **AND** durable evidence saved through the current path remains recoverable

#### Scenario: A supported delivery uses a compact token

- **WHEN** native binding succeeds without registering a v3 reference
- **THEN** v2 framing and verified receipt intake remain available

### Requirement: Preserve owned hook repair and durable intake

Hook changes SHALL preserve the public install and uninstall behavior,
including ownership recognition for a verified old definition and
preservation of unverified definitions. Current hook reports SHALL
keep the established intake acknowledgements and validation. A durable
Receipt acknowledgement SHALL follow protected storage.

#### Scenario: A durable acknowledgement is lost

- **WHEN** a current hook report was saved but the sender did not see its acknowledgement
- **THEN** the Receipt remains available for the original command after Worker restart
- **AND** reconciliation sends no duplicate input

#### Scenario: A hook could not be identified as Azami's

- **WHEN** hook repair encounters an old-looking hook with unverified ownership
- **THEN** the hook is preserved and an actionable diagnostic identifies the repair boundary
