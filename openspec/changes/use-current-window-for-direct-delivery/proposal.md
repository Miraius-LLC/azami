## Why

A direct dispatch can read a newly attached seat using a window inventory from before attachment. The resulting non-delivery notice asks the sender to check a seat that is already ready.

## What Changes

- Decide whether to offer a waiting Message or report a missing window using a window inventory read after the waiting rows.
- Keep sending genuine missing-window notices on the first dispatch that observes the absence.

## Capabilities

### Modified Capabilities

- `message-delivery`: Keep a returning conversation from triggering a false non-delivery notice.

## Impact

Server-side direct dispatch only.
