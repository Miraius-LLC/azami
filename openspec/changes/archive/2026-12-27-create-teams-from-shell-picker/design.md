## Context

Picker opens in a Herdr window. A shell can provide layout and window identity but cannot supply a conversation.

## Decisions

- Use the enrolled Node to list its observed windows and vacancies without using a Member's authority. Keep seat-specific reads tied to their verified conversation.
- Use only the explicitly reviewed coordinator conversation for the existing enrolled create flow. Confirm its exact binding and the other reviewed seats at submission.
- Preserve the default coordinator when Picker opens from an eligible agent window. Allow selection of another eligible coordinator in the draft.
- Refresh unresolved rows on Herdr lifecycle events without granting seating authority. Use the verified window identity to select an eligible Member before its conversation starts.
