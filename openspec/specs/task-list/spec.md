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
