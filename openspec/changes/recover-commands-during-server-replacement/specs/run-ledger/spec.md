## ADDED Requirements

### Requirement: Activate a gated Event version at its first committed append

The adapters SHALL advertise reader support independently of activation.
They SHALL activate a previously inactive gated Event kind and version only
in the transaction that first commits an Event with that pair. Under the
ledger writer fence the transaction SHALL verify support by the current
writer and every live registered reader. Reader admission SHALL reject an
incompatible activated pair and existing activations SHALL remain durable.

#### Scenario: Open a Ledger during replacement without using a new encoding

- **WHEN** a candidate advertises an additional codec and starts, renews, or retires without appending an Event with that pair
- **THEN** the pair remains inactive
- **AND** an otherwise compatible prior reader can open the same Ledger and read any shared-format writes

#### Scenario: Race reader admission and a first append

- **WHEN** admission of an incompatible reader races the first append of a new pair
- **THEN** the writer fence orders them so that the admitted reader blocks activation or the committed activation blocks reader admission
- **AND** a refused or rolled-back append leaves no newly active pair, Event, or command result
