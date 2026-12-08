# 0007 — Phase 1 scope and central server

## Context

A team can work across several computers and still need one view of who is
working on what, which Messages arrived, and which results are ready for
review. A tool confined to one computer can organize its own sessions. A
shared Run across computers needs a common place to record and coordinate
work.

## Decision

### One server and a pool of Nodes

One central server per deployment owns the ledger and makes Assignment,
delivery, and wake decisions. Each Node runs a Worker that connects to the
server, observes local agent sessions, and reports what happened. Clients
see the same work through the server. The shared ledger gives a Run one
history across Nodes and through process restarts.
[ADR 0003](0003-protocol-transport-and-auth.md) defines the connection and
authentication protocol. [ADR 0004](0004-delivery-and-state.md) defines
delivery, liveness, and the ledger. [ADR 0005](0005-storage-and-speed.md)
defines the storage boundary.

A private network is a first-class deployment path. Phase 1 uses a Tailscale
network for the three-Node acceptance run. The server uses TLS with a
Tailscale certificate for its MagicDNS name. Clients and Workers enroll
through revocable pairing links with scoped credentials. The TLS and
authentication requirements also apply on a tailnet.
[ADR 0003](0003-protocol-transport-and-auth.md#authentication-and-remote-access)
describes listen-address selection, enrollment, and certificates.

Workers report capabilities and available resources during the handshake.
These reports let the server treat the Nodes as one resource pool. Over
time, the same deployment can use several computers as a compute cluster
for agent placement, builds, and tests. The server reserves capacity and
applies per-Node concurrency limits when placing heavy work.
[Nodes and checks](../architecture/nodes-and-checks.md) describes resource
reports, reservations, and queuing.

### Phase 1 scope

Phase 1 supports Claude Code and Codex. Use the bundled Herdr integration
to attach Members to existing agent sessions in Herdr panes. Add pane
spawning after attachment works. Spawning is a prerequisite for recycling
sessions through azami. [ADR 0006](0006-plugins.md) defines the bundled
plugin contract.

The shipping workflow records the candidate commit and review evidence.
Merging and pushing remain manual in Phase 1. The merge queue belongs to
[Phase 4](../architecture/nodes-and-checks.md#merge-queue).

### Check selection and plugin workloads

Each repository defines check selection in the checks section of the
[repository policy](../configuration.md#repository-policy), as described in
[ADR 0008](0008-separate-formation-from-integration.md). The policy can
select a repository tool that takes a fixed `base..head` range or map
changed paths to commands. If check selection is unconfigured or
a change falls outside the classification, run the repository's full check
suite and continue verification. The ledger records which checks ran and why.
[Nodes and checks](../architecture/nodes-and-checks.md#how-checks-are-selected-and-run)
describes selection, execution, and retry behavior.

Plugins define other compute workloads, such as running matches or
training models. azami provides resource reservations, leases, and process
placement. The plugin owns the job's meaning and results.
[Nodes and checks](../architecture/nodes-and-checks.md) describes the
resource boundary, and [ADR 0006](0006-plugins.md) defines the extension
mechanisms.

### Phase 1 acceptance

Use one deployment with a SQLite ledger. Complete the following checks
with one Run across three Nodes on the same tailnet.

| Check | Passing evidence |
| --- | --- |
| Start the Run | azami validates a TOML Formation and records one Run for it. |
| Connect the Nodes | One x86-64 Linux Node and two Arm64 macOS Nodes register with the same server. The ledger contains a resource report for each Worker handshake. |
| Seat the coordinator and Members | In the same Run, attach to existing agent sessions in Herdr panes and seat at least one Member on each of the three Nodes. The seating records show a Member in the coordinator Role and Members using both Claude Code and Codex. |
| Deliver work and report back | Deliver an Assignment across Nodes and verify both Claude Code and Codex native routes. For each route, the ledger records dispatch and matching agent-hook evidence of turn start. Record a pane-handoff Receipt when Worker evidence establishes it. A Member's report reaches the coordinator and is recorded against the Assignment. |
| Observe from a second client | An independently connected client sees the same Run, Member placements, Assignment state, Receipts, and report. |
| Recover from either restart | Restart the server and a Worker in separate trials while work is in flight. The Run continues after reconnect, and each Assignment, Delivery, and report retains its identity and recorded evidence. Complete handoff once when prior evidence proves no input occurred. Reconcile a confirmed handoff without resubmitting. If input may have occurred and evidence is inconclusive, keep the outcome visibly unconfirmed and submit no additional input. |
| Record shipping evidence | A candidate commit and its review evidence can be retrieved from the ledger. Recording them leaves the repository refs at their previous commits. |

#### Public release audit

Before the first public release, pass the run checks above and complete this audit.

- Verify that every author email in the history to be published is suitable for
  public disclosure and that the logo typeface license permits distribution.
- Check that public documentation and its links are current. Rehearse setup and
  release from a fresh checkout.
- Verify workspace checks on Linux and macOS and run dependency license and
  advisory checks with `cargo-deny`.

## Alternatives

- **Keep work local to each computer.** Each computer can operate
  independently. Coordinating across computers would require reconciling
  separate histories and work decisions.
- **Run all agents on the server.** This simplifies placement. It also makes
  one computer supply all compute and leaves remote interactive sessions
  outside the shared Run.
- **Classify changes in azami.** Common rules could simplify initial setup.
  Repositories have different entry points and dependencies, so a shared
  classification would miss distinctions that each repository can express.
- **Automate merging in Phase 1.** This would complete more of the shipping
  workflow earlier. It would also make the first slice depend on merge
  queue behavior while cross-Node delivery and recovery are being verified.

## Open questions

- Which interruption points and receipt observations should the restart
  acceptance trials exercise?
- Which Node capability and capacity signals should drive later placement
  and rescheduling?
- How should bundled Herdr spawning expose readiness and cleanup for
  later session recycling?
