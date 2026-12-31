## Why

When an explicit Message recipient cannot be found, a copied generated
Member ID with a missing digit is hard to distinguish from a missing seat.

## What Changes

- Add a digit-count hint when an explicit hexadecimal Member ID cannot be found.
- Keep recipient lookup, successful delivery, and the diagnostic code and shape unchanged.

## Capabilities

### Modified Capabilities

- `message-recipient-selection`

## Impact

Localized Message write guidance after the existing destination lookup.
