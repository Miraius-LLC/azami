# Record manual integration

## Why

A Member can land a Candidate in Git while a Run is active or a server is
restarting. The Run needs a durable record of what Formation authorized,
what Git verifies, and why the Assignment closes.

## What Changes

- Retain fixed Candidate and review evidence for authorized reads while
  leaving repository refs unchanged.
- Authorize a fixed Candidate and target ref under the repository policy
  that applies at its integration base. Return clear failures to the
  Member, hold inconclusive evidence, and send policy exceptions to the
  coordinator.
- Hand authorized Candidates to the Member seated in the Shipper Role
  for manual integration. Support fast-forward and merge commits that
  preserve the Candidate head.
- Use the Worker repository-read contract for pinned policy and attributed
  Git ancestry evidence. The server records the verified Integration
  outcome. Formation records `assignment_closed_after_landing` with its
  causal link and the same verifier actor.
- Record withdrawals separately. A withdrawn authorization satisfies the
  Run's Integration prerequisite once outstanding work is resolved.
- Activate new Ledger event kinds at schema version 1 under the rolling
  compatibility rules.

## Capabilities

### New Capabilities

- `manual-integration` covers repository policy evaluation, the authorized
  handoff, verification of Git outcomes, and their Ledger records.

### Modified Capabilities

## Impact

The server orchestrates policy evaluation, handoff, and outcome recording
across the existing Formation, configuration, Worker, delivery, and storage
boundaries. The Worker reads the repository. The Shipper Member performs
the Git operation. Automated merge and push, squash and rebase verification,
and an independent Integration domain are deferred.

This change follows the shared configuration, Worker connection, Run
lifecycle, Formation CLI, and message delivery contracts. The Run
lifecycle owns its actors and Run end command. The optional Shipper Role
depends on [repository shipping policy task 1.2](../2026-12-15-configure-repository-shipping-policy/tasks.md#1-wire-formation-policy-inputs).
This change owns verification, Integration outcomes, and the
Integration-specific precondition at Run end.
