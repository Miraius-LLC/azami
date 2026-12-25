# Worker observation continuity

The Worker consumes the provider's initial pane snapshot and ordered changes.
The local view is available while the subscription has continuity. A gap,
disconnect, or cancelled in-flight read invalidates that view. A new
subscription supplies a fresh snapshot and starts a new observation sequence.

## Verification

The deterministic provider fixture returns an initial snapshot and a sequence
of changes or failures. Its submission method panics if called. The fixture
exercises the public Worker subscription operation without a runtime daemon.

```sh
cargo test --locked -p azami-worker
```

| Case | Result |
| --- | --- |
| Initial snapshot, session replacement and pane removal | The view reflected all three in order. Updating one pane preserved the other pane until its removal. |
| Gap and disconnect | Both invalidated the view. Subsequent reads returned the same failure without polling the abandoned subscription. A fresh snapshot restored the view. |
| In-flight read cancellation | The new test failed before cancellation handling invalidated the view. With the fix, dropping the pending read required a fresh snapshot and the old view was unavailable. |

The Worker suite passed five tests, including three subscription tests.
This fixture exercises continuity at the Worker boundary. The server
projection, real disconnect and restart behavior, and the end-to-end
latency budget remain in the
[Worker connection tasks](../../../openspec/changes/archive/2026-12-25-connect-workers-to-server/tasks.md).
Runtime latency is unmeasured.
