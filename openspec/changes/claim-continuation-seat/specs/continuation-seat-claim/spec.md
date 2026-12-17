# Spec Delta

## Purpose

Keep a Member's seat on the most recently used branch of its verified
conversation lineage while excluding Azami deliveries from that choice.

## ADDED Requirements

### Requirement: Derive use from verified non-Azami prompts

A move SHALL require UserPromptSubmit from a verified live session in
the seated lineage, on the same enrolled Node and OS user. An input
whose frame matches durable Bind and admission evidence SHALL NOT
count as use. No Receipt need have committed yet. An unframed prompt
or a definitively mismatched frame SHALL count as use.

#### Scenario: The background branch receives app or peer input

- **WHEN** the verified B receives a non-Azami prompt from direct input, Remote Control, attach, an app or another Claude session
- **THEN** the prompt counts as use and may move the seat to B
- **AND** a fake frame with no matching correlation counts as use as well

#### Scenario: The background branch receives Azami delivery

- **WHEN** a Task, Message notice or move notification fires the hook with matching Delivery correlation
- **THEN** the prompt does not move the seat, including before its Receipt commits or when the Hook is replayed

#### Scenario: Use alternates between live branches

- **WHEN** qualifying prompts arrive in verified submission order from B, then A, then B
- **THEN** the seat follows each prompt without reviving old authority or reservations
- **AND** delayed processing or duplicate events cannot displace the latest use

### Requirement: Fence retirement and notify once

The shared writer SHALL commit placement, old CLI and dispatch
retirement and one coordinator notification together. It SHALL recheck
the latest use and full replacement evidence before commit. Lookup by
original Command ID and intent SHALL report the durable outcome
without moving the seat or notifying again.

#### Scenario: The coordinator moves

- **WHEN** the moving Member is the coordinator
- **THEN** the move notification uses the new coordinator placement and its delivery does not cause another move

#### Scenario: The target changes or the response is lost

- **WHEN** the observed target revision changes before the final check, or a replaced Worker presents old evidence
- **THEN** the writer refuses the stale move
- **AND** a lost reply after commit can be reconciled without another write

### Requirement: Restrict successors to proven-unsent work

Accepted, unresolved or started attempts and late Receipts SHALL stay
with the original Delivery. Only definitively unsent Task work and
eligible unadmitted Message notices SHALL move once. Notice handoff
SHALL preserve the original Message, deadline, slot and retry state.
Ordinary Coordinator rebind SHALL NOT gain Owner notice authority.

#### Scenario: Old input admission or transfer wins first

- **WHEN** old input admission commits first
- **THEN** that attempt stays on its original Delivery
- **AND** if the move commits first, old admission fails and eligible successor work is offered only at the new placement
