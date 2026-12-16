## Purpose

Restore a Team's coordinator after a session replacement while preserving
Member identity, work and the evidence of earlier notice attempts.

## ADDED Requirements

### Requirement: Recover the coordinator through explicit owner authority

The owning Operator SHALL be able to recover a stale coordinator
with `member rebind MEMBER TARGET --team TEAM-ID --operator`.
The confirmed tuple SHALL pin the existing coordinator placement and
the replacement session on the same enrolled Node and target.
The verified new session SHALL retain the Member and Role with
a new placement Event. Worker enrollment alone SHALL NOT grant
the right to recover an existing coordinator.

#### Scenario: The coordinator loses their session

- **WHEN** the owning Operator confirms the exact tuple and the Worker still verifies the new session and stale old binding
- **THEN** the coordinator regains the same Member ID and Role, with its Tasks and retained Messages
- **AND** an old proof or a returning old session ID cannot recover the retired authority

#### Scenario: A Worker or unauthorized actor requests recovery

- **WHEN** a Worker credential, a Member without the required authority, or an Operator of a different Team attempts discovery or recovery
- **THEN** the request is denied without disclosing the target or changing the seat
- **AND** the CLI does not switch identity or assume authority from the same Node or target

#### Scenario: The confirmed session changes before recovery

- **WHEN** the selected tuple is stale or ownership, enrollment, live observation or placement changes before commit
- **THEN** the shared rebind checks refuse the write
- **AND** an incomplete observation does not establish that the old session is gone

#### Scenario: The Operator loses the recovery response

- **WHEN** the authorized owner inspects the original Command ID after losing the reply
- **THEN** the read-only result reports the recorded placement outcome if present
- **AND** it creates neither another placement nor a notice

### Requirement: Verify recovery independently of terminal presentation

Recovery SHALL use the enrolled Worker's opaque target and current
session binding without depending on Herdr. A replacement SHALL gain
Member authority and native Delivery only when its provider can
verify that binding and resolve the caller to it.

#### Scenario: Headless Worker without Herdr configuration

- **WHEN** a provider verifies the current Claude Code or Codex target and the caller without Herdr configuration, observations or environment
- **THEN** authorized recovery, seated Member commands and native notices can use the same verification and Receipt path
- **AND** a provider that lacks current proof leaves the binding unverified

### Requirement: Carry forward only eligible pending Message notices

After rebind, the Server SHALL offer an eligible pending body-free
notice to the verified new binding using the existing notice queue.
It SHALL preserve the Message ID, expiry and logical recipient.
The old destination SHALL be fenced in the rebind write.
Only an unexpired notice with no prior input admission can receive
a replacement. An old Receipt SHALL remain correlated to its original
Delivery.

#### Scenario: A notice is pending while the coordinator is unseated

- **WHEN** rebind wins before the original notice receives input admission
- **THEN** the original notice cannot take input and one correlated replacement can be offered at the current binding when ready
- **AND** repeating the rebind or scanner neither extends the deadline nor adds another Message or pending slot

#### Scenario: The original binding returns before or after rebind

- **WHEN** the original binding returns before its placement is retired
- **THEN** an eligible notice can use the ordinary path with its original Delivery ID
- **AND** if a rebind already retired the original placement, seeing that binding again cannot reoffer its old notice

#### Scenario: Input might already have reached the old session

- **WHEN** the original notice already has input admission, its outcome is uncertain, or it has expired or was skipped for capacity
- **THEN** rebind does not submit it again
- **AND** the recovered coordinator can inspect retained Messages with `azami message read`

#### Scenario: Sender inspects a held notice before and after recovery

- **WHEN** the sender looks up the recorded Message by its Command ID
- **THEN** the result distinguishes stored Message from current notice status without exposing the recipient's binding
- **AND** read-only lookup changes neither destination nor dispatch
