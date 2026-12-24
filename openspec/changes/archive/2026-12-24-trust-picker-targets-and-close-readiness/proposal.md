## Why

The Picker already has verified window identities and the Server's close
readiness. Display labels and Task summaries should not veto either action.

## What Changes

- Review additions to distinct windows with the same label and show their Node
  and pane beside the label.
- Use Server close readiness for confirmation. Mark missing Task descriptions
  and show a command for the same Team and Member authority when closure stops.

## Impact

- Affected spec: `herdr-formation-picker`.
- Keep the existing binding, revision, authorization and confirmation paths.
