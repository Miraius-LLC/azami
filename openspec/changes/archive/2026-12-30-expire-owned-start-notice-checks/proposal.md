## Why

A Worker can keep checking whether an owned conversation accepted a start-unconfirmed notice after the notice has expired. Those checks compete with other deliveries to the same window.

## What Changes

- Give the owning Worker the existing retention deadline with each start-unconfirmed notice.
- Stop read-only checks at that deadline. Keep uncertain submissions read-only throughout reconciliation.

## Capabilities

### Modified Capabilities

- `direct-delivery`: Bound retries for start-unconfirmed notices to their retention deadline.

## Impact

The Server and Worker reuse the existing delivery deadline and outcome report.
