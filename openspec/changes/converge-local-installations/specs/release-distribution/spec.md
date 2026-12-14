# Spec Delta

## ADDED Requirements

### Requirement: Gate automatic updates on mixed-version acceptance

Automatic updates SHALL remain disabled for a previous-stable/candidate pair until executable acceptance passes for all supported server, Worker, and CLI combinations. Acceptance SHALL execute delivered command text unchanged, hooks, and reporting, and verify the resulting task and delivery state. Version negotiation alone SHALL NOT count as acceptance.

#### Scenario: Previous stable and candidate coexist
- **WHEN** a candidate is evaluated for automatic updates
- **THEN** acceptance tests all eight previous-stable/candidate server, Worker, and CLI combinations on supported Worker platforms and provider integrations
- **AND** candidate guidance uses first-stage vocabulary including `team` and `task write`
- **AND** emitted commands succeed unchanged with the selected CLI and reports remain associated with the intended task and member

#### Scenario: Command or hook incompatibility
- **WHEN** a delivered command, installed hook, or report fails in any supported combination
- **THEN** the pair is ineligible for automatic updates even if protocol negotiation succeeds
- **AND** the failure is recorded rather than skipped or hidden by rewriting the command in the test

### Requirement: Verify local activation before automatic updates

Automatic-update acceptance SHALL verify repeated installation, preserved configuration, safe activation during delivery, receipt continuity, and owned hook and skill behavior using isolated services. An unavailable previous stable or unsupported safe activation SHALL block automatic-update eligibility rather than imply compatibility.

#### Scenario: Package replacement while delivery is active
- **WHEN** an installed executable is replaced while the previous Worker is delivering and installation is repeated
- **THEN** the test verifies no interrupted or duplicate input, preserved receipt evidence, eventual safe activation, and matching replacement startup identity

#### Scenario: Bootstrap lacks safe activation
- **WHEN** the previous stable cannot attest identity or safely activate the candidate
- **THEN** automatic activation from that version remains disabled
- **AND** release documentation identifies the required deliberate transition to a compatible baseline

#### Scenario: Acceptance evidence is incomplete
- **WHEN** a required platform, provider, or version combination was not executed
- **THEN** the result explicitly records the missing coverage and automatic-update eligibility is withheld
