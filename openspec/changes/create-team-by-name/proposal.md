## Why

Starting a Team should require only its name. A Formation file and explicit pane labels are useful when defining more Roles, but are unnecessary for a coordinator's first seat.

## What Changes

- Let an enrolled, verified window create a Team with `azami team create NAME`.
- Infer the coordinator's current window when the caller omits its seat. Keep explicit Formation files and initial seating available.
- Guide the coordinator to add Roles and seats after creation.

## Impact

- Affected spec: `formation-run-lifecycle`.
- Affected code: CLI Team creation, help, and documentation.
- Keep the existing Server requests, Ledger, and follow-on authorization.
