## Why

A native route probe can exhaust its budget before admission and leave a
Delivery pending without a recorded reason. A transient foreground change
can also stop recovery for an otherwise eligible Delivery.

## What Changes

- Report an expired native route probe through the existing Delivery deferral
  and non-submission fields.
- Treat transient foreground observations as retryable during read-only
  recovery checks. Preserve refusal for a changed destination.

## Impact

Worker route selection and existing Team status and Task list output.
The change uses the existing protocol and Ledger Event formats.
