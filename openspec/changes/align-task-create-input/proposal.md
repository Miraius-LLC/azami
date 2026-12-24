## Why

Task create advertises exact Member IDs using `id=` but does not resolve them.
An omitted completion condition can be reported as a missing recipient.

## What Changes

- Use the same Member selector syntax for Tasks and Messages.
- Explain the required completion conditions in Task create help and errors.
- Keep Command ID-only lookup available without creation inputs.
