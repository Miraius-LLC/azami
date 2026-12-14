# Manual integration

## Purpose

Authorize a Candidate for manual integration, verify its Git outcome, and
retain the facts needed to explain and replay Assignment closure.

## ADDED Requirements

### Requirement: Record candidate and review evidence

The server SHALL retain a Candidate commit and its review evidence in the
Assignment history. Recording evidence SHALL leave repository refs
unchanged.

#### Scenario: Read the recorded evidence

- **WHEN** an authorized caller records the repository, base and head commits, reviewer, verdict, and typed evidence references
- **THEN** the coordinator and a second authorized client can retrieve the record from the Ledger
- **AND** the source and target repository refs remain at their previous commits

### Requirement: Evaluate a fixed Candidate under repository policy

The server SHALL bind a Candidate to its Run, Assignment, repository, base,
head, and target ref. It SHALL evaluate the policy at the fixed integration
base and retain the base, policy source, and decision evidence. A file
source SHALL include the path and verified digest. The server SHALL apply
shipping settings from `azami-config` and server deployment locks.
Local locks SHALL constrain the acting client's commands without
changing the server's effective policy.

#### Scenario: Return an established policy failure

- **WHEN** available evidence establishes that a Candidate fails an applicable rule
- **THEN** the server records a policy-attributed `candidate_declined` with the reason and evidence and returns the result to the assigned Member for rework
- **AND** the Assignment stays open without Integration authorization

#### Scenario: Hold inconclusive evidence

- **WHEN** required evidence is missing, stale, unavailable, or inconclusive
- **THEN** the Candidate remains pending with the unresolved reason
- **AND** a hold grants no authorization and requires no coordinator exception decision

#### Scenario: Route a policy exception

- **WHEN** repository rules cannot decide an otherwise assessable Candidate, including an unclassified change type
- **THEN** the server routes the exception to the coordinator and records the actor, rationale, and evidence for the decision
- **AND** acceptance still requires satisfaction of the applicable review and check rules

#### Scenario: Evaluate a Candidate that edits its own policy

- **WHEN** a Candidate changes review requirements or automatic acceptance
- **THEN** the server evaluates it using the policy at its fixed integration base
- **AND** the Candidate's changes do not determine its own eligibility

### Requirement: Enforce repository review rules

Only repository rules SHALL determine independent review requirements.
Coordinator decisions SHALL preserve those requirements.

#### Scenario: Decline a request to waive review

- **WHEN** the fixed repository policy requires independent review and a coordinator attempts to waive it
- **THEN** the server retains the review requirement and grants no authorization based on the waiver

### Requirement: Authorize manual integration

Formation SHALL record `candidate_accepted` for a policy-qualified Candidate
and its fixed target ref. In the manual workflow, the coordinator SHALL
accept it explicitly. Automatic acceptance under `shipping.automatic`
is a separate follow-up.

#### Scenario: Hand off an automatically accepted Candidate

- **WHEN** automatic acceptance is available after v0.0.2, the Candidate passes all required gates, and automatic acceptance is enabled
- **THEN** the Ledger records `candidate_accepted` with the evaluator and the fixed revisions and target ref
- **AND** the handoff refers to the recorded authorization and Git operations remain with the Shipper Member

#### Scenario: Await coordinator authorization

- **WHEN** the Candidate passes all required gates for manual Integration
- **THEN** the Candidate awaits the coordinator's decision
- **AND** the handoff becomes available only after the coordinator's acceptance commits

### Requirement: Hand off a recorded authorization

The server SHALL hand off committed authorizations to the current eligible
Member in the declared Shipper Role, or the coordinator Role when
`shipper` is omitted. That Member SHALL perform the Git operation. The
server SHALL expose the authorization and available Delivery evidence
through authorized `run status` or `inbox` reads.

#### Scenario: Await an occupied Shipper Role

- **WHEN** the Run has no eligible Member seated in the declared Shipper Role
- **THEN** the handoff remains pending and the coordinator can see the notice
- **AND** a later handoff uses the current eligible Member seated in that Role

#### Scenario: Recover an authorization after an uncertain notification

- **WHEN** an accepted Candidate's handoff may have submitted input but has no confirming Receipt
- **THEN** the authorized recipient can recover the recorded authorization through status or inbox
- **AND** the Worker reconciles the existing Delivery and sends no further input without proof of non-submission

#### Scenario: Verify that preparation preserves a reviewed Candidate

- **WHEN** the integration target has advanced through unrelated changes before the authorized Member integrates
- **THEN** the Member verifies that preparation preserves the reviewed range and runs the checks required for the prepared revision
- **AND** integration keeps the same authorization only while the fixed Candidate and target remain valid

