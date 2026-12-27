## Direct delivery

- [ ] Verify that a Claude Code conversation reopened in another Herdr window receives its waiting Message or Report once, using the original seat and delivery identity. Track the seat fix in [cross-window seat recovery](../rebind-member-session/tasks.md).
- [ ] Verify on installed builds that a pending queue acceptance report leaves the next delivery free to proceed without repeating input, and that the current assignee's Result clears the waiting display without creating a Receipt.
- [x] Notify the sender when handoff fails. Withdraw a failure notice that has yet to reach the sender when a late Receipt confirms the original delivery.

A lost queue acknowledgement can trigger an unconfirmed-input notice before the recipient starts reading, because an idle conversation can still be accepting the original input.

## Delivery route consolidation (next release)

- [ ] 1. Route Tasks, Reports, Messages, and cancellation or closure notices through the same committed input permission and original-attempt reconciliation, while preserving purpose-specific eligibility. Test the cancellation route for reconnect and replacement, changed session, missing destination, Team end before admission, late Receipt, and no resend after uncertain input.
- [ ] 3. Retire the replaced delivery route after the matching CLI, Server, and Workers are installed; preserve the current Ledger commitments and Receipts across replacement.
