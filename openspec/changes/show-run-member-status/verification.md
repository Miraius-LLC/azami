# Implementation verification

All checks used this checkout and disposable fixtures. No live user server,
Worker, Herdr session or user configuration was changed. No push was attempted.

## Implemented boundaries

- Application status derives scoped ownership/report/cancellation summaries
  from its existing authorized ledger snapshot. Storage formats are unchanged.
- Server status composes those rows with identity-matched volatile observations
  and receipt timing. The response and capability are additive.
- Client baseline status succeeds without the optional capability; advertised
  support with an absent overview is a typed protocol incompatibility.
- CLI adds one JSON field, scoped localized blocks and authorized follow-up
  commands. It retains the selected credential-free origin. Time formatting
  uses `time`; terminal cell widths use `unicode-width`. Release notices were
  regenerated for these dependencies.

## Executed checks

- Application: eight Members, multiple Tasks, Result before close, canceled
  work with and without Progress, own-row visibility, wrong/former Members,
  wrong Operator, handover report authorship, ended-coordinator late-receipt
  restriction, empty projection and unchanged rejection of legacy unowned Runs.
- Server: authorized HTTP status, ended Operator observations, matching and
  replaced sessions, unknown activity, expired connection continuity, receipt
  timing across snapshots, duplicate/out-of-order updates, unrelated panes and
  restart. Timing tests use supplied instants, not latency measurements.
- Client: old/new optional capability combinations, including unexpected
  overview without advertisement and advertised-but-missing overview.
- Protocol: regeneration equality, frozen release declarations/bytes and
  decoding the new response using bundled protoc with the old release schema.
- CLI: English/Japanese at 80/120 columns, complete identifiers, multiple
  Tasks, cancellation distinction, explicit self scope, quoting and parsing
  of supported next commands. The original renderer's seven JSON fixtures
  are compared after removing only the new overview field. See the fixture
  README for capture provenance; executable smoke tests also compare their
  existing actor envelope.
- Strict OpenSpec validation: 43 items passed.
- Formatting, scoped Clippy, release-notice generation and `git diff --check`
  passed. Final workspace Clippy with all targets and warnings denied passed.
- Workspace doc tests passed.

## Workspace check and repairs

`mise run check` ran once. Its static checks passed, then nextest stopped after
83 passes and 3 failures (682 selected tests not yet run, 36 skipped). Existing
read/retry smoke tests compared the entire status response byte-for-byte;
receipt age now advances between reads. Their comparisons now normalize only
non-null `age_ms`, preserving all old fields and every other new evidence field.
A focused retry exposed another identical comparison in the same test; that
comparison was corrected too.

The subsequent complete nextest run executed all 768 selected tests: 766 passed
and 2 failed. Both remaining failures were old expectations: the exact capability
list omitted the additive status capability, and a payload deferral test forbade
pane guidance anywhere in the response, including the independent new overview.
The capability test still forbids unsupported credential exchange. The deferral
test now checks its own notice, preserving inbox guidance and rejecting pane
repair guidance there. Both repaired tests then passed in a workspace-filtered
run. The other 766 passed on the same product code. Workspace doc tests and
workspace Clippy were run after these test-only repairs and passed.

Thus all 768 selected tests have passing results on the final product code;
there was no second end-to-end `mise run check` invocation. Do not describe the
initial invocation as successful. The 36 normally skipped tests, including
PostgreSQL/environment-dependent integration tests, were not run. No new ignored
test was introduced. Live-service acceptance was not run.

Earlier development attempts also exposed fixture mistakes (empty Task
acceptance, cancellation through the generic append path, empty initial seating,
and an unowned legacy Run). Fixtures were corrected or made explicit rejection
tests without weakening production validation. A temporary capture test tried
to serialize a non-Serde wire type; it was corrected before recording the old
renderer outputs. A shell-continuation string typo was fixed before compilation.
These attempts are not successful verification results.

## Copyable guidance and populated legacy responses

Review fixes keep shell guidance arguments intact even when an argument exceeds
80 or 120 columns. A real `sh` parses the rendered English/Japanese commands,
with a local function capturing argv instead of invoking Azami. The test checks
a long URL and a long Run ID containing spaces and quotes byte for byte.
Two fixed legacy JSON cases cover populated deferral, abandonment, receipt
seconds/nanoseconds, and an after-Run-end receipt; fixture provenance is recorded
in the fixture README.

The first focused compile rejected the test's use of `MessageField::as_mut`;
using its actual `as_option_mut` API fixed the test. All 111 CLI unit tests then
passed. A complete `mise run check` exited 0: 769 nextest tests passed, 36 were
skipped, and subsequent doc tests completed. The skipped environment-dependent
checks were not run. No running user service or user configuration was changed.

## Integration with delivery recovery

Merged origin/develop at `2054cab` without changing its recovery field numbers
24–28. Member overview uses field 29. Both projections share the server's Worker
connections, and both capability constants, localized messages and CLI sections
remain present. The frozen JSON test explicitly checks the additive recovery
fields before comparing its original baseline fields.

Protocol regeneration and its checked-in-bindings equality test passed. A full
`mise run check` exited 0: 782 nextest tests passed, 37 were skipped, and doc tests
completed. No skipped PostgreSQL/environment-dependent checks were run. A second
fetch after verification still resolved origin/develop to the same merge parent.

## Integration with cancellation notices

Merged origin/develop at `294989e`. Its cancellation-notice field retains tag 29;
Member overview moves to tag 30. Regenerated protocol bindings are committed.
The CLI, application and server retain both projections. Smoke-test comparisons
retain develop's ledger assertions, which permit only progress of existing
notices while rejecting unrelated mutations. The legacy JSON test explicitly
checks the additive cancellation-notice array before comparing baseline fields.

A full `mise run check` exited 0: 793 nextest tests passed, 37 were skipped,
including successful generated-binding verification; doc tests also completed.
Skipped environment-dependent checks were not run. No push was performed.
