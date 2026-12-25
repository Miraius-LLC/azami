# Worker connection wire compatibility

The first Worker connection slice adds enrollment, Worker handshake metadata,
a connection generation, and heartbeat messages to the existing Connect
protocol. The normal client handshake and Delivery stream keep their
published RPC and field numbers. Negotiated peers can opt in through
`auth.enrollment` and `worker.connection-generation`.

## Verification

Run the protocol suite with its checked-in Protobuf fixture and pinned code
generator.

```sh
cargo test --locked -p azami-protocol
```

| Check | Expected outcome |
| --- | --- |
| Scoped enrollment | A Worker scope and the server-assigned Node ID survive a Protobuf round trip. Credentials travel in sensitive transport headers and are outside this fixture. |
| Compatibility | A handshake encoded before the Worker extension still decodes. The legacy empty subscription leaves the generation absent. |
| Restart boundary | Handshake responses on either side of a simulated restart retain the Node ID and use different connection generations. Reconnection carries the new generation into the subscription and heartbeat. Reconciliation retains the Delivery ID. Receipt replay retains the same command ID and evidence while updating its transport generation. |
| Generated bindings | Regeneration with the bundled compiler reproduces the checked-in files. |

The new test target failed to compile on the baseline because the requested
wire messages and fields did not exist. After regenerating, the protocol
suite passed five tests, including the three new compatibility tests and
the checked-in generation check. No wall-clock threshold was applied.

The restart fixture verifies what the wire can represent. It models separate
handshakes and serialized requests, without a running Worker or a server
process. Connection fencing, single-submission behavior, durable Ledger
recovery, and compatible server replacement were outside this wire fixture.
See [the Worker connection tasks](../../../openspec/changes/archive/2026-12-25-connect-workers-to-server/tasks.md)
for runtime test scope and the [Live VM acceptance](../../release/v0-0-2.md#live-vm-acceptance)
for observed reconnections and server replacement. This fixture did not
measure connection or reconnection latency. The design records provisional
p95 budgets separately.
