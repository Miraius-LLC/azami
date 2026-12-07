# 0008 — Separate Formation from integration

## Context

Formation coordinates work among Members and keeps track of their results.
Integrating a change has different concerns. Checks can take time, the
target branch can advance, and an integration attempt can stop after it
has had an effect. Routine checks, waiting, and recovery should proceed
without taking the coordinator away from people and active work.

## Decision

### Domain boundaries

Formation owns Roles, Members, Runs, Assignments, reports, and the acceptance
or rejection of a Candidate. The coordinator talks with people, directs
implementation, monitors progress, and manages Members.

Integration owns the Candidate revisions and target it receives, its
attempts, check results, verification that changes have landed, and its
queue and stop states. A future implementation belongs in a separate
domain such as `domain/integration`. Integration can decide what to do
from the authorized change and repository policy. Formation keeps the
work and its rationale. It uses the integration outcome to track the
Assignment.

### Handoff

Formation publishes an Event authorizing integration of a fixed
Candidate in a specified repository and target ref. The Event identifies
the Candidate, its fixed revisions, and the authorization so that attempts
can be correlated with the same decision.

Integration publishes an Event when the authorized Candidate lands or
reaches a stop that needs intervention. A landed outcome carries the
verified target revision. A stopped outcome carries a reason code.
Formation consumes these outcomes without
tracking the mechanics of individual attempts. Integration needs the
authorization and outcome correlation, while the identity of the Member
who produced the work and the rationale for the Assignment stay in Formation.

### Candidate admission and roles

azami evaluates the repository policy in `azami.toml` for required checks,
CI, and independent review. This policy also defines check selection and
supersedes the separate verification file in the original ADR 0007 design.
Formation accepts the Candidate automatically when the available evidence
satisfies that policy. A clear policy failure
keeps the Candidate from integration. Send the coordinator only exceptions
that the policy cannot resolve. An unknown result leaves the Candidate
pending, with a request for a decision only when intervention is needed.

The integration role is a Formation Role. An agent or an automated service
can occupy it as a Member. In v0.0.2, a Member in this Role performs the
integration. azami records the Candidate, check results, and Git
confirmation that it is integrated in the Ledger. A separate integration
domain and automated merge and push operations are deferred.

### Integration principles

- Keep integration progress separate from Formation state. Recover from a
  transient observation failure under the same authorization while the
  Candidate, target, and authorization remain valid and unchanged.
  If an external effect is uncertain, observe the target before another
  attempt.
- Represent ordinary queue waiting separately from a stop that needs
  intervention. Notify only for stops that need attention. Limit a stop
  to the affected target and candidates whose dependencies require it.
- Obtain check, already-integrated, and landing evidence through azami.
  Use Git to verify whether the Candidate is already present and which
  revision landed. Record observed facts in the Ledger.
- Keep the reviewed `base..head` range distinct from the revision prepared
  for integration. When the branch advances through unrelated work,
  verify that the reviewed change is preserved and run checks required
  for the prepared revision. Keep the same submission when that
  verification succeeds.
- Process one Candidate at a time for each integration attempt. Consider
  batching after the single-Candidate path and its recovery are reliable.

See [Nodes and checks](../architecture/nodes-and-checks.md#merge-queue) for
check selection, queue behavior, and Git verification of already integrated
changes.

## Alternatives

- **Keep integration inside Formation.** A single workflow would expose a
  common status view, but Assignment progress would then depend on details
  such as ref movement, retries, and CI. Exchange outcome Events to retain
  the common view while each domain owns its lifecycle.
- **Require a coordinator acknowledgment for every Candidate.** A manual
  acknowledgment gives the coordinator a chance to intervene on every
  result, but it duplicates repository policy and queues routine work
  behind the coordinator. Reserve the coordinator's attention for
  exceptions the policy cannot resolve.