### Requirement: Obtain attributed Git evidence through a Worker

The server SHALL route a repository read to an authorized paired Worker.
The Worker SHALL read pinned Git objects. For each path selected by the
shared configuration contract it SHALL
return confirmed absence at the pinned commit or the file's bytes, path,
blob identity, commit ID, and digest. The server SHALL correlate the
response and record Worker and Node provenance. Independent re-verification
of the Worker's Git assertion is deferred.

#### Scenario: Read the fixed policy bytes

- **WHEN** the server requests the policy at the Candidate's integration base
- **THEN** the Worker reads that committed object and returns its exact bytes and identity
- **AND** the server verifies the digest and correlates the result to the registered repository and request

#### Scenario: Resolve policy from global defaults

- **WHEN** the Worker confirms all registered repository policy paths are absent at the integration base
- **THEN** the server applies the shared resolver's global defaults and records their source and the observed base

#### Scenario: Hold unverified policy discovery

- **WHEN** the Worker cannot confirm the presence or absence of a registered policy path at the integration base
- **THEN** the server keeps policy evaluation pending

### Requirement: Bind ancestry to an observed target tip

The server SHALL request a bounded observation of the bound target ref
from the authorized Worker. The Worker SHALL return the ref and its
observed tip commit ID from the registered target source. The server
SHALL then request ancestry with the fixed Candidate head and observed
tip as explicit commit IDs. It SHALL validate both returned commit IDs
and correlate both responses to the same repository and verification
attempt.

#### Scenario: Verify ancestry at the observed tip

- **WHEN** an attributed observation identifies the bound ref's tip
- **THEN** the server queries ancestry for the Candidate head and that tip
- **AND** the Worker returns both commit IDs and the ancestry result

### Requirement: Verify Integration outcomes

Verified landing SHALL require evidence that the fixed Candidate head
is an ancestor of the observed target tip in the same repository.
Repositories using this workflow SHALL use fast-forward or merge
commits that preserve the Candidate head. Only the server verifier SHALL record verified landing or stop outcomes.

#### Scenario: Record a verified landing

- **WHEN** attributed Git evidence confirms the Candidate head is an ancestor of the observed tip of the bound target ref
- **THEN** the server records `integration_landed` as the verifier, preserving the Candidate, target ref, observed tip, verification evidence, and any recorded authorization reference
- **AND** an already integrated Candidate retains its observed Git evidence without a fabricated historical authorization

#### Scenario: Reject substitute evidence of landing

- **WHEN** a queue label, a Member report, coordinator acceptance of a result, or a patch-equivalence check suggests closure without the required ancestry evidence
- **THEN** the server keeps the Candidate unverified and the Assignment open
- **AND** squash or rebase history that lacks the Candidate head does not establish landing

#### Scenario: Handle an inconclusive Git result

- **WHEN** history is incomplete, the Worker is unavailable, or the evidence is stale, inconsistent, or attributed to another ref, Candidate, or repository
- **THEN** the server leaves the outcome pending and records no landing

#### Scenario: Record a verified terminal stop

- **WHEN** the server verifies that an authorized attempt has stopped and needs intervention
- **THEN** it records `integration_stopped` with the Candidate, target, authorization, stable reason, and supporting evidence
- **AND** it keeps the Assignment open, returns it to the assigned Member for a revised Candidate, and routes the intervention to the affected work

#### Scenario: Continue unrelated work during a stop

- **WHEN** verification establishes a stop for one target
- **THEN** only work on that target or dependent Candidates waits for resolution
- **AND** the server continues processing unrelated work

### Requirement: Allow a Shipper Member to notify a Run recipient

A Shipper Member SHALL be able to notify an authorized Run recipient
through the Formation CLI's `send` operation. The notification SHALL
preserve the sender's identity. Assignment reporting authority remains
with the existing Formation CLI contract.

#### Scenario: Signal a completed manual Git operation

- **WHEN** a Shipper Member sends a notice about a Git operation
- **THEN** the notice can prompt the server to verify the outcome
- **AND** verification still requires attributed Git evidence

### Requirement: Close a code Assignment with verified causation

Formation SHALL record the `assignment_closed` fact for integrated code
work as `assignment_closed_after_landing`. Its `causation_id` SHALL point
to the verified `integration_landed` Event for the same Run, Assignment,
Candidate, and target, and the closure SHALL record the same integration
verifier actor. The legacy `assignment_closed` kind and its v1 payload
remain governed by the Run lifecycle contract.

#### Scenario: Close an Assignment after authorized integration

