# Design

## Context

The Formation domain has an Assignment model and a well-formedness check.
The server starts a listener and the storage package can connect and run
migrations. The existing scaffold has yet to connect those pieces into
a durable Run workflow. Use [ADR 0002](../../../docs/adr/0002-layout-and-boundaries.md)
for dependency boundaries and the [Formation glossary](../../../CONTEXT.md#formation)
for domain vocabulary.

## Goals / Non-Goals

- Keep the Run and Assignment rules independent of transport, storage, and
  Herdr. Provide the same application behavior to every server client.
- Keep the lifecycle testable with a repeatable SQLite fixture, then verify
  the real receipt and reconnect paths with a Member on each of the three
  Nodes in the acceptance Run.
- Defer pane spawning, session recycling, workload placement policy,
  external plugin loading, and repository Integration. The
  [manual Integration change](../record-manual-integration/design.md)
  owns Candidate and review evidence and preserves repository refs when
  recording that evidence.

## Decisions

### Server entry points and domain rules

The CLI and Worker use the shared client and protocol packages. Route
validated server calls through the application use cases. These use cases
check the caller's Role and the target Member's Run, apply the domain rules,
and call the storage adapter. Use the published
[CLI conventions](../../../docs/conventions/cli.md) for the command surface
and the [protocol and authentication contract](../../../docs/adr/0003-protocol-transport-and-auth.md)
for enrollment, handshake, and request transport. Check effective session
and pane identity against recorded observations.

The coordinator assigns and closes work. The assigned Member acknowledges
and reports work. A report records evidence for the coordinator's decision.
It does not close the Assignment. Use separate Events for statements about
a Delivery and statements about Assignment state.

### One transaction for state and evidence

Reuse the backend-neutral storage interface. The server serializes writes
for an Assignment and resolves repeated commands by their client-chosen
command IDs. Commit the outcome, new Events, and resulting projections
together. This also protects the boundary between a completed write and a
lost response. Clients do not supply a ledger revision.

Use the common envelope and lifecycle facts in
[ADR 0004](../../../docs/adr/0004-delivery-and-state.md#phase-1-ledger-data).
Keep separately retained content and redaction data out of the
replay-critical metadata. The server exposes current state and evidence
ordered by the ledger's global sequence. Exercise a rebuild after content
expiry to prove that historical metadata still supports the current state.

### Delivery and reconnect

The server records dispatch before offering the Message on the Worker's
outbound stream. Keep the same Delivery identity through dispatch, pane
handoff, and agent-side confirmation. Workers report pane operations and
receipts through the transport in ADR 0003. The bundled Herdr integration
attaches to existing sessions; the agent-side receipt establishes agent
acceptance. A successful pane handoff and a screen observation have weaker
meanings and remain independently inspectable.

On reconnect, reconcile outstanding Deliveries and any unreported Receipts
using their original identities. Complete handoff once when correlated
evidence proves that no input was submitted. A missing pane Receipt does
not establish non-submission on any route. Reconcile confirmed input
without submitting again. If input may have occurred and evidence is
inconclusive, keep the outcome visibly unconfirmed and submit no further
input. Test interrupted dispatch, handoff before Receipt ingestion, and
recording before the report response separately.

### Acceptance at two levels

Test domain rules, transactional writes, projections, retries, and restart
boundaries with a deterministic fixture. Separately exercise real Worker and
Herdr connections, agent hooks, and independent clients on the specified
tailnet. Use the Passing evidence table in
[ADR 0007](../../../docs/adr/0007-phase-1-scope-and-central-server.md#phase-1-acceptance).
The three-Node test uses the normal install, setup, and enrollment flow.
In each restart trial, verify that the coordinator can still retrieve
the original Delivery identity and recorded evidence. Complete handoff
once when prior evidence proves no input occurred. Reconcile a confirmed
handoff without resubmitting. If input may have occurred and evidence
is inconclusive, keep the outcome visibly unconfirmed without
submitting more input.

## Risks / Trade-offs

- **Interrupted handoff has an ambiguous outcome.** Require correlated
  evidence before redelivery. Exercise the case where the Worker restarts
  after the pane accepted input but before the server received its Receipt.
- **Projection and ledger drift.** Test rollback of a failed transaction and
  equality between a rebuilt projection and the current projection.
- **Transport fixtures can miss real provider differences.** Verify receipt
  provenance through the bundled integration with real agent sessions in the
  three-Node Run.

## Migration Plan

Add lifecycle storage using the versioned adapter migrations described in
[ADR 0005](../../../docs/adr/0005-storage-and-speed.md#migrations-and-version-compatibility).
Verify a fresh SQLite deployment and upgrade from the existing initial
schema. Keep recorded ledger data readable across supported versions so
server and Worker replacement can proceed without draining the Run.

## Open Questions

- Which provider-specific hook payloads can carry the existing Delivery
  identity directly, and which need an integration-side correlation?
- Which subcommand grouping fits acknowledgment and closure within the
  command surface defined by the CLI conventions?
