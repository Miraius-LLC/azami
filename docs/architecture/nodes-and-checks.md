# Nodes and checks

## Worker reports

A Node is a computer running an Azami Worker. Its handshake reports the
operating system, architecture, and logical CPU count when available.
The Server keeps the latest report in the Worker connection registry.
The bundled Worker does not report memory or storage capacity, and the
handshake does not write a resource-history Event.

## How checks are selected and run

[ADR 0014](../adr/0014-keep-checks-and-shipping-outside-core.md) assigns
check selection, capacity, scheduling, and CI to repository tooling.
Members can report what they ran and the results in a Task.

<a id="close-an-already-integrated-assignment"></a>

## Merge queue

Repositories own Git integration, cleanup, and shipping. A coordinator
can close a Task when its work is settled. See
[ADR 0008](../adr/0008-separate-formation-from-integration.md) for the
historical design and [Development](../development.md) for this
repository's current check entry points.
