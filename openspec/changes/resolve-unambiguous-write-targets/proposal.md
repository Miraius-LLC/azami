## Why

A coordinator commonly knows the Team name, has one Result to accept, or has one
eligible terminal window to seat. Requiring the corresponding ID in these
cases adds work before the command can run.

## What changes

- Allow a seated coordinator to close a Team by name.
- Allow Task closure without a Task ID when the selected Team has exactly one
  open Task with a Result from its current assignment.
- Allow member addition without a window selector when there is exactly one
  eligible window.
- Report ambiguity before changing the Ledger, and keep resolved targets fixed
  during execution and reconciliation.
