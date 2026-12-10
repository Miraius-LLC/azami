# Design

## Context

Formation owns the work and its authorization. A Member seated in the
Shipper Role operates Git. The server verifies the outcome
using evidence from a paired Worker and records the facts needed by the
Run lifecycle. The Worker connection, shared configuration, Run lifecycle,
Formation CLI, and message delivery contracts supply the existing
authority and delivery mechanisms. This design follows
[ADR 0008](../../../docs/adr/0008-separate-formation-from-integration.md)
for the separation of acceptance, outcomes, and closure.

## Goals / Non-Goals

**Goals**

- Keep Candidate acceptance, Git outcomes, and Assignment closure
  independently attributable and recoverable.
- Continue work during routine waiting and server replacement.
- Keep Git reads and mutable operations in their existing boundaries.

**Non-goals**

- An automated merge or push path, batching, or an independent Integration
  domain.
- Landing verification for squash or rebase workflows.
- A server-side repository checkout or an independent assertion of the
  Worker's Git observation.

## Decisions

### Evaluate policy at the fixed base

Store the reviewer, verdict, and typed evidence references with the
Candidate's fixed repository, base, and head. The coordinator and another
authorized client can retrieve that immutable record without changing
repository refs.

The Candidate retains a fixed repository, base, head, and target ref for
authorization. The server requests the repository policy paths registered by
`add-shared-config` at the fixed integration base. The resolver uses global
defaults when the Worker confirms every registered path is absent. A
conflicting pair or invalid policy stops evaluation. It records the
default source or the policy file's path and digest, the fixed base,
relevant deployment lock provenance, and decision evidence. Local locks
constrain the local CLI or picker. Review requirements come from
repository policy alone.

| Evaluation | Result |
| --- | --- |
| A rule clearly fails | Record `candidate_declined` as an evaluator action and return the failure to the Member. |
| Evidence cannot support a conclusion | Keep the Candidate pending and identify the missing or inconclusive evidence. |
| Applicable rules cannot resolve the case | Refer the exception to the coordinator with the evidence and preserve the repository review gate. |
| Requirements pass | Record explicit coordinator acceptance. Automatic acceptance under `shipping.automatic` is a separate follow-up. |

Use the coordinator Role when the Formation omits `shipper`. If the
declared Shipper Role is vacant, retain the pending authorization and
notify the coordinator. Dispatch to an eligible occupant when one is seated.

After acceptance commits, expose the handoff through authorized `status`
and `inbox` reads. Push it through the existing Delivery contract. A
missing Receipt leaves the result unconfirmed and requires evidence
of non-submission before resending. The CLI retains the authenticated
actor and command identity. A Shipper Member can notify an authorized
Run recipient through `send`. This can prompt Git verification without
extending Assignment reporting authority. The server verifier establishes
the Git outcome.

Check the bound target before a manual integration attempt. When the
target advances through unrelated changes, verify that preparation
preserves the reviewed range and run the checks required for the
prepared revision. Keep the same authorization only while its fixed
Candidate and target remain valid. A revised Candidate needs fresh
policy evaluation and authorization.

### Request narrowly scoped Git evidence

The server uses the Worker repository-read request and response contract.
A policy read binds the request to a registered repository and a pinned
commit. For each policy path, the Worker returns either confirmed absence
at that commit or the resolved commit ID, path, blob identity, bytes, and
digest. An unavailable commit or unreadable object leaves evidence pending.

Define a bounded, authorized target observation for the bound repository
and ref. The Worker resolves the ref from the repository's registered
target source and returns the ref and observed tip commit ID. The server
then requests ancestry using two explicit commit IDs, the fixed Candidate
head and the observed tip. The ancestry response carries both commit IDs
and the attributed result. The server correlates the two responses before
recording landing.

