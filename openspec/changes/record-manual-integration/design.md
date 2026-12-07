# Design

## Context

Formation owns the work and its authorization. A Member seated in the
Shipper Role operates Git. In v0.0.2, the server verifies the outcome
using evidence from a paired Worker and records the facts needed by the
Run lifecycle. The Worker connection, shared configuration, Run lifecycle,
and message delivery contracts supply the existing authorizations and
delivery mechanisms.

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

The Candidate retains a fixed repository, base, head, and target ref for
authorization. The Worker checks the policy paths defined by shared
configuration, `.config/azami.toml` and `.azami.toml`, at the integration
base. The resolver uses global
defaults when the Worker confirms both paths are absent. It records the
default source or the policy file's path and digest, the fixed base,
relevant deployment lock provenance, and decision evidence. Local locks
constrain the local CLI or picker. Review requirements come from
repository policy alone.

| Evaluation | Result |
| --- | --- |
| A rule clearly fails | Record `candidate_declined` as an evaluator action and return the failure to the Member. |
| Evidence cannot support a conclusion | Keep the Candidate pending and identify the missing or inconclusive evidence. |
| Applicable rules cannot resolve the case | Refer the exception to the coordinator with the evidence and preserve the repository review gate. |
| Requirements pass | Authorize automatically when `shipping.automatic` is enabled. Otherwise, record explicit coordinator acceptance. |

Handoffs use the existing delivery mechanism after the authorization
commits. If the Role is unoccupied, the authorization stays available
for a Member seated later. A retry retains the Candidate, target, and
authorization identity while each remains valid.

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

| Event | Writer and minimum evidence |
| --- | --- |
| `candidate_accepted` | Formation records the evaluator or coordinator, fixed Candidate and target, policy revision, and decision evidence. Its event ID is the authorization reference. |
| `integration_landed` | The server verifier records the Candidate, target ref, observed tip, attributed Git ancestry evidence, and authorization reference when present. |
| `integration_stopped` | The server verifier records the Candidate, ref, authorization, and verified reason requiring intervention. |
| `assignment_closed` | Formation references the matching `integration_landed` through `causation_id`. |
| `integration_withdrawn` | Formation records the coordinator, the outstanding authorization, and its withdrawal. |

Apply the existing ledger command consistency rules. Before committing a
new disposition, check the current authorization and relevant Candidate
state. Assignment closure may commit in the same ordered transaction as
landing while preserving distinct events and causation. The server
records valid evidence of an already integrated Candidate without
creating historical authorization. For this case, replay restores closure
from `integration_landed` and the `assignment_closed` that references it.
A terminal stop records a known outcome and leaves the Assignment open.
A timeout after a side effect keeps work pending reconciliation.

### Preserve recovery and availability

After resumption, reconstruct pending handoffs and authorized work
from persisted history. Before retrying a potentially effective
operation, resolve the same target again and reconcile the outcome.
Withdrawal prevents new actions under the withdrawn authorization.
Work already in flight is reconciled before ending the Run. The
withdrawal satisfies the Integration prerequisite for the Run end
command while the existing Assignment prerequisite still applies.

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
  waits. Use the Integration budget and fixture in the shared latency
  plan and record measured results in the experiments.
