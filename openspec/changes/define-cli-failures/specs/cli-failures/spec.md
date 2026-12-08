## ADDED Requirements

### Requirement: Stable invocation failure classification

A failure report SHALL use the code, process status, and retry safety for its
failure kind. Exit status 0 is reserved for successful outcomes.

| Failure kind | Code | Exit status | Retry safe |
| --- | --- | ---: | --- |
| Invalid arguments | `invalid_arguments` | 2 | No |
| Server command failed | `server_failed` | 1 | No |
| Command unavailable | `not_implemented` | 69 | No |
| Readiness probe failed | `readiness_check_failed` | 4 | Yes |

#### Scenario: Classify a failed server startup

- **WHEN** the server command fails during startup
- **THEN** the executable reports `server_failed` and exits with status 1

#### Scenario: Preserve server operational logs

- **WHEN** server startup rejects conflicting API and health ports
- **THEN** the CLI reports `server_failed` on standard error
- **AND** the server log on standard output retains its `port_conflict` code

#### Scenario: Retry an unsuccessful readiness probe

- **WHEN** the server settings load successfully but the readiness probe fails
- **THEN** the executable reports `readiness_check_failed` as retry-safe and exits with status 4

#### Scenario: Reject a migration with a readiness flag

- **WHEN** the invocation requests both `server migrate` and `--check-ready`
- **THEN** the executable reports `invalid_arguments` and exits with status 2 before loading server settings

#### Scenario: Direct an operator to run migrations

- **WHEN** startup requires a separate migration
- **THEN** the failure report gives `azami server migrate` and directs the operator to reuse the server settings
- **AND** the structured server log retains the storage failure code

### Requirement: Distinguish check failures from interruptions

Failure reports for work SHALL distinguish completed checks from interruptions.

| Failure kind | Code | Exit status | Retry safe |
| --- | --- | ---: | --- |
| Check failed | `check_failed` | 3 | No |
| Work timed out | `timeout` | 124 | Yes |
| Resources exhausted | `resource_exhausted` | 75 | Yes |

#### Scenario: Recognize interrupted work

- **WHEN** a timeout or resource exhaustion interrupts a work item
- **THEN** the report uses the corresponding interruption code and marks retry as safe for the existing work item and candidate
- **AND** a completed check with a failing result uses `check_failed`

### Requirement: Actionable failure reports

A failure report SHALL provide a readable message and at least one next command
in addition to the classification. The executable SHALL write its terminal
failure report to standard error and exit with the reported status. Help and
version output SHALL remain successful and go to standard output. JSON
serialization SHALL represent the same classification and next commands as
the terminal report. It SHALL use the English message for that failure.

#### Scenario: Correct an invalid invocation

- **WHEN** the executable rejects its arguments
- **THEN** it writes `invalid_arguments` with a help command to standard error and exits with status 2

#### Scenario: Invoke an unavailable command

- **WHEN** the executable recognizes a command that is unavailable
- **THEN** it writes `not_implemented` with that command's help invocation to standard error and exits with status 69

### Requirement: Report failures writing command results

If writing a completed command's result fails, the CLI SHALL report the
output failure on standard error and mark retry as unsafe. The command may
already have taken effect.

#### Scenario: Fail to write a command result

- **WHEN** a command completes and its result cannot be written to standard output
- **THEN** the CLI reports `output_failed` on standard error and exits with status 74
- **AND** the diagnostic marks retry as unsafe because the command may already have taken effect
