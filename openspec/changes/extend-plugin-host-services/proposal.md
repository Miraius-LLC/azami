## Why

Workers need a public plugin contract for observing the terminal host,
sending text to a verified session, and supplying resolved provider settings.
A shared contract lets Worker integration use these services while the
server keeps one observation view for seating and the picker.

## What Changes

- Add a Worker-side observation subscription with an initial snapshot,
  ordered updates, and explicit loss of continuity.
- Add conditional text submission. Hosts without an enforceable
  expected-session precondition report the Herdr route unavailable. The
  Worker defers delivery visibly when no eligible route can hand off.
- Pass a typed view of resolved, non-secret settings from the Worker to
  enabled providers.
- Extend the public Rust API additively and check it against the previous
  release with the plugin API compatibility gate.

## Capabilities

### New Capabilities

- `plugin-host-services` — Worker-side plugin contracts for host observations,
  guarded text submission, and resolved provider settings.

### Modified Capabilities

None.

## Impact

The public contract lives in `azami-plugin`. The Worker supplies services,
maps provider results into application operations, and loads the bundled
Herdr provider. The provider owns native Herdr I/O. Land this change after
AgentDefinition and before `connect-workers-to-server`. Worker transport,
picker rendering, delivery retry policy, and the external plugin wire
protocol have their own contracts.
