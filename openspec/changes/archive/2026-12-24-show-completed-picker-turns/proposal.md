## Why

Herdr reports a completed turn as `done`. The Picker and seating notice should distinguish a completed turn from an idle window or unavailable activity.

## What Changes

- Render the completed turn in the existing activity display and seating notice.
- Keep unrecognized activity on the existing unknown path.

## Capabilities

### Modified Capabilities

- `herdr-formation-picker`: Display completed turns using the reported activity.

## Impact

Herdr Picker activity and the localized seating notice.
