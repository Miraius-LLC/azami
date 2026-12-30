## Why

Tasks created while their destination observation is unavailable wait for a
scheduled first check even after the Worker verifies the destination. A
check also advances past other waiting Tasks in the same scan page.

## What Changes

- Check Tasks deferred before their first offer when the Worker can verify
  the current seat again.
- Start from the earliest waiting registration known to the connection
  when an initial deferral commits or its matching observation returns.
- Continue the existing scan from the checked Task so each remaining Task
  can be checked after the prior offer settles.
- Retain a restored Task's registration position while earlier work holds
  its window, and revisit it when the earlier work makes progress.

## Capabilities

### Modified Capabilities

- `task-create-delivery`: Advance the first read-only check after an
  initial observation gap.

## Impact

The Server reuses its existing observation wake, recovery scan, and input
admission. No protocol or storage format changes are needed.
