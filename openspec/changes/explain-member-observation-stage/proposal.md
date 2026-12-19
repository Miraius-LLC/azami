## Why

A temporary Member observation refusal has the same diagnostic whether
the CLI cannot read Herdr or the Server cannot verify the observation
while preparing or executing the command. Identifying the stage helps a
user inspect the right side of the connection.

## What Changes

- Identify the known observation stage in terminal and JSON diagnostics.
- Preserve the failure code, deadlines, retry safety, and next commands.

## Capabilities

### Modified Capabilities

- `cli-failures`: Include the stage of a temporary Member observation refusal.

## Impact

The CLI and client carry the diagnostic stage. RPCs and Ledger records retain
their current contracts.
