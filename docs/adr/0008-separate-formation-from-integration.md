# 0008 — Separate Formation from integration

[ADR 0014](0014-keep-checks-and-shipping-outside-core.md) supersedes the
Candidate acceptance, check policy, and Integration workflow below.

## Context

Formation coordinates work among Members and keeps track of their results.
Integrating a change has different concerns. Checks can take time, the
target branch can advance, and an integration attempt can stop after it
has had an effect. Routine checks, waiting, and recovery should proceed
without taking the coordinator away from people and active work.

## Decision

The division between Formation and Integration is the architectural
decision. The original release design below assigned Candidate acceptance
and manual Integration evidence to v0.0.2. Those operations remain
planned as of v0.0.2. See the [release roadmap](../roadmap/v0-0-2.md)
and the [manual Integration tasks](../../openspec/changes/archive/2026-12-15-record-manual-integration/tasks.md)
for implementation scope.

### Domain boundaries

Formation owns Roles, Members, Teams, Tasks, reports, and the acceptance
or rejection of a Candidate. The coordinator talks with people, directs
implementation, monitors progress, and manages Members.

Integration owns the Candidate revisions and target it receives, its
attempts, check results, verification that changes have landed, and its
queue and stop states. A future implementation belongs in a separate
domain such as `domain/integration`. Integration can decide what to do
from the authorized change and repository policy. Formation keeps the
work and its rationale. It uses the integration outcome to track the
Task.

### Handoff

The handoff keeps three kinds of Ledger records distinct.

| Record | Event and responsibility |
| --- | --- |
| Candidate acceptance | Formation publishes `candidate_accepted` to authorize Integration. It identifies the Candidate, its fixed revisions, the repository, the target ref, and the authorization. |
| Integration outcome | The integration side records `integration_landed` with the verified target revision or `integration_stopped` with a reason code when intervention is needed. In the first manual workflow the server records the outcome from its verification. |
| Task closure | Formation records the `assignment_closed` fact for a verified landing. The Ledger kind is `assignment_closed_after_landing`, whose `causation_id` references the `integration_landed` Event. The existing `assignment_closed` Ledger kind retains its Member-attributed v1 payload. |

The stored `assignment_closed` and `assignment_closed_after_landing` names
refer to Task closure and retain their existing Event contracts.

Formation tracks the Task from the outcome. Integration uses the
authorized change and target to track its attempts. Formation retains
the identity of the Member and the rationale for the Task.

### Candidate acceptance and roles

Azami evaluates the
[repository policy](../configuration.md#repository-policy) for required
checks, CI, and independent review. This policy also defines check
selection and supersedes the separate verification file in the original
ADR 0007 design.
Formation applies the policy as follows.

- In the planned manual workflow, the coordinator decides whether to
  accept each eligible Candidate. A subsequent automatic workflow can
  record `candidate_accepted` when the evidence satisfies policy and
  `shipping.automatic` is on, and hand the Candidate to the Shipper Member.
- Reject automatically and return the result to the Member when the
  evidence establishes a policy failure.
- Keep the Candidate pending while evidence is unavailable or
  inconclusive.

Route policy exceptions to the coordinator when the policy cannot resolve
them. The repository's rules for change types determine whether independent
review is required. Those rules apply to both automatic and coordinator
acceptance.

When automatic acceptance becomes available after v0.0.2, the server
deployment can lock `shipping.automatic` to govern it. Local configuration
locks apply only to the user's own CLI or picker actions.

The Shipper Role is a Formation Role. An agent or an automated service
can occupy it as a Member. In the planned manual workflow, a Shipper
Member performs Integration. Azami records the Candidate, check results,
and verified landing in the Ledger. The separate Integration domain
is deferred. The manual workflow requires fast-forward merges or merge
commits so the Candidate head remains in the target's history.
Squash and rebase integration are deferred to a later version of the
integration domain. Automated merge and push operations are also deferred
and will have a separate configuration key.

### Integration principles

- Keep integration progress separate from Formation state. Recover from a
  transient observation failure under the same authorization while the
  Candidate, target, and authorization remain valid and unchanged.
  If an external effect is uncertain, observe the target before another
  attempt.
- Represent ordinary queue waiting separately from a stop that needs
  intervention. Notify only for stops that need attention. Limit a stop
  to the affected target and candidates whose dependencies require it.
- Obtain check, already-integrated, and landing evidence through Azami.
  Use Git ancestry to verify whether the Candidate head is already in the
  target's history. Record the verified target revision in the Ledger.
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
  common status view, but Task progress would then depend on details
  such as ref movement, retries, and CI. Exchange outcome Events to retain
  the common view while each domain owns its lifecycle.
- **Require a coordinator acknowledgment for every Candidate.** A manual
  acknowledgment gives the coordinator a chance to intervene on every
  result, but it duplicates repository policy and queues routine work
  behind the coordinator. Automatic acceptance delegates routine decisions
  to the policy, with coordinator decisions for exceptions. Deployments
  can opt into per-Candidate acceptance by disabling `shipping.automatic`
  once automatic acceptance is available. The manual design uses
  per-Candidate coordinator acceptance.
