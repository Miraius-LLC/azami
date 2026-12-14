## Why

Synchronous diagnostic writes can stop the Worker connection task when
stderr or its lock stalls. Delivery and connection health should depend on
the transport and provider, with diagnostics available as best-effort evidence.

## What Changes

- Isolate active Worker diagnostics from terminal, pipe, file, and stderr lock waits.
- Bound buffered diagnostics, keep more useful records under pressure, and
  bound shutdown output behind one deadline, including the final JSON result.
- Preserve ordinary diagnostic records, destinations, and emission order.
  Leave foreground notices, the CLI, configuration and managed log locations
  as they are.

## Capabilities

### Modified Capabilities

- `worker-connection`: Define transport isolation and the diagnostic behavior
  during sink backpressure, failure, and shutdown.

## Impact

The Worker runtime and executable own the diagnostic queue and its lifetime.
Existing managed log sinks remain downstream. No new dependency, operator
steps, wire changes, or durable data changes are needed.
