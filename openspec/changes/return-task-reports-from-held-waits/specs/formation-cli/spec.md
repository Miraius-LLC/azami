# Formation CLI delta

## MODIFIED Requirements

### Requirement: Identify the match and leave other targets unconfirmed

Success SHALL identify the one matching Report with `result.task_id`,
`member_id`, `report_id`, `kind`, `sequence`, and
`unconfirmed_task_ids`. It SHALL preserve `next_cursor` and
`observed_progress`. Both output modes SHALL return only the retained
body of the matching Report under the existing Task report-read
authority and size limits. JSON SHALL return one success object with
`body`, or null when the body is unavailable or cannot fit. If the
body is too long for the response, success SHALL identify the match
and include one shell-quoted command that reads that exact Report
position. Terminal text SHALL be localized and render stored text
safely. Text notifications while waiting MAY identify fresh Progress
without its body. JSON SHALL emit no intermediate records.

#### Scenario: A later Progress follows an eligible Result

- **WHEN** a default wait observes an eligible Result and a later Progress on the same Task
- **THEN** the match and returned body belong to the Result
- **AND** the later Progress is not consumed by this match

#### Scenario: Fresh Progress satisfies a resumed wait

- **WHEN** an invocation uses `--progress` with a valid `--after` cursor and finds fresh eligible Progress before a Result
- **THEN** it identifies that Progress and returns its authorized body
- **AND** it neither advances unread positions nor claims completion

#### Scenario: Text does not fit or has expired

- **WHEN** an authorized match is found and its body cannot fit within the wait output bounds
- **THEN** it preserves the match and cursor and returns an exact Task read command
- **AND** if retained text has expired, it preserves the match and indicates the body is unavailable

#### Scenario: Authority changes before the body read

- **WHEN** the reader observes a match and then loses authority before checking the body
- **THEN** the invocation uses the existing typed refusal without disclosing the body or returning another Report's text

#### Scenario: Other targets remain unconfirmed

- **WHEN** wait matches a Report among several requested Tasks
- **THEN** it labels the other distinct targets unconfirmed
- **AND** it prints no preparation proof or raw session ID

### Requirement: Reuse read authority and back off idle polling

Wait SHALL reuse the prepared reader and check the pinned local binding
before each request. The initial complete batch and idle sweeps SHALL
use a bounded held read when available. Unsuccessful short reads SHALL keep the existing
idle sweep cap. New evidence or pending pages SHALL resume immediate
visits. Renewal SHALL retain the original placement and unconsumed
positions within the original deadline. The selected Report SHALL remain
unconsumed until its body or an explicit unavailable or oversized body
result is returned. A body-read failure or interruption SHALL expose the
cursor before that match. A definitive failure or
rejected fresh credential SHALL end the wait. Overall expiry and
interruption SHALL cancel pending work.

#### Scenario: Continue after Server replacement

- **WHEN** an already-open wait receives retryable unavailability or the recoverable issuer change during replacement
- **THEN** it resumes with the same verified actor, placement and unconsumed positions within the original deadline
- **AND** it returns the Report and body if a qualifying Report is found and still readable
