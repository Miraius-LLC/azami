## Why

macOS can refuse creation of an Operator Keychain item when interaction is unavailable. The current error hides the failed operation and leaves the Operator without a saved token.

## What Changes

- Report the operation and OSStatus when macOS refuses a Keychain save.
- Use the existing protected file if the item is absent and Keychain explicitly denies interaction during creation.

## Capabilities

### Modified Capabilities

- `shared-config`: Define the macOS credential save failure and fallback boundary.
