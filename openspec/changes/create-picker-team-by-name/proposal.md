## Why

A coordinator starting a Team from Picker should need only a Team name.

## What Changes

- With no selected Formation file, use the same single-Role Formation as name-only CLI creation and review the invoking window as coordinator.
- Keep F for selecting a Formation file and keep the existing review and confirmation.

## Impact

- Affected spec: `herdr-formation-picker`.
- Affected code: Picker creation, localized guidance, and terminal fixtures.
- Keep the shared enrolled create path and its authorization.
