## Purpose

Let a coordinator replace a stale agent session while preserving the same
Member and open work, including the evidence of earlier Delivery attempts.

## ADDED Requirements

### Requirement: Explicitly replace a stale Member binding

An authenticated coordinator of an active Team SHALL be able to select an
existing Member ID and a verified replacement binding on the same
enrolled Node. The Server SHALL compare both placements and current
Worker and coordinator authority at commit. It SHALL preserve the
Member ID and Role and reject old placement credentials after commit.

#### Scenario: Reboot changes the pane and session identifiers

- **WHEN** old binding absence and the explicitly selected new binding are verified in a fresh complete Worker observation
- **THEN** the same Member and Role are seated on the new binding
- **AND** neither an old proof nor a matching label can select or authorize it

#### Scenario: Authority or target changes during recovery

- **WHEN** the coordinator, Worker enrollment, Team, or pinned binding changes before commit
- **THEN** no placement or Delivery is changed

### Requirement: Carry forward Tasks without blind redelivery

Recovery SHALL preserve Task IDs, assignees, reports and status. It SHALL
register at most one new Delivery per eligible open Task for the new
placement, only after excluding prior input or work with definitive
evidence. A prior accepted, abandoned or unresolved attempt SHALL
remain bound to its original Delivery.

#### Scenario: No input reached the old binding

- **WHEN** all old offers were fenced before admission or have definitive non-submission, and the Task has no progress or result in the current assignment
- **THEN** one new Delivery is registered for the existing open Task
- **AND** replay reports that same Delivery ID

#### Scenario: An earlier attempt returned a Receipt or remains uncertain

- **WHEN** prior input could have reached the old session, or the Member has already reported work
- **THEN** the Task remains available with its prior state and no automatic redelivery
- **AND** a late Receipt updates only the original attempt
