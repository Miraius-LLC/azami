## Why

Agents need actionable recovery after failed recipient selection and a clear distinction between a saved Report and its notification.

## What Changes

- Point unavailable short Message references to history when the acting Team is known.
- Return the notification state known at Report recording time.
- Give Task recipient failures the same scoped guidance as Message recipient failures.
- Document the JSON history and receipt fields in help and role guides.

## Impact

Existing commands, authorization, and persistence remain in place. The response carries facts from existing reads and writes.
