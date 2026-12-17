## Decisions

- Require the immutable Team ID in both authority modes. Use the verified local
  seat by default, with explicit Operator authority still supported.
- Check current coordinator authority when preparing the command and verify
  the seat binding and coordinator role under the Ledger write fence.
- Resolve short references through the existing registry. Use the canonical
  Delivery ID in the selected Team's transition and command comparison.
- Preserve the input lease, monotonic grace check, recorded actor and reason,
  and the existing behavior when the write outcome is unknown.
