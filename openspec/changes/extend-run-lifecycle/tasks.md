## Prerequisite

- [ ] Sync or archive `establish-formation-run-lifecycle` into the main
  Formation lifecycle spec before archiving this change. The modified
  closure requirement updates that published baseline.

## 1. Domain and Ledger

- [ ] 1.1 Model authorized vacancy, atomic succession with explicit Assignment handovers, and terminal Runs, including atomic initial seating, confirmed plans, and same-Run reseats.
- [ ] 1.2 Add frozen v2 Event payloads and an explicit compatibility-floor migration, preserving v1 fixtures.
- [ ] 1.3 Extend command validation, transactional persistence, and replay through the original outcome range.
- [ ] 1.4 Test mixed histories, failure rollback, stale intent, and retries after restart and Run completion. Cover stale revisions and invalid later entries, reseating swaps, and final seating invariants.

## 2. Command surfaces

- [ ] 2.1 Implement the server operations, fence old deliveries, and serialize closure with integration admission.
- [ ] 2.2 Expose stable typed failures in CLI terminal and JSON output with concrete next commands.
- [ ] 2.3 Verify end-to-end transfer and closure, including open work, external integration disposition, and revoked Member authority.

- [ ] 2.4 Verify configuration and adapter boundaries with provider-neutral session fixtures.
- [ ] 2.5 Measure command, write-lock, and replay latency across seating plan sizes under the experiment contract and publish the record.

- [ ] 2.6 Verify repository-policy decisions and exception actors, ancestry-gated code closure, and coordinator acceptance for work without code.
- [ ] 2.7 Run the one-host restart acceptance using actual panes and record the exact-once evidence. Track the formal three-Node run separately for a later release.

- [ ] 2.8 Publish the revised Assignment closure contract in the architecture guide, distinguishing Git ancestry for closure from evidence used by cleanup.
- [ ] 2.9 Update the shared CLI failure classification with lifecycle conflict and authorization exit statuses.
