## Context

Input expiry records an event for the original admission. Task status is projected from that event and any subsequent Receipt. A separate direct notification row is not needed for this projection.

## Decisions

- Stop registering a direct notification for automatically expired Task input.
- Exclude historical rows at the direct read boundary by removing the Task expiry event from the waiting query. Keep the event, row, and recorded evidence in storage.
- Leave Message expiry and Task failure notification routes in place.
- Offer the existing Task list command when a Task wait timeout does not already suggest it.
