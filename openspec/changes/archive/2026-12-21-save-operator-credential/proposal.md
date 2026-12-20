## Why

An Operator needs to remove a saved Client credential from a particular
device or profile. Code enrollment owns credential acquisition.

## What Changes

- Expose `azami operator forget` for the effective Operator origin.
- Report the independent removal outcomes of the existing protected stores
  without exposing the credential.

## Capabilities

### New Capabilities

- `operator-credential`: Forget the local Client credential for the
  effective Operator origin.

### Modified Capabilities

None.

## Impact

This operation affects local credential storage. Server-side revocation
uses the separate code-enrollment authority path.
