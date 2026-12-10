# Tasks

## 1. Resolve Candidate policy and authorize handoff

- [ ] 1.1 Bind a Candidate to its Assignment, repository, fixed revisions, and target ref. Resolve repository policy at its integration base and apply deployment locks through the shared configuration resolver.
- [ ] 1.2 Evaluate check, CI, and repository review evidence. Return clear failures to the Member, retain pending evidence, and route policy exceptions to the coordinator without a review waiver.
- [ ] 1.3 Record explicit coordinator acceptance with its actor. Expose the committed authorization through authorized status and inbox reads. Use the existing Delivery path and current eligible Shipper Member, with the lifecycle's coordinator Role fallback.

- [ ] 1.4 Retain the repository, fixed base and head, reviewer, verdict, and
  typed evidence references. Verify that the coordinator and a second
  authorized client can read the record without changing either repository
  ref. Moved from `establish-formation-run-lifecycle` task 3.5.

## 2. Verify and record manual Integration

- [ ] 2.1 Extend Worker repository reads with authorized target observation. Correlate the observed tip with a two-commit ancestry query. Validate pairing, repository scope, resolved commits, and policy blob digests, and retain provenance.
- [ ] 2.2 Record verified landing and intervention stops as server-authored outcome Events. Record `assignment_closed_after_landing` with the matching landing's causation and verifier actor.
- [ ] 2.3 Record coordinator withdrawal and reconcile uncertain Git effects before retry or Run end. Reuse unchanged valid authorizations for transient recovery.
- [ ] 2.4 Add version 1 codecs for new Event kinds. Use deployment registry activation, preserve existing Ledger fixtures, and replay ordered command outcomes.

- [ ] 2.5 Serialize Run end with Integration admission. Verify that queued,
  active, blocked, and uncertain Integration outcomes prevent ordinary
  Run end without canceling work, and that verified terminal outcomes
  clear this prerequisite. Keep the lifecycle's Assignment and Delivery
  checks. Collect the Integration-specific recovery and Run end evidence,
  including a resumed observation against the same target after restart.
  Before exposing `run_has_unresolved_integrations`, wire the shared CLI
  mapping for exit status 5, no unchanged retry, and an available
  inspection command. Document the mapping in the CLI conventions and
  exercise the same classification in terminal and JSON output.
  Moved from `extend-run-lifecycle` task 2.3.2a (the Integration portion
  of the original task 2.3.2) and the Integration portion of task 3.4.1.

## 3. Verify behavior and latency

- [ ] 3.1 Cover coordinator acceptance, each non-passing evaluation path, deployment locks, policy changes within a Candidate, omitted and vacant Shipper Roles, and recovery from an uncertain Delivery without a duplicate submission.
- [ ] 3.2 Test confirmed policy absence, unavailable policy evidence, and conflicting policy files. Use fixed Git fixtures to test fast-forward, merge commits, equivalent patches without ancestry, missing history, stale or mismatched ref and ancestry evidence, and a prepared revision that preserves the reviewed range after an unrelated target advance.
- [ ] 3.3 Test a verified stop, withdrawal with an uncertain prior effect, replay of closure with and without prior acceptance, a mismatch in closure causation or verifier actor, idempotent retries, and rolling activation with old and new event kinds.
- [ ] 3.4 Measure Git verification and outcome recording against the Integration latency budget in this change’s design with a fixed small repository. Record fixture, load, sample counts, percentiles, and failures under `docs/experiments/formation/`. Keep deterministic cases in CI and time the fixtures on a controlled host. Track checks, CI, review, and intervention waits separately.

- [ ] 3.5 Publish the architecture contract for supported fast-forward or
  merge-commit Integration, the evidence needed for code closure, and
  the separate cleanup rule. Link the fixtures for terminal outcomes
  and contradictory evidence.

## Source tasks

- `extend-run-lifecycle` 2.1 → 1.1–1.3 and 3.1: policy, decision actor,
  fixed refs, and fresh coordinator acceptance.
- `extend-run-lifecycle` 2.2 → 1.3, 2.2–2.3, and 3.1–3.3: Shipper handoff,
  vacancy and fallback, verified causation, stops, and withdrawal. The
  Formation declaration and start/replay portion is tracked in
  [repository shipping policy task 1.2](../configure-repository-shipping-policy/tasks.md#1-wire-formation-policy-inputs).
- `extend-run-lifecycle` 2.4 → 3.5: published closure and cleanup contract.
- `extend-run-lifecycle` 2.1a → 1.3a and 3.1a: policy-qualified automatic
  acceptance and deployment locks, without automated Git writes.

## Automatic acceptance follow-up

- [ ] 1.3a (Automatic acceptance) Record policy-qualified acceptance with the evaluator as actor when the effective policy enables it.
- [ ] 3.1a (Automatic acceptance) Cover automatic acceptance, its deployment locks, and handoff to the effective Shipper Role.
