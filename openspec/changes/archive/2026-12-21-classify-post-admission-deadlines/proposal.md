## Why

A Claude notification can expire after input admission while the Worker
is still observing the session or opening its socket. The Delivery can
then report unavailability for an attempt that exhausted its deadline.

## What Changes

- Record expiry up to the first possible write as deadline non-submission,
  with the original admission.
- Preserve unavailability for ordinary pre-write observation and socket
  failures.

## Capabilities

### Modified Capabilities

- `message-delivery`: Classify pre-write deadlines consistently on both
  supported Claude socket platforms.

## Impact

Worker native input and the existing Delivery deferral details.
