# Proposal

## Why

Before assigning a Task, a coordinator can find a Member's Node ID in
`azami team show`. The ID identifies a Worker registration, and a coordinator
who has several machines still needs to know which registration belongs to
which machine. A display name beside the ID makes that choice easier.

## What Changes

- Let the person running an enrolled Worker configure one optional display
  name. An existing Worker can publish it when it reconnects with its
  current credential, preserving its registration and seats. A display-name
  problem leaves normal Worker startup and connection available.
- Show the name beside the Node ID in authorized Team and Member seat detail.
  Add an optional `seat.node_display_name` to JSON and keep `seat.node_id`.
  Multiple Nodes may use the same name. If the lookup cannot finish within
  the status call's budget for names, return the authorized seat with its ID.
- Keep `--machine` ID-based. Defer automatic hostname discovery, name
  allocation, and rename commands. Capacity, load, and scheduling stay
  outside this change.

## Capabilities

### New Capabilities

- `worker-display-name`: Publish an enrolled Worker's optional display name
  and show it on authorized Member seats.

### Modified Capabilities

None.

## Impact

Worker startup configuration, the existing Worker handshake and Member status
response, Worker registration storage on SQLite and PostgreSQL, CLI rendering,
and English and Japanese help and documentation. Existing enrollment and
authorization paths supply the identity and visibility.
