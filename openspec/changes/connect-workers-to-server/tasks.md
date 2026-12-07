# Tasks

## 1. Align the foundation contracts

- [ ] 1.1 Resolve enrollment and command authorization, including the short-lived Member token questions, before implementing those privileges.
- [ ] 1.2 Specify and land `extend-plugin-host-services`. Exercise observation snapshots and continuity, conditional send outcomes, resolved non-secret settings, and compatibility with the prior public crate.
- [ ] 1.3 Register the proposed Worker liveness, reconnect and repository-read keys through `add-shared-config`. Reuse shared client and delivery settings.
- [ ] 1.4 Align the picker and Run lifecycle deltas with server-projected observations and per-binding seating preconditions.

## 2. Connect and project

- [ ] 2.1 Implement Worker enrollment and the shared-client handshake, resource report, outbound stream, fencing, heartbeats and bounded reconnect.
- [ ] 2.2 Implement structured observation snapshots and ordered updates through the Worker provider, and serve the revisioned projection to clients.
- [ ] 2.3 Check snapshot continuity, wrong Node attribution, duplicate updates, stale seating, and replacement after observation.
- [ ] 2.4 Implement authorized immutable repository reads, correlated evidence and content provenance. Cover traversal, oversized responses, missing history, digest mismatch and conflicting retries.

## 3. Verify recovery and latency

- [ ] 3.1 Exercise disconnect, server restart, Worker restart and compatible replacement in deterministic tests. Assert durable identity and deduplicated receipt handling.
- [ ] 3.2 Run the single-host acceptance flow with real sessions. Include a successful Delivery with one submission, a refused stale target, and an ambiguous handoff reconciled without input.
- [ ] 3.3 Measure the design budgets with pinned fixtures. Report route and stage timings, retries, failures, missing receipts and repeatability in `docs/experiments/`.
- [ ] 3.4 Run workspace checks, strict OpenSpec validation and the release-time plugin compatibility check when a prior release baseline exists.
