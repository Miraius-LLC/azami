# Task wait batch reads delta

## MODIFIED Requirements

### Requirement: Preserve deadline, fairness and idle backoff

Wait SHALL preserve one overall deadline, interruption, and the original
pinned actor and placement. Batches SHALL end at a sweep boundary.
Unvisited targets and unread continuations SHALL retain immediate visits
with per-Task positions. Eligible idle sweeps MAY hold one batch request
for at most 15 seconds and SHOULD wake after a Report commit for the
Team. A wake SHALL require a new authorized Ledger read. Each held
request SHALL register before its first read and recheck at least every
five seconds even when the signal is missing. A held sweep that cannot
fit in one batch SHALL release to the remaining groups at a wake or
within the five-second idle interval, excluding the time to perform
the read. No database transaction or connection SHALL be held while
waiting for a signal. Request capacity exhaustion SHALL fall back to
short reads and existing idle pacing. Server quiescing SHALL end held
reads promptly with retryable unavailability within the existing
drain budget.

#### Scenario: Report commits across the read-to-wait boundary

- **WHEN** a Report commits after registration but after the read's snapshot
- **THEN** the held request reads again without waiting for the fallback interval
- **AND** if the wake is lost, the next periodic authorized read sees it

#### Scenario: A larger sweep is idle or still draining history

- **WHEN** a sweep visits more than eight Tasks or has an unread page
- **THEN** the CLI continues to visit every group fairly
- **AND** sleeping occurs only after all outstanding visits in that sweep are consumed

#### Scenario: Capacity or quiescing interrupts a hold

- **WHEN** a held slot is unavailable
- **THEN** wait uses the ordinary paced short-read path
- **AND** if the Server enters quiescing, held requests release without waiting for their timer

#### Scenario: Seat or authorization changes while asleep

- **WHEN** a reader's placement, Node registration or report authority has changed before the next snapshot
- **THEN** the affected read fails with the existing authorization behavior
- **AND** it does not return text from that snapshot

#### Scenario: Cancelled or closed Task has no matching Report

- **WHEN** all targets become closed or cancelled without a qualifying readable Report
- **THEN** wait observes its original deadline and never synthesizes success
- **AND** a retained matching Report remains eligible under the normal read rules
