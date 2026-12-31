## Why

A Worker can put old read-only Message checks ahead of fresh input after
reconnecting. A slow endpoint then delays a Message whose input has not begun.

## What Changes

- Keep verification of old Message attempts off the fresh input slot.
- Keep input order and original-attempt Receipt reconciliation.

## Impact

- Affected spec: message-delivery
- Affected code: Worker direct delivery scheduling
