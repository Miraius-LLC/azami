# Worker observation report wire contract

A negotiated Worker can send observation reports through the unary
`ReportObservations` operation. The request carries a connection generation,
a sequence, and one report payload. The receiver derives Node identity from
the authenticated Worker credential. The protocol carries no caller-selected
Node identity. The operation requires both `worker.connection-generation`
and `worker.observations`.

## Verification

Run the protocol tests and the checked-in binding regeneration check with the
workspace's locked dependencies.

```sh
cargo test --locked -p azami-protocol
```

| Case | Expected outcome |
| --- | --- |
| Empty snapshot | An explicitly empty snapshot survives encoding and decodes separately from a report with no payload. |
| Snapshot, update, and removal | Each payload preserves its generation and sequence. An update can replace a pane's session with an absent session. |
| Continuity loss and resynchronization | An explicit loss reaches the receiver, and an accepted sequence is distinguishable from a request for a new snapshot. |
| Existing messages | The legacy handshake and subscription fixtures still decode, and existing Delivery and Receipt fields keep their wire numbers. |

The three new tests initially failed to compile because the wire types were
absent. After regeneration, the protocol suite passed all eight tests,
including the generated-binding check.

These tests exercise Protobuf round trips and generation. Credential and
generation checks, duplicate handling, and projection freshness remain in
[the Worker connection tasks](../../../openspec/changes/archive/2026-12-25-connect-workers-to-server/tasks.md).
End-to-end observation latency is unmeasured until the Worker publishes to a
live server and a client can read the resulting projection.
