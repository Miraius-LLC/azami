Remove `skip_specs` from `.openspec.yaml` when adding the spec delta.

## 1. Connect and verify work failure paths

- [ ] 1.1 Connect completed failing checks to `check_failed` (exit 3,
  unchanged retries unsafe). Connect timeouts to `timeout` (exit 124)
  and resource exhaustion to `resource_exhausted` (exit 75). Preserve
  retry safety for interruptions of the same work item and Candidate,
  and keep interruption reports distinct from completed failing checks.
- [ ] 1.2 Connect recognized but unavailable commands to
  `not_implemented` (exit 69, unchanged retries unsafe) with the help
  invocation for the recognized command.
- [ ] 1.3 Exercise the real executable paths for all four classifications.
  Verify the code, exit status, retry safety, and next command in terminal
  and JSON reports.

## Source requirements and evidence

- `define-cli-failures` tasks 1.2 and 1.3, requirement **Distinguish check
  failures from interruptions**, the `not_implemented` row of **Stable
  invocation failure classification**, and the unavailable-command
  scenario of **Actionable failure reports**.
- [CLI classification](../../../../apps/cli/src/failure.rs) and
  [failure report tests](../../../../apps/cli/tests/failure_reports.rs)
  cover the variants and their reports. They supply fixtures for the
  executable checks above.
