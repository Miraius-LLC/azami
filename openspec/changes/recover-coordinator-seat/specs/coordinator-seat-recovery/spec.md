## Purpose

Restore a Team's coordinator after a session replacement while preserving
Member identity, work and the evidence of earlier notice attempts.

## ADDED Requirements

### Requirement: Recover the coordinator through explicit owner authority

The owning Operator SHALL be able to recover a stale coordinator
with `member rebind MEMBER TARGET --team TEAM-ID --operator`.
The owner-only intent SHALL require the current owning Operator to
issue the confirmation reference, execute owner recovery or reconcile
its outcome. The reference SHALL pin the coordinator placement and verified
replacement binding on the same enrolled Node and target.

#### Scenario: The coordinator loses their session

- **WHEN** the owning Operator confirms the exact tuple and the Worker still verifies the new session and stale old binding
- **THEN** a new placement Event preserves the Member ID and Role, with its Tasks and retained Messages
- **AND** an old proof or a returning old session ID cannot recover the retired authority

#### Scenario: A Worker or unauthorized actor requests owner recovery

- **WHEN** a Worker credential, a seated Member credential including a current coordinator, or an Operator of a different Team attempts to obtain a reference, execute owner recovery or reconcile its outcome
- **THEN** the request is denied without disclosing the target or changing the seat
- **AND** the CLI does not switch identity or assume owner authority from the same Node or target, including through [same-pane reconnect](../../../archive/2026-12-21-reconnect-member-seat/specs/coordinator-seat-recovery/spec.md)

#### Scenario: The confirmed session changes before recovery

- **WHEN** the selected tuple is stale or ownership, enrollment, live observation or placement changes before commit
- **THEN** the shared rebind checks refuse the write
- **AND** an incomplete observation does not establish that the old session is gone

#### Scenario: The Operator loses the recovery response

- **WHEN** the authorized owner inspects the original Command ID after losing the reply
- **THEN** the read-only result reports the recorded placement outcome if present
- **AND** it creates neither another placement nor a notice

### Requirement: Verify owner rebind without requiring Herdr

Owner rebind SHALL verify the Worker's opaque target and current
session binding without requiring Herdr. A replacement SHALL gain
Member authority and native Delivery only when its provider can
verify that binding and resolve the caller to it.

#### Scenario: Headless Worker without Herdr configuration

- **WHEN** a provider verifies the current Claude Code or Codex target and the caller without Herdr configuration, observations or environment
- **THEN** authorized recovery, seated Member commands and native notices can use the same verification and Receipt path
- **AND** a provider that lacks current proof leaves the binding unverified

#### Scenario: Claude Code switches through Remote Control

- **WHEN** real Claude Code switches through `/remote-control` in an isolated environment on the same Node, target and foreground process
- **THEN** the picker verifies the newly current local session and the owning Operator can recover the same Member
- **AND** the restored seat can Execute a normal Member command and a native delivery returns one matching Receipt on the verified binding

#### Scenario: A provider observation is stale after the switch

- **WHEN** the Worker lacks current session evidence or the observed session disagrees with the verified runtime or route
- **THEN** recovery and native input are refused
- **AND** the Operator is told to wait for a verified Worker observation and refresh the picker

### Requirement: Carry forward only eligible pending Message notices

The shared writer SHALL check the sole notice row for the Message
Command ID and its current Delivery against the old placement before
changing it. Only a pending, unexpired notice with a retained body and
durable evidence of no admission qualifies. The placement change SHALL
atomically fence that Delivery, append one linked body-free Delivery for
the new binding and advance the same notice row from the checked
Delivery to its successor.

#### Scenario: A notice is pending while the coordinator is unseated

- **WHEN** rebind wins before the original notice receives input admission
- **THEN** the original notice cannot take input and one correlated replacement can be offered at the current binding when ready
- **AND** the Message ID, recipient, deadline, capacity slot, remaining retry budget and schedule are preserved
- **AND** old Events and Receipts remain with their original Delivery

#### Scenario: A coordinator changes sessions twice before notice admission

- **WHEN** A rebinds to B and B rebinds to C while the notice is still eligible
- **THEN** each write advances the same row from its current Delivery and fences its predecessor
- **AND** delayed offers for A or B cannot obtain admission and the notice can reach C at most once

#### Scenario: The recovery COMMIT reply is lost

- **WHEN** the owning Operator inspects the original recovery Command ID after a lost COMMIT reply
- **THEN** the durable outcome determines the placement and its handoffs
- **AND** reconciliation and a later scan do not add another handoff or admit a retired offer

#### Scenario: The original binding returns before or after rebind

- **WHEN** the original binding returns before its placement is retired
- **THEN** an eligible notice can use the ordinary path with its original Delivery ID
- **AND** if a rebind already retired the original placement, seeing that binding again cannot reoffer its old notice

#### Scenario: Input might already have reached the old session

- **WHEN** the current notice has input admission or uncertain input, it has expired, its Message body is gone, or the notice was skipped for capacity
- **THEN** rebind does not submit it again
- **AND** the coordinator can inspect any retained Messages with `azami message read` from the restored Member seat

#### Scenario: Sender inspects a held notice before and after recovery

- **WHEN** the sender looks up the recorded Message by its Command ID
- **THEN** the result distinguishes stored Message from current notice status without exposing the recipient's binding
- **AND** read-only lookup changes neither destination nor dispatch


### Requirement: Start a separate Team from the verified source pane

An enrolled Worker SHALL permit Team creation from its verified current
source pane when complete observations establish that all prior seats in
that pane belong to different conversations in missing recorded windows.
The picker and writer SHALL apply the same condition. Creating the new
Team SHALL retain the original Team, placements, Tasks, and Messages.

#### Scenario: A provider restarts with a different conversation in the source pane

- **WHEN** the registered Node verifies its current foreground and a different conversation occupies the source pane after the recorded window disappears
- **THEN** Team creation may use the verified source with the Worker credential
- **AND** the prior seat and its work remain in the original Team
- **AND** any recovery of that seat still requires the existing reconnect proof or authorized rebind
