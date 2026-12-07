# Proposal

## Why

A central Run needs current observations and delivery evidence from the Nodes
where agents run. A paired Worker supplies those facts and reads revision-pinned
repository inputs while the server keeps the Run durable across reconnection.

## What Changes

- Enroll a Worker for one Node and server origin. Negotiate the protocol before
  opening an outbound delivery stream. Reconcile interrupted deliveries on
  reconnect without repeating possible input.
- Report pane and session observations from the Worker. Expose the same
  revisioned view to client pickers and to server seating validation.
- Route authorized, immutable repository reads to a Worker and record the
  resulting provenance, including the resolved commit and blob digest.
- Define the public Worker host contract as a separately reviewed dependency
  for observation subscriptions, conditional sends, and resolved settings.
- Set provisional latency budgets and specify restart and rolling replacement
  tests. Authenticate operator commands separately from short-lived,
  session-bound Member commands and record who acted.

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
