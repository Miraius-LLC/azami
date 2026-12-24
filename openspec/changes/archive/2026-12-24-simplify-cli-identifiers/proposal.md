## Why

Azami can generate identifiers for routine actions and already knows the current
identifier format. Requiring callers to repeat them adds avoidable friction.

## What Changes

- Generate a Command ID for a Team rename when the caller omits it.
- Filter Team and pane inventories by the current registered Node ID using `--node`.
- Separate exact Task creation lookup from creation by the presence of creation
  inputs. Use the Team selector only for scope.
