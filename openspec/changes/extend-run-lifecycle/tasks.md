## Prerequisite

- [ ] Apply the main spec updates from `formation-toml`, then `add-shared-config`, and from `establish-formation-run-lifecycle` before archiving this change. Preserve the host validation of `[workflow]` alongside the optional shipper Role.

## 1. Shared application and seating

- [x] 1.1 Create `packages/application` in v0.0.2 for the shared lifecycle operations used by server entry points serving CLI and picker clients.
- [x] 1.2 Implement atomic initial seating and apply-plan commands with authenticated Operator and Member identities, per-seat observation checks, explicit transfers and reseats, and scoped seating-plan revisions. Exercise the Member identity boundary with test inputs.
- [x] 1.2.1 Exercise seating with issued Member tokens, verified bindings, and repository authorization in a server integration test.
- [x] 1.3 Add codecs starting at schema version 1 per new Event kind. Record Run start and end provenance and the resolved communication tag. Record the tagged actor for each new seat, including initial seating, and replay historical seating without rewriting it. Implement automatic registry activation and admission checks while retaining existing v1 fixtures.
- [x] 1.4 Exercise replay, command retries, plan failures, swaps, and final seating invariants. Make start, apply-plan, and session observation available in the application independently of Delivery results and candidate Events.
- [ ] 1.4.1 Connect initial seating, apply-plan, and session observation to picker clients once the shared application authorization policy is available.

## 2. Candidate and Run completion

- [ ] 2.1 Implement repository-owned review rules, pass and fail outcomes, inconclusive holds, and coordinator exceptions. Require coordinator acceptance for eligible Candidates. Record target refs and attributed decisions.
- [ ] 2.2 Validate the optional root shipper Role. Cover coordinator fallback and pending handoff for a vacant declared Role. Verify landing and stop facts, record withdrawal, and test that stop and withdrawal permit a revised candidate with fresh acceptance. Test that replay requires matching landed causation and verifier provenance for code closure.
- [x] 2.3 Add ledger commands to record tagged Run termination and to write Assignments and reports against an expected Member seat binding. Check the binding and open Assignments in the write transaction.
- [x] 2.3.1 Connect the Assignment, Report, and Run termination ledger commands to the shared authorization policy in the application layer.
- [x] 2.3.2 Fence old Deliveries with a one-time input admission and verify terminal and unresolved-input cases.
- [ ] 2.3.2a Serialize Run termination with Integration admission when verified Integrations are available.
- [x] 2.3.3 Store bounded report bodies separately from replay facts. Gate the versioned Event payload on reader capability, preserve metadata-only reports, and expose available content to authorized Assignment report readers.
- [ ] 2.4 Publish the revised closure contract in the architecture guide, including the fast-forward or merge-commit repository requirement and the separate cleanup rule.

## 3. Failure handling and verification

- [x] 3.1 Expose stable typed failures with actionable commands in CLI terminal and JSON output. Update the shared CLI failure classification.
- [x] 3.2 Verify configuration and adapter boundaries with provider-neutral session fixtures.
- [x] 3.2.1 Expose Operator input abandonment with a required reason, show the server deadline on an early rejection, and mark Receipts recorded after Run end in CLI status.
- [ ] 3.3 Measure command, write-lock, Git verification, and replay latency on a controlled host against the provisional budgets. Publish the record and fixtures in `docs/experiments/formation/`.
- [x] 3.4 Run the [SQLite replay fixture](../../../docs/experiments/formation/run-lifecycle-replay.md) for the ledger and application portion of single-host acceptance. Reopen the ledger after losing an Assignment reply and verify that command retries preserve the recorded result without appending another Event.
- [ ] 3.4.1 Use the [shared single-host acceptance](../../../docs/roadmap/v0-0-2.md#v002-live-session-checks) for live evidence of interrupted Delivery, Receipt reconciliation, deferral, and Integration after the relevant server paths are available.

## Deferred after v0.0.2

- [ ] 1.1a (MCP) Serve the MCP lifecycle entry points through the shared application operations.
- [ ] 2.1a (Automatic acceptance) Apply `shipping.automatic` with deployment and local lock scope.
- [ ] 2.3.2b (Post-release compatibility) Preserve Worker heartbeats during Delivery deferral when the peer lacks input admission.
- [ ] 2.3.2c (Post-release observability) Let shared client callers recover the unresolved Delivery ID from a typed closure rejection.
- [ ] 2.3.2d (Post-release Worker shutdown) Finish reading already accepted local hook connections before disconnecting.
- [ ] 2.3.2e (Post-release concurrency) Isolate Worker heartbeat processing from other Nodes waiting for the Delivery writer.
- [ ] 2.3.2f (Post-release reader registry) Keep reader codec gating conservative when the database wall clock jumps forward.
- [ ] 2.3.2g (Post-release receipt recovery) Retain accepted hook Receipts through subscription disconnects and resume pending submissions with their original command IDs after reconnecting.
- [ ] 2.3.2h (Post-release reader compatibility) Hold terminal Run Receipts while the reader registry blocks the event version, and continue heartbeats and unrelated Receipt processing.
