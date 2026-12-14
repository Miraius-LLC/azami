# Stage D.1 public CLI verification

## Candidate and boundaries

The noun-command candidate `3c1d5a1` merges reviewed Stage B `e553021` in
`9121d24`. This follow-up implements D.1 only, plus the introductory help
examples and removal of obsolete readiness-option text.

C, task_defaults (D.2), and native Worker delivery text (D.3) remain with their
owners. New-ID generation, command ID generation, frozen codecs, protocol,
Worker delivery rendering and the Worker localization block are unchanged.
The domain changes in this follow-up are the three requested English comments.
Do not integrate this public surface alone: complete C+D and the documentation
candidate before the coordinated develop cutover.

## Public mappings

| Previous CLI | New CLI |
| --- | --- |
| assign | task create |
| assign close | task close |
| assign cancel | task cancel |
| assign reports | task reports |
| report --assignment | report --task |

No aliases remain. Old opaque IDs remain valid argument values.

| Previous JSON key | New JSON key | Locations |
| --- | --- | --- |
| assignment_id | task_id | create/close/cancel results, reports, inbox entries, nested delivery notices and cancellation objects |
| open_assignments | open_tasks | Run status |
| canceled_assignments | canceled_tasks | Run status |
| latest_assignment_cancellation | latest_task_cancellation | Run status |
| assignment_cancellation | task_cancellation | Inbox entries |

The current CLI does not emit assignment_ids. Numeric inbox kinds (including
cancellation kind 21), sequences, dates, and report kind strings
progress/result/unknown keep their existing contracts. Null bodies stay null.
User bodies, summaries, acceptance criteria, recorded reasons, opaque details,
IDs and command IDs are not rewritten.

| Frozen wire code | CLI code |
| --- | --- |
| assignment_not_found | task_not_found |
| assignment_already_closed | task_already_closed |
| assignment_result_required | task_result_required |
| run_has_open_assignments | run_has_open_tasks |
| member_has_open_assignments | member_has_open_tasks |

A fixed mapping at the CLI boundary covers the registered vocabulary. Exit
codes, retry_safe, unrelated codes and wire classification are preserved.
Local command-ID validation still returns invalid_arguments; its Task guidance
and task create help path are updated. Unknown code strings are not replaced.

## Verification

- Final `mise run check`: exit 0; 664 tests passed, 33 skipped; doc tests passed.
- Strict OpenSpec validation: 42 items passed. Whitespace checks passed.
- Parser tests cover task create/close/cancel/reports, rejection of assign forms
  and --assignment, and acceptance of old IDs through --task. Existing actor,
  command-ID, stdin, localization and lifecycle checks remain.
- Disposable SQLite CLI/Server/Worker tests verify nested status/inbox/report
  output, remote Task errors and unchanged operation semantics. Worker header
  assertions intentionally retain the pre-D.3 text, documenting that this is
  not yet the complete public cutover candidate.
- JSON tests preserve old IDs, control characters, opaque Assignment-shaped
  text, cancellation reasons, report kind behavior and numeric sequences.
  The registered-code inventory test detects any unmapped assignment code.
- English/Japanese introductory examples follow server start, pairing, join,
  worker start, pane list, run start, task create. Each is a display-only help
  invocation verified through the parser. Unused --check-ready option text
  and the obsolete migration/readiness error variant were removed.
- Initial checks exposed obsolete fixture wording, a report-kind expectation
  inconsistent with its existing string contract, and a substring comparison
  dependent on JSON object ordering after key renaming. The corrected tests
  retain content, numeric and full-envelope assertions; nested cancellation
  is compared as JSON values.

PostgreSQL service tests, other OS targets and live deployments were not run.
No live Server, Worker, Herdr or user configuration was changed. No push or
push dry-run was attempted. README and docs are untouched.
