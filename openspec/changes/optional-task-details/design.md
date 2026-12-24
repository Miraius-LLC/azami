## Decisions

Use the existing empty criteria list and empty wire reason to represent
absence. Persist an empty reason on the existing cancellation Event.
The Event records cancellation independently of the optional text.
Preserve nonblank supplied text as written. Existing readers that
require nonempty criteria or a nonempty cancellation reason may reject
these records during replay. Qualify rollback with a disposable Ledger.

Render the recorded cancellation and its delivery even when the reason
is absent. Treat an absent reason as absent data in JSON and use a label
in text. Leave the Formation examples separate from Task creation.

## Rollback qualification

A preceding Server built from `c602e98d0` reached Ready on each
disposable SQLite Ledger. Its Team read succeeded with both details
provided. A missing acceptance criterion list and a missing
cancellation reason each caused `ledger_history_unreadable` when
tested independently. After either omission is recorded, the preceding
Server cannot serve that Team. Keep a backup taken before enabling
these writes if returning to that build is necessary.
