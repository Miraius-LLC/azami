# Formation CLI delta

## ADDED Requirements

### Requirement: Return the first observed Task Result

The CLI SHALL expose `azami task wait TASK... --run RUN
--as-member MEMBER`, require explicit targets and actor, and collapse
duplicate targets. It SHALL return success at the first observed Result
without waiting for other targets or pages. Progress SHALL NOT satisfy wait by default; --progress SHALL also return on
unseen progress without claiming completion. Waiting SHALL NOT close, cancel, report on, or mutate a Task.

#### Scenario: Return without finishing other reads

- **WHEN** a read finds a Result for A, whether recorded before or during the invocation
- **THEN** wait returns exit 0 without waiting for B or the rest of A's history
- **AND** an expired Report body does not prevent the Result from satisfying wait

#### Scenario: Require explicit targets and actor

- **WHEN** targets, --run, or --as-member are omitted
- **THEN** clap rejects before preparation or reads without inferring identity or targets

### Requirement: Identify the match and leave other targets unconfirmed

Success SHALL emit one object with `result.task_id`, `member_id`
(the reporting Member), `report_id`, and `unconfirmed_task_ids`
containing every other distinct requested ID. Report bodies SHALL be read
through `task reports`. Terminal text SHALL be localized and JSON SHALL
follow existing conventions. Polling SHALL NOT emit repeated stdout records.

#### Scenario: Report identifiers without claiming remaining work is unfinished

- **WHEN** wait observes a Result for A among several requested Tasks
- **THEN** output identifies A, its reporting Member and Report, with all other IDs labeled unconfirmed
- **AND** it makes no claim that those targets lack Results or have been fully checked
- **AND** no Report body, token, preparation proof, or raw session ID is printed

### Requirement: Bound waiting while giving every target an opportunity

Wait SHALL accept positive integer --timeout seconds, defaulting to 300.
One monotonic deadline SHALL bound preparation, pages, retries and sleeps
without extending unary budgets. Unsuccessful polls SHALL be spaced, and
one large history SHALL NOT indefinitely defer other targets. Overall
expiry SHALL return task_wait_timeout, exit 7, retry_safe true,
with a repeat-wait command.

#### Scenario: Another target has a large history

- **WHEN** A has many Report pages while B has a Result
- **THEN** B is given read opportunities without requiring A's history to be exhausted first
- **AND** observing B's Result returns without waiting for A

#### Scenario: No Result is observed before the deadline

- **WHEN** the overall deadline expires without an observed Result, including when targets have only progress or are cancelled without a Result
- **THEN** the diagnostic says no Result was observed before the deadline and supplies a shell-quoted command repeating the targets, actor and timeout
- **AND** it emits neither success nor per-target diagnostic partitions

#### Scenario: Reject an invalid deadline

- **WHEN** timeout is zero, invalid or unrepresentable
- **THEN** the invocation fails as invalid arguments before I/O

### Requirement: Preserve verified authority and read failures

Wait SHALL use existing authorized Report reads and read-only retries,
pinning origin, Run, Member, pane and session through preparation and
renewal. It SHALL NOT add subscriptions, synthesize opaque page tokens,
switch actors, or hide read failures. Interruption SHALL stop local waiting
without remote mutation or success output.

#### Scenario: Preserve failures and identity

- **WHEN** a read or preparation encounters a missing or wrong-Run target, a definitive authorization or credential failure, or a changed binding
- **THEN** wait returns the existing typed failure instead of skipping it or reporting success
- **AND** it never falls back to Operator authority

#### Scenario: Retry or interrupt a read-only wait

- **WHEN** transient unavailability recovers within existing unary and overall budgets
- **THEN** wait continues with the same verified actor and binding
- **AND** repeating an invocation needs no persistent cursor and can observe stored Results
- **AND** an interrupt stops further polls and pending operations without close, cancel or success output

### Requirement: Resume progress observation without gaps

Wait SHALL accept --progress and a versioned --after cursor scoped to Run and
Member with separate consumed sequences per Task. It SHALL return kind,
next_cursor and latest observed_progress metadata per Task without bodies.
JSON SHALL emit no intermediate records; text MAY notify newly observed progress.

#### Scenario: Progress arrives between waits

- **WHEN** progress arrives after a returned cursor and before the next invocation
- **THEN** --progress with that cursor returns it, without returning previously consumed progress
- **AND** cursor advancement excludes unread reports and other Tasks' unread sequences

#### Scenario: Invalid cursor or progress wake-up

- **WHEN** the cursor is invalid or belongs to another Run or Member
- **THEN** arguments are rejected before reads
- **AND** a valid progress match is labeled progress and never closes or completes work

### Requirement: Reuse read authority and back off idle polling

Wait SHALL reuse a negotiated read channel and valid Member credential, while
checking the pinned local binding before each read. Idle delays SHALL grow to
at most a five-second sweep across targets, excluding RPC time, and reset when
new observations or pending pages are found. No new wire operation is required.

#### Scenario: Empty multi-target wait

- **WHEN** eight empty Tasks are observed for five minutes with immediate successful RPCs
- **THEN** fewer than 500 server RPCs, including initial preparation, are made
- **AND** each target is revisited within five seconds of idle waiting

#### Scenario: Preparation or transport is temporarily unavailable

- **WHEN** handshake, prepare, exchange, or a report read fails transiently
- **THEN** wait retries with bounded backoff inside its original deadline
- **AND** a failed channel is discarded and its replacement is negotiated
- **AND** overall expiry and interruption cancel pending preparation, reads and sleeps

#### Scenario: Server replacement invalidates a cached token

- **WHEN** a cached token is rejected after server replacement or expiry
- **THEN** wait attempts one renewal through the original verified binding
- **AND** rejected preparation, a changed binding, or a rejected fresh token ends the wait