Verify request correlation, Worker pairing and repository scope, ref and
commit identity, and the content digest for any returned bytes. Retain
the evidence reference and origin with the event. Bound the request
using the repository-read settings in shared configuration. A response
from an unregistered checkout, incomplete history, or a stale
observation leaves verification pending. This trust boundary authenticates
the Worker and its response. Independent verification of the Worker's
repository assertion belongs to a later integration capability.

### Record correlated facts

Use the Event envelope's tagged actor for all new Candidate and
Integration Events. Use `{"kind":"policy_evaluator"}` for automated
Candidate decisions, `{"kind":"integration_verifier"}` for verified
outcomes and their code closure, and the existing `member` variant
with the authenticated Member, Role, and session IDs for coordinator
decisions.

| Event | Writer and minimum evidence |
| --- | --- |
| `candidate_accepted` | Formation records the evaluator or coordinator, fixed Candidate and target, policy revision, and decision evidence. Its event ID is the authorization reference. |
| `integration_landed` | The server verifier records the Candidate, target ref, observed tip, attributed Git ancestry evidence, and authorization reference when present. |
| `integration_stopped` | The server verifier records the Candidate, ref, authorization, and verified reason requiring intervention. |
| `assignment_closed_after_landing` | Formation records the closure fact with the same integration verifier actor and points `causation_id` to the matching `integration_landed`. The existing `assignment_closed` kind retains its Member-attributed payload for non-code closure. |
| `integration_withdrawn` | Formation records the coordinator, the outstanding authorization, and its withdrawal. |

Apply the existing ledger command consistency rules. Before committing a
new disposition, check the current authorization and relevant Candidate
state. Assignment closure may commit in the same ordered transaction as
landing while preserving distinct events and causation. The server
records valid evidence of an already integrated Candidate without
creating historical authorization. For this case, replay restores closure
from `integration_landed` and the `assignment_closed_after_landing` that
references it. A terminal stop leaves the Assignment open and returns it to
the assigned Member for a revised Candidate.
A timeout after a side effect keeps work pending reconciliation.

### Preserve recovery and availability

After resumption, reconstruct pending handoffs and authorized work
from persisted history. Before retrying a potentially effective
operation, resolve the same target again and reconcile the outcome.
Withdrawal prevents new actions under the withdrawn authorization.
Work already in flight is reconciled before ending the Run. Check
terminal Integration disposition under the same serialization as Run end
and Integration admission. A resolved withdrawal satisfies the
Integration prerequisite and returns the open Assignment to its assigned
Member. The lifecycle's Assignment and Delivery input checks still apply.

| Failure code | Exit | Retry safe | Next action |
| --- | ---: | --- | --- |
| `run_has_unresolved_integrations` | 5 | No | Inspect the pending Integration and wait for or resolve its terminal disposition before trying Run end again. |

Use the shared CLI classification for this failure in human and JSON
output. The next action must point to an available inspection command for
the affected Run.

Use per-kind version 1 payloads for new records and the shared
deployment registry for write activation. Enable each kind after all
active servers advertise read support. Preserve the frozen bytes of
existing kinds. While a new kind is unavailable, defer only operations
that require it. Keep waits and stops scoped to the affected target
and dependent work.

## Risks / Trade-offs

- A valid Worker response is scoped and attributable, but the Worker is
  the Git observation trust boundary for this release.
- Replayed, misattributed, or stale evidence could produce a false
  closure. Bind it to the request and the recorded Candidate and
  compare the relevant state when committing the result.
- Operator wait includes repository checks, CI, review, and intervention.
  Measure Git verification and Ledger recording separately from those
  waits. Use a fixed small local repository and an initial 500 ms p95
  target from ancestry verification through recorded closure. Run
  deterministic fixture and replay
  checks in CI. Measure latency on a controlled host and record the
  pinned fixtures, sample counts, p50, p95, p99, and failures under
  `docs/experiments/formation/`. Record any adoption decision in its
  individual file under `docs/experiments/decisions/`.
