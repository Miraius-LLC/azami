# direct-delivery Delta

## ADDED Requirements

### Requirement: Hold input before its receiver drops it

When an agent runtime declares input limits, the Server SHALL keep new input waiting instead of handing it to a process that has reached them. Messages, Reports, and notices SHALL share the ordinary limits. Tasks and cancellations SHALL use the higher urgent limits. Held input SHALL remain waiting and be handed off in order as the receiver makes room. The Server SHALL NOT submit input again because its start is missing.

#### Scenario: A question stays open

- **WHEN** more Messages arrive than the receiver can hold while it waits for an answer
- **THEN** the Server hands off Messages up to the ordinary limit and keeps the rest waiting
- **AND** each Message arrives once, in order, after the receiver reads

#### Scenario: A receiver reads everything at once

- **WHEN** a receiver reads its queue and many Messages are still waiting
- **THEN** the Server hands them off no faster than the receiver's rate limit

#### Scenario: A Task arrives behind waiting Messages

- **WHEN** Messages wait at the ordinary limit and a Task or cancellation is issued for the same receiver
- **THEN** the Task or cancellation is handed off without waiting for those Messages
- **AND** it waits when the receiver has reached the urgent limit

#### Scenario: A sender checks waiting input

- **WHEN** a Message or Task waits because its receiver has too much unread input
- **THEN** the sender's list or the Task's status gives `receiver_at_capacity` as the reason until the input is handed off
- **AND** input that waits for the rate limit or another cause does not give that reason

#### Scenario: One window is full

- **WHEN** input waits for a full receiver, or a seat no longer matches the conversation in its window
- **THEN** Tasks and Messages for other windows and matching seats are still handed off

#### Scenario: Seats share one process

- **WHEN** several seats or Teams address the same receiving process, or the Server, Worker, or seat changes
- **THEN** the unread input is counted together for that process

### Requirement: Recover held input when start evidence is missing

A missing start Receipt SHALL NOT hold later input indefinitely while the receiver keeps reading. Releasing held input SHALL NOT remove the notice for input whose start remains unconfirmed.

#### Scenario: Later input starts

- **WHEN** a receiver starts input that was handed off after input without a start Receipt
- **THEN** the earlier input no longer counts as unread
- **AND** its sender is still notified if the process exits without a matching start Receipt

#### Scenario: No start arrives

- **WHEN** a held receiver has accepted no input for 30 minutes
- **THEN** the Server hands off one more waiting Message, Report, or Task, whatever the number of unread inputs
- **AND** its start releases the input that still waits

#### Scenario: Only input without a sender waits

- **WHEN** a held receiver has accepted no input for 60 minutes and only a notice or cancellation could be handed off
- **THEN** the Server hands off one of them

#### Scenario: The terminal reports an open question

- **WHEN** the observed activity of a held receiver is `blocked`
- **THEN** the Server hands off no further input because of elapsed time

#### Scenario: The receiver has no start hook

- **WHEN** a process has never reported a start
- **THEN** its unread count does not hold input and the rate limit still applies
