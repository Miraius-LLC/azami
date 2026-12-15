# Spec Delta

## ADDED Requirements

### Requirement: Gate automatic updates on steady-state deployment acceptance

Automatic updates SHALL require steady-state acceptance for each deployment combination promised by the release. Acceptance SHALL run delivered commands unchanged, installed hooks, and reports and verify Task and Delivery outcomes. Stage 1 can ship independently of automatic-update eligibility.

#### Scenario: Matched deployment with an exact candidate
- **WHEN** a v0.0.3 candidate is evaluated for automatic updates under [ADR 0012](../../../../../docs/adr/0012-fresh-ledger-release-cutover.md)
- **THEN** acceptance tests exact matching artifacts and a fresh public Ledger on supported Worker platforms and providers
- **AND** it tests the actual hook executables required by each supported transition
- **AND** candidate guidance uses first-stage vocabulary including `team` and `task write`
- **AND** emitted commands succeed unchanged and reports reach the intended task and member

#### Scenario: A future release promises full mixed-version operation
- **WHEN** a release promises full previous-stable and candidate interoperability
- **THEN** acceptance tests all eight server, Worker, and CLI combinations

#### Scenario: Unsupported deployment combination
- **WHEN** an unsupported mixed deployment is evaluated for automatic updates
- **THEN** it is ineligible and the unsupported combination is explicit
- **AND** acceptance verifies a clear refusal where an unsupported peer attempts to connect

#### Scenario: Steady-state incompatibility
- **WHEN** a delivered command, installed hook, or report fails in a required combination
- **THEN** the pair is ineligible for automatic updates even if protocol negotiation succeeds
- **AND** the failure is recorded without rewriting the command or replacing the old hook in the fixture

### Requirement: Gate automatic updates on stage 2 activation acceptance

Automatic updates SHALL also require separate activation tests covering admission pause, interrupted activation recovery, intentional stops, and receipt continuity during replacement. Required platform, provider, and executable combinations SHALL run against exact artifacts. Missing coverage or unsupported continuity SHALL block the affected transition.

#### Scenario: Interrupted activation and deliberate stop
- **WHEN** the acceptance suite exercises installer loss during a committed switch on a live host and separately an intentional manager stop
- **THEN** only the live host completes the committed switch, verifies the replacement identity, and install leaves the user-stopped service stopped

#### Scenario: Retained hook fires while no delivery child is running
- **WHEN** a supported transition expressly retains a previous-release hook and the hook targets the preserved listener after the old delivery child exits, before the replacement is ready
- **THEN** acceptance verifies durable acknowledgement at the original address and receipt delivery through the replacement
- **AND** the test runs the actual previous-release executable without retargeting it or replacing it with the candidate

#### Scenario: Unsupported bootstrap or listener continuity
- **WHEN** the old registration cannot provide a live compatible listener throughout replacement
- **THEN** acceptance verifies that install refuses activation before the Worker stops and withholds automatic-update eligibility for that baseline

#### Scenario: Previous Worker is v0.0.2
- **WHEN** the source Worker is v0.0.2 and lacks the managed host and retirement barrier
- **THEN** unattended activation from that source is ineligible even when the retained v0.0.2 hook works with a compatible host

#### Scenario: Incomplete activation coverage
- **WHEN** a required artifact or test is unavailable or the previous Worker cannot safely activate the candidate
- **THEN** release evidence records the gap and withholds automatic-update eligibility
