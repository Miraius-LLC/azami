# task-list Specification

## Purpose

Present a paged view of current Tasks and provide access to recorded Task history when requested.

## Requirements

### Requirement: Show current work by default

Task list SHALL display open Tasks in ascending assignment sequence in both terminal and JSON output. The current coordinator SHALL be able to see open Tasks assigned to other Members of the same Team. Other Members SHALL see only their own current work. A Result for the current assignment SHALL mark an open Task as Result submitted. The view SHALL identify the current assignee.

#### Scenario: Archived Tasks do not consume open page slots

- **WHEN** a visible Task is closed or canceled and the caller lists Tasks without `--all`
- **THEN** that Task does not appear or consume a page slot
- **AND** the continuation resumes after the last displayed sequence in the same seat and view

#### Scenario: An open continuation has no remaining rows

- **WHEN** an open list with `--after` has no matching rows after the cursor
- **THEN** the terminal explains that no open Tasks remain in this continuation and tells the caller to remove `--after` to start over

#### Scenario: A Result is ready to review

- **WHEN** the current assignment has a Result and the Task is still open
- **THEN** the Task remains in the open list and is marked as Result submitted

### Requirement: Include Task history on request

Task list with `--all` SHALL include visible closed and canceled Tasks along with authorized cancellation and Delivery evidence.

#### Scenario: Read a cancellation

- **WHEN** the caller uses `--all` to inspect a visible canceled Task
- **THEN** the list includes its cancellation reason
- **AND** the continuation command retains `--all`

### Requirement: Show when authorized Task input is awaiting confirmation

Task delivery summaries SHALL distinguish admitted input awaiting a Receipt
from an input outcome left unknown by the existing expiry process.

#### Scenario: Input admission precedes the first Receipt

- **WHEN** a Task Delivery has an admission and no Receipt or recorded expiry
- **THEN** the summary shows that input confirmation is pending
- **AND** a current-assignment Report can still explain the unconfirmed input

#### Scenario: The admission expires without confirmation

- **WHEN** the existing expiry process settles the admission without a Receipt
- **THEN** the summary shows an unknown input outcome

### Requirement: Show a current Report when Task input is unconfirmed

The coordinator's Task list SHALL identify a recorded Progress or Result
for the same assignment when its automatic input outcome is unknown.
This display SHALL preserve the uncertain delivery state, Receipt evidence,
and existing recovery and closure decisions.

#### Scenario: A Report arrives before input is confirmed

- **WHEN** a Task Delivery has an unknown input outcome and its assignment has a Progress or Result
- **THEN** the coordinator's Task list shows that a Report was recorded and automatic input is unconfirmed
- **AND** no handoff or turn-start Receipt is inferred

#### Scenario: A Report belongs to another assignment

- **WHEN** a Task Delivery has an unknown input outcome and a Report belongs to a different assignment of the Task
- **THEN** the coordinator's Task list does not use that Report to explain this Delivery

### Requirement: Page owned conversation Task replies within the local limit

An owned conversation Task list SHALL return each visible Task in assignment order using replies that fit the local size limit. Continuation after a shortened reply SHALL use the cursor of the last returned Task.

#### Scenario: A Task page exceeds the local reply limit

- **WHEN** the Server returns more Tasks than fit in one owned conversation Task list reply
- **THEN** the relay returns an ordered prefix with the complete data for each included Task
- **AND** the continuation returns the remaining Tasks without skipping or repeating those already returned

#### Scenario: The first Task cannot fit in the reply

- **WHEN** the first Task alone exceeds the local reply limit
- **THEN** the relay returns the unavailable result on the existing tool connection
