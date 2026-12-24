## Decisions

Share Member selector parsing. Resolve exact IDs before Role lookup and skip
Role lookup for `id=` selectors. Keep the original selector in the request
for intent verification and resolve it against the original seating when
reconciling a recorded command.

Validate missing Task completion conditions before dispatch and use the same
localized diagnostic with or without a supplied Command ID.
