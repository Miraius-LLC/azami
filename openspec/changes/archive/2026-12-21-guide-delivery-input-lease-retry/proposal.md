## Why

When the Server rediscovers a Delivery admission after replacement, it can refuse a request while it waits out the recorded lease. The caller needs to know how long to wait and that the same command is safe to repeat.

## What Changes

- Classify an active input lease refusal as safe to repeat after the wait.
- Show approximate remaining seconds in English and Japanese when a deadline is available.
- Preserve the absolute deadline in the abandonment JSON diagnostic and the existing Server lease checks.

## Impact

The shared client and CLI diagnostics change. The wire and Ledger contracts stay the same.