- **WHEN** Formation closes an Assignment after a verified landing with prior acceptance
- **THEN** the acceptance, landing, and closure remain distinct Ledger facts
- **AND** replay restores their causal order and the Assignment's closed status

#### Scenario: Close an Assignment after discovering an earlier landing

- **WHEN** Formation verifies that the Candidate is already integrated and has no recorded acceptance
- **THEN** Formation records `assignment_closed_after_landing` with `causation_id` pointing to the verified `integration_landed`
- **AND** these two Ledger facts suffice to replay the Assignment's closed status

#### Scenario: Reject invalid landing causation during replay

- **WHEN** replay reads `assignment_closed_after_landing` without a matching earlier `integration_landed` for the same Run, Assignment, and Candidate, or with a different verifier actor
- **THEN** replay rejects the history and exposes no resulting closed projection

### Requirement: Withdraw an authorization and reconcile uncertain work

The coordinator SHALL be able to withdraw an outstanding authorization.
The server SHALL record `integration_withdrawn` with the actor and
authorization reference. After withdrawal, the server SHALL issue no new
handoff or attempt under that authorization. If an earlier Git operation
may still have had an effect, the server SHALL reconcile it against the
target before treating Integration as resolved. An observed landing
remains in history.

#### Scenario: Resolve a withdrawn authorization

- **WHEN** the coordinator withdraws authorization and no operation remains in flight or uncertain
- **THEN** the withdrawal satisfies the Integration prerequisite for ending the Run
- **AND** the open Assignment returns to the assigned Member for a revised Candidate and the Run lifecycle still checks its open Assignments before ending

#### Scenario: Resume observation after an interrupted attempt

- **WHEN** the server restarts or loses a response after a possibly effective Git operation
- **THEN** it reconstructs pending work from the Ledger and observes the bound target before admitting a retry
- **AND** unchanged valid authorization can be reused once the earlier effect is known

#### Scenario: Authorize a revised Candidate after a stop or withdrawal

- **WHEN** the assigned Member submits a revised Candidate after a prior stop or withdrawal and no action under the previous authorization remains in flight
- **THEN** the server evaluates the revised Candidate under its repository policy and requires fresh acceptance
- **AND** the prior authorization, Candidate, and outcome remain in history without authorizing the revised work

### Requirement: Evaluate Integration disposition during Run end

A Run with admitted Integration work SHALL require a recorded terminal
disposition before it ends. The server SHALL serialize this check with
Integration admission and the existing lifecycle checks.

#### Scenario: Defer ending when Integration is unresolved

- **WHEN** Integration is queued, active, blocked, or lacks a confirmed terminal disposition
- **THEN** the server returns `run_has_unresolved_integrations` without recording `run_ended`
- **AND** the CLI exits with status 5, indicates that an unchanged retry is unsafe, and directs the caller to inspect the affected Run and resolve its Integration disposition
- **AND** the server leaves the authorization and repository unchanged

#### Scenario: End after Integration settles

- **WHEN** all Integration has a recorded terminal disposition and the Assignment and Delivery prerequisites hold
- **THEN** the lifecycle may end the Run, retaining the verified evidence for authorized reads
- **AND** the server rejects new Integration admissions for the ended Run

### Requirement: Attribute Candidate and Integration Events

The Event envelope's `actor` SHALL distinguish automatic policy evaluation,
server verification, and an authenticated coordinator decision.
Automatic policy decisions SHALL use `{"kind":"policy_evaluator"}`.
Verified Integration outcomes and their code closure SHALL use
`{"kind":"integration_verifier"}`.
An authenticated coordinator decision SHALL use the existing `member`
actor variant with its Member, Role, and session identifiers.

#### Scenario: Attribute policy decisions and verified outcomes

- **WHEN** the server records an automated Candidate decision or verifies an Integration outcome
- **THEN** the Ledger records the corresponding evaluator or verifier actor in the Event envelope
- **AND** a coordinator decision retains the authenticated Member actor

### Requirement: Activate and replay new integration events safely

Each new event kind SHALL start at `schema_version = 1`. The server SHALL
apply the deployment registry's rolling activation and admission rules
and preserve existing Ledger codecs. An operation requiring an inactive
kind SHALL leave its facts unwritten. Existing supported operations and
unaffected work SHALL continue. Matching retries SHALL preserve the
original command result and event sequence.

#### Scenario: Start a compatible server during a rolling update

- **WHEN** an active server has not advertised support for a new Integration event kind
- **THEN** the new write stays inactive while supported operations continue
- **AND** once every active server supports the kind, the registry can enable it without stopping active writers
