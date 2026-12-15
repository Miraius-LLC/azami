# Task wait batch reads

## Purpose

Read multiple Tasks' report metadata in one authorized snapshot while
preserving page progress and the existing bounded wait behavior.

## ADDED Requirements

### Requirement: Read a bounded group with current prepared authority

Wait SHALL use the prepared reader to request ordered page visits for
at most eight distinct explicit Tasks in one Team for version 1. Each
group SHALL use one authorization snapshot established by the first registry
read. Revocations or seating changes committed before that snapshot SHALL
reject the affected read. Changes committed afterward SHALL apply to the
next read. The response SHALL carry report metadata and continuation
information without retained bodies.

#### Scenario: Observe several authorized Tasks

- **WHEN** a group contains several authorized targets
- **THEN** the Server returns their pages in visit order with reports in Event order within each page
- **AND** the Server reads the Team history once for the group and performs no retained-body lookup

#### Scenario: Separate request rejection and ordered item failure

- **WHEN** the request-wide reader or placement fails authorization
- **THEN** the group returns no observations
- **AND** a per-Task refusal instead terminates the authorized prefix with that item error and no data for the failed item or suffix

#### Scenario: Limit the response

- **WHEN** the ordered group would exceed its response bounds
- **THEN** it returns a complete-page prefix with an unvisited suffix, or a typed failure if its first page cannot fit
- **AND** the CLI advances no unvisited page and uses the original deadline

### Requirement: Advance only through consumed reports

Wait SHALL keep independent per-Task positions and consume pages in visit
order. The first qualifying report or item error SHALL end consumption.
A fully consumed page SHALL remain consumed through idle polls and
verified reader renewal within the invocation.

#### Scenario: Poll past old history

- **WHEN** a Task's final history page was consumed and subsequent polls are empty
- **THEN** each poll retains its position and later reads only reports beyond it
- **AND** a new report after that position can satisfy the wait without a return to the first page

#### Scenario: Stop inside a batch

- **WHEN** a qualifying report precedes unread rows, other pages or a later item error
- **THEN** wait reports that match without advancing unread rows or pages
- **AND** if the item error precedes the first qualifying report, wait returns that error with the failed Task, the cursor from consumed observations and a command that waits for the remaining Tasks in the original mode with that cursor

#### Scenario: Display a matching Progress report once

- **WHEN** unseen Progress satisfies a wait that enables Progress matches
- **THEN** the terminal shows that report once as the match

#### Scenario: Resume progress without hiding Results

- **WHEN** a new invocation receives a public progress cursor
- **THEN** previously consumed Progress is neither displayed nor included in observed progress in either wait mode
- **AND** a stored Result can still satisfy it, including when that Result's body has expired
- **AND** help explains that `--after` works in either mode

### Requirement: Preserve deadline, fairness and idle backoff

Wait SHALL preserve one overall deadline, interruption and the original
pinned actor and placement. Idle delays SHALL retain the existing
per-visit backoff and five-second sweep cap excluding RPC time.
Unvisited targets and unread continuations SHALL keep polling immediate.
Batches SHALL end at a sweep boundary and idle sleep SHALL occur only
between complete sweeps.

#### Scenario: Poll more than eight idle Tasks

- **WHEN** a sweep needs several groups
- **THEN** a new sweep observes each Task again within five seconds of its last visit, excluding RPC time

#### Scenario: A long Task history shares a wait with other Tasks

- **WHEN** one Task has several unread pages and another has a Result
- **THEN** the other Task receives a page visit before the long history is exhausted
- **AND** batch processing takes no idle sleep between already observed pages

#### Scenario: Recover the reader without restarting history

- **WHEN** a transient read failure or reader expiry is recoverable within the original deadline
- **THEN** renewal verifies the same placement and resumes the unconsumed positions
- **AND** a rejected fresh reader or changed binding stops the wait without switching authority
