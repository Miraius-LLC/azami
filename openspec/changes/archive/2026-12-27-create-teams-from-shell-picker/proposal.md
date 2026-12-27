## Why

Opening Picker from a shell prevents users from creating a Team even when another window has a verified conversation and an available seat.

## What Changes

- Show the enrolled Node's eligible windows from a shell and let the user choose the coordinator.
- Distinguish a shell from an eligible agent window, including a Codex Member window before its conversation starts.
- Refresh unresolved windows while Picker is open, preserving unchanged choices.
- Verify the reviewed coordinator and initial seats before creation and deliver the formation notice to that coordinator.

## Capabilities

### Modified Capabilities

- `herdr-formation-picker` — Create Teams from a shell through the existing enrolled Node workflow.
