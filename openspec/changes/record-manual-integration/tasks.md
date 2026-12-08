# Tasks

## 1. Resolve Candidate policy and authorize handoff

- [ ] 1.1 Bind a Candidate to its Assignment, repository, fixed revisions, and target ref. Resolve repository policy at its integration base and apply deployment locks through the shared configuration resolver.
- [ ] 1.2 Evaluate check, CI, and repository review evidence. Return clear failures to the Member, retain pending evidence, and route policy exceptions to the coordinator without a review waiver.
- [ ] 1.3 Record explicit coordinator acceptance with its actor. Expose the committed authorization through authorized status and inbox reads. Use the existing Delivery path and current eligible Shipper Member, with the lifecycle's coordinator Role fallback.

## 2. Verify and record manual Integration

- [ ] 2.1 Extend Worker repository reads with authorized target observation. Correlate the observed tip with a two-commit ancestry query. Validate pairing, repository scope, resolved commits, and policy blob digests, and retain provenance.
- [ ] 2.2 Record verified landing and intervention stops as server-authored outcome Events. Record `assignment_closed_after_landing` with the matching landing's causation and verifier actor.
- [ ] 2.3 Record coordinator withdrawal and reconcile uncertain Git effects before retry or Run end. Reuse unchanged valid authorizations for transient recovery.
- [ ] 2.4 Add version 1 codecs for new Event kinds. Use deployment registry activation, preserve existing Ledger fixtures, and replay ordered command outcomes.

## 3. Verify behavior and latency

- [ ] 3.1 Cover coordinator acceptance, each non-passing evaluation path, deployment locks, policy changes within a Candidate, omitted and vacant Shipper Roles, and recovery from an uncertain Delivery without a duplicate submission.
- [ ] 3.2 Test confirmed policy absence, unavailable policy evidence, and conflicting policy files. Use fixed Git fixtures to test fast-forward, merge commits, equivalent patches without ancestry, missing history, stale or mismatched ref and ancestry evidence, and a prepared revision that preserves the reviewed range after an unrelated target advance.
- [ ] 3.3 Test a verified stop, withdrawal with an uncertain prior effect, replay of closure with and without prior acceptance, a mismatch in closure causation or verifier actor, idempotent retries, and rolling activation with old and new event kinds.
- [ ] 3.4 Measure Git verification and outcome recording against the shared Integration latency budget with a fixed small repository. Record fixture, load, sample counts, percentiles, and failures under `docs/experiments/formation/`. Keep deterministic cases in CI and time the fixtures on a controlled host. Track checks, CI, review, and intervention waits separately.

## Deferred after v0.0.2

- [ ] 1.3a (Automatic acceptance) Record policy-qualified acceptance with the evaluator as actor when the effective policy enables it.
- [ ] 3.1a (Automatic acceptance) Cover automatic acceptance, its deployment locks, and handoff to the effective Shipper Role.
