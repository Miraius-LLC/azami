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

A private network is a first-class deployment path. The Phase 1 plan
uses a Tailscale network and a TLS certificate for the server's MagicDNS
name in the three-Node acceptance Run. The design calls for revocable
pairing with scoped credentials. See
[ADR 0003](0003-protocol-transport-and-auth.md#authentication-and-remote-access)
for current Worker enrollment, transport requirements, and the planned
Client pairing and listen-address selection.

Worker handshakes support the planned shared Node pool. See
[Nodes and checks](../architecture/nodes-and-checks.md) for current resource
reports and the design for reservations, placement, and queuing.

### Phase 1 scope

Phase 1 supports Claude Code and Codex. Use the bundled Herdr integration
to attach Members to existing agent sessions in Herdr panes. Add pane
spawning after attachment works. Spawning is a prerequisite for recycling
sessions through Azami. [ADR 0006](0006-plugins.md) defines the bundled
plugin contract.

The Phase 1 shipping design records Candidate revisions and review evidence
while merging and pushing remain manual. See [ADR 0008](0008-separate-formation-from-integration.md)
for implementation status and [Phase 4](../architecture/nodes-and-checks.md#merge-queue)
for the planned merge queue.

### Check selection and plugin workloads

Repository policy governs the planned check selection. See
[Nodes and checks](../architecture/nodes-and-checks.md#how-checks-are-selected-and-run)
for selectors, the full-suite fallback, and evidence recording. See
[ADR 0008](0008-separate-formation-from-integration.md) for the role of
that policy in Candidate acceptance.

Plugins define other compute workloads, such as running matches or
training models. Azami provides resource reservations, leases, and process
placement. The plugin owns the job's meaning and results.
[Nodes and checks](../architecture/nodes-and-checks.md) describes the
resource boundary, and [ADR 0006](0006-plugins.md) defines the extension
mechanisms.

### Phase 1 acceptance

These are criteria for the broader Phase 1 milestone. The
[v0.0.2 roadmap](../roadmap/v0-0-2.md#acceptance-and-latency) owns the
single-host and second-machine release checks. Use one deployment with
a SQLite Ledger and one Run across three Nodes on the same tailnet for
this milestone.

| Check | Passing evidence |
| --- | --- |
| Start the Run | Azami validates a TOML Formation and records one Run for it. |
| Connect the Nodes | One x86-64 Linux Node and two Arm64 macOS Nodes register with the same server. The ledger contains a resource report for each Worker handshake. |
| Seat the coordinator and Members | In the same Run, attach to existing agent sessions in Herdr panes and seat at least one Member on each of the three Nodes. The seating records show a Member in the coordinator Role and Members using both Claude Code and Codex. |
| Deliver work and report back | Deliver an Assignment across Nodes and verify both Claude Code and Codex native routes. For each route, the ledger records dispatch and matching agent-hook evidence of turn start. Record a pane-handoff Receipt when Worker evidence establishes it. A Member's report reaches the coordinator and is recorded against the Assignment. |
| Observe from a second client | An independently connected client sees the same Run, Member placements, Assignment state, Receipts, and report. |
| Recover from either restart | Restart the server and a Worker in separate trials while work is in flight. The Run continues after reconnect, and each Assignment, Delivery, and report retains its identity and recorded evidence. Complete handoff once when prior evidence proves no input occurred. Reconcile a confirmed handoff without resubmitting. If input may have occurred and evidence is inconclusive, keep the outcome visibly unconfirmed and submit no additional input. |
| Record shipping evidence | A Candidate and its review evidence can be retrieved from the Ledger. Recording them leaves the repository refs at their previous commits. This criterion belongs to the planned [manual Integration work](../../openspec/changes/record-manual-integration/tasks.md). |

#### Public release audit

Azami becomes public with v0.0.2. The full Phase 1 acceptance Run remains a
separate milestone. Its open checks are listed in the
[Phase 1 tasks](../../openspec/changes/establish-formation-run-lifecycle/tasks.md#5-phase-1-acceptance)
and tracked as follow-up work in the [v0.0.3 roadmap](../roadmap/v0-0-3.md).
See the [v0.0.2 known limitations](../release/v0-0-2.md#known-limitations)
for the checks still pending at release.

When changing documentation, release assets, or the release process,
repeat the applicable checks.

- Confirm that distributed assets can be shared and that any required
  third-party notices are included.
- Check that the documentation and its links are current. Follow the setup
  instructions and rehearse the release from a fresh checkout.
- Run workspace checks on Linux and macOS and verify dependency licenses and
  advisories with `cargo-deny`.

## Alternatives

- **Keep work local to each computer.** Each computer can operate
  independently. Coordinating across computers would require reconciling
  separate histories and work decisions.
- **Run all agents on the server.** This simplifies placement. It also makes
  one computer supply all compute and leaves remote interactive sessions
  outside the shared Run.
- **Classify changes in Azami.** Common rules could simplify initial setup.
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
