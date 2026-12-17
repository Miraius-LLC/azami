## ADDED Requirements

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
