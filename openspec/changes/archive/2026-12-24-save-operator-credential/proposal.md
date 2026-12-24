## Why

Operators repeat the same token input for administrative commands. Users
need a supported way to save it once for the configured server and remove
it from local storage later.

## What Changes

- Add `azami operator save` and `azami operator forget` to setup help.
- Read the token from stdin with hidden terminal input. Use the existing
  origin-scoped Client credential store.
- Use the stored credential for configured Operator commands with terminal
  stdin. Preserve explicit token precedence and the
  separate Member and Worker credential paths.

## Capabilities

### New Capabilities

- `operator-credential`: Save and forget the local Client token for the
  effective Operator origin.

### Modified Capabilities

None.

## Impact

This changes local CLI configuration and credential storage. The server,
the ledger, and the authentication protocol retain their existing contracts.

## Closure

Saved Operator credentials and CLI acting modes were removed. Verified seats and protected Server-local administration supply the remaining authority.
