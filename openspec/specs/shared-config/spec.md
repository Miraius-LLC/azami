# shared-config Specification

## Purpose

Record the Keychain write-failure contract for legacy enrolled Operator
credentials. The current CLI retires that credential path under the
[Operator credential contract](../operator-credential/spec.md).

## Requirements

### Requirement: Handle a macOS Keychain save refusal

On macOS, Azami SHALL attempt to create an Operator credential in the user Keychain only after lookup reports the item absent. If creation is explicitly refused because user interaction is unavailable, Azami SHALL save the credential in the existing protected file for that origin. Other Keychain save failures SHALL report the stage and numeric OSStatus without revealing the credential. An uncertain write SHALL never cause a second save to the protected file.

#### Scenario: The session cannot authorize creating an absent item

- **WHEN** Keychain lookup reports no item and creation returns errSecInteractionNotAllowed
- **THEN** save reports the protected file as the source if writing that file succeeds
- **AND** the Operator can use and remove that credential through the existing commands

#### Scenario: Lookup fails for another reason

- **WHEN** the existing item lookup fails with an error other than errSecItemNotFound
- **THEN** Azami reports the lookup stage and numeric OSStatus without attempting to create an item or write a protected file

#### Scenario: The write cannot be confirmed

- **WHEN** creation or update fails outside the explicit fallback case
- **THEN** Azami reports the stage and numeric OSStatus and leaves any existing protected file intact

#### Scenario: Replace an existing Operator item

- **WHEN** the Operator saves a credential for an existing item
- **THEN** Azami looks up the item reference without requesting its saved secret and uses normal Keychain write authorization to update it

#### Scenario: Keychain denies interaction or access

- **WHEN** a Keychain save failure is returned to the Operator
- **THEN** the JSON failure identifies the stage, numeric OSStatus, and classified reason
- **AND** the terminal explains the relevant recovery, including checking the Keychain lock or login session when interaction is refused

#### Scenario: Keychain write succeeds but the replacement cannot be selected

- **WHEN** an Operator save writes to Keychain and a protected file already exists for that origin
- **THEN** Azami removes the protected file only if normal interactive selection returns the new credential from Keychain
- **AND** when selection cannot confirm the new value, Azami retains the protected file and reports cleanup as unconfirmed
