## Why

Automatic Task input expiry records uncertainty before a delayed receipt can arrive. Sending a separate notification for each expired Task attempt adds interruptions even when existing status commands already show the outcome.

## What Changes

- Show automatic Task input expiry in Task and Team status without queueing a sender notification.
- Keep historical Task expiry records and exclude their notice rows from direct delivery.
- Preserve Message expiry notifications and separate Task delivery failure notifications.

## Capabilities

### Modified Capabilities

- `formation-run-lifecycle`: Report automatic Task input expiry through status while retaining one-notice behavior for Message expiry.

## Impact

Storage and Server tests change. Existing ledgers require no migration.
