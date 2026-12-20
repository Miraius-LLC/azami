## Why

A caller who saves only the first line of an uncertain write failure can
lose the Command ID needed to check whether the write was recorded.

## What Changes

- Put the original Command ID in the first terminal error line whenever
  an outcome is unknown and the CLI knows the ID.
- Describe a Message preparation timeout without an ID or an attempted
  submission when the CLI has not reached submission.
- Preserve the JSON report, exit status, retry safety, and next commands.

## Capabilities

### Modified Capabilities

- `cli-failures`: Keep the Command ID visible in the first terminal line.
