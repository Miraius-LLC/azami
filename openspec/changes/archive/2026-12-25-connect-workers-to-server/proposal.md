# Proposal

## Why

A central Run needs current observations and delivery evidence from the Nodes
where agents run. A paired Worker supplies those facts and reads revision-pinned
repository inputs while the server keeps the Run durable across reconnection.

## What Changes

- Enroll a Worker for one Node and server origin. Negotiate the protocol before
  opening an outbound delivery stream. Reconcile interrupted deliveries on
  reconnect without repeating possible input. Record connection loss, sampled
  reconnect attempts, and recovery in local Worker diagnostics.
- Report pane and session observations from the Worker. Expose the same
  revisioned view to client pickers and to server seating validation.
- Route authorized, immutable repository reads to a Worker and record the
  resulting provenance, including the resolved commit and blob digest.
- Use the public Worker host contract from `extend-plugin-host-services`
  for observation subscriptions, conditional sends, and resolved settings.
- Set provisional latency budgets and specify restart and rolling replacement
  tests. Issue short-lived Member tokens only for verified session bindings.

## Capabilities

### New Capabilities

- `worker-connection`: Pair and reconnect Workers, exchange deliveries and
  observations, and read repository inputs with attributed evidence.

### Modified Capabilities

None.

## Impact

The Worker, server, generated protocol bindings, and shared client gain
connection and observation operations. The server owns observation projections
and repository evidence. The Worker uses the public plugin contract and shared
configuration. The picker and Run lifecycle consume the server's projection.
