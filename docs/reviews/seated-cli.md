# Seated CLI implementation verification

## Scope

The candidate adds shared matching-seat resolution, omission on existing Member
commands, explicit seated Run/pane operations, and add-only `member add` batches.
Operator defaults never fall back to Member authority. Stage B Role creation and
the extended added-Member work-loop acceptance in task 2.4 are not complete.

## Executed verification

- `mise run check`: passed. Nextest ran 735 tests: 735 passed and 36 skipped;
  formatting, Clippy, dependency boundaries, generated bindings, strict OpenSpec
  validation (42 items), and documentation tests passed.
- `mise exec -- .config/openspec-ci validate --all --strict`: passed again after
  task-status documentation changes, 42 items.
- Focused executable lifecycle test `member_report_contract`: passed with an
  isolated SQLite server, a fake local provider, and fixture Worker credentials.
  It covers omission and partial matching, ambiguous seats across two Runs,
  minimal Member inventory, coordinator follow-on/retry, ordinary-Member denial,
  seating/end, four additions, label changes on retry, intent conflicts, occupied
  Roles, unchanged active Task/Delivery state, and inbox from each added pane.
- Parser and selector tests cover explicit authority intent, no-match/ambiguity,
  unique filtered matches, fully explicit selectors, forbidden replacement and
  Role-creation options, and Operator-only commands without credential fallback.
- Existing server/storage tests retain commit-time coordinator, binding,
  concurrency, atomic seating, and historical-intent checks. The CLI reuses these
  endpoints without new protocol messages or stored data formats.

## Failures and limits

Earlier focused runs found outdated explicit-selector/count expectations; these
were updated to the specified behavior. An intermediate overlapping check run
also observed a Member authentication timeout; its cause was not established,
so it is not claimed as a diagnosed or fixed defect. The final standalone check
ran without overlapping local check invocations and passed. Two full-check
attempts stopped at Clippy (`unnecessary_unwrap`, then `collapsible_match`);
both were fixed before the successful full run. No production timeout was
increased or failing assertion removed to obtain that result.

PostgreSQL tests were not executed: no explicitly disposable PostgreSQL service
was available. The 36 default skips remain reported rather than counted as
passes. Live services, user configuration, service registrations and push
operations were not used for verification.

## Selector review follow-up

Selector inference now retains its locally verified origin/pane/session through
normal commands, report recovery and Task-wait credential renewal. Observation
changes reject before the next credential preparation; a newly valid session
must not replace the discovered one within the same invocation. Error output
retains selected Run/Member IDs with `selection: selected`, not an assertion of
write authorization. Both installed skill sources and the Member/Run guides
warn that fully omitted selectors can target the remaining Run after another
Run ends; continuing work should supply `--run`.

The existing discovery and credential-exchange capability negotiations remain
separate. This fix does not reduce remote calls or remove local/server checks;
sharing a negotiated exchange would require a separate client-contract change.
No latency or throughput improvement is claimed.

The focused SQLite lifecycle test synchronizes replacement after discovery and
before dispatch, asserts rejection with selected IDs, restores observations and
continues the original workflow. The binding comparison test independently
rejects origin, pane and session replacements. Diagnostics are checked in both
terminal languages and JSON. PostgreSQL remains unexecuted locally.

During test construction, an initial filter matched no tests; the actual
executable test was then selected. An attempted fixture reseating with the same
Member ID was rejected by existing seating rules, so the fixture instead changes
the pane observation at the synchronized boundary. A temporary syntax error was
fixed. A later fixture run exposed a skipped observation sequence number; the
fixture now preserves contiguous revisions. The corrected focused run passed
(one SQLite test, one PostgreSQL skip). The first full-check attempt stopped at
Clippy's `collapsible_if`; the diagnostic rendering was corrected.

The next full check caught the coordinator skill exceeding its 550-word budget
after the new warning. Redundant prose was shortened without changing the
budget or removing the warning; the Member skill also remains within budget.

Final follow-up verification: `mise run check` passed with 736 tests passed,
36 skipped, all 42 OpenSpec items valid, and documentation tests passing.
`git diff --check` also passed.

## Setup integration and Member-add help

Merged setup-guide commit `b132548`, retaining its setup documentation, Linux
Worker service and RC publication work. Skill conflicts retain both reboot /
disconnection guidance and the continuing-Run selector warning. The coordinator
skill retains its evidence-based acknowledgement sentence. Canonical bodies
contain 548 coordinator words and 544 Member words, within the unchanged budget.

Localized `member add --help` now explains predefined vacant Roles, the explicit
`pane list --as-member` inventory command, initial interaction for
`identity_pending`, four ROLE@LABEL pairs, and Run selection for multiple seats.
The rendered-help test validates both languages and parses both example commands,
including their explicit Run variants, without dispatch.

`mise run check` passed after the merge: 749 tests passed, 36 skipped, all 42
OpenSpec items valid, and documentation tests passing. `git diff --check` passed.
PostgreSQL and actual Linux/macOS service installation, login and reboot checks
were not executed. No live service or user configuration was changed. TODO
removes completed selector omission while retaining extended Stage A acceptance
and Stage B; CHANGELOG describes only implemented CLI behavior.

## Fold automatic additions into Run seating

The reviewed `--add` mode reuses the add-only adapter from `member add`, with
Run seating's explicit Member opt-in and Operator default. The old public entry
is removed; recorded `member-add` intent, `member-add-v1` ID derivation, output
fields and error codes remain unchanged. Conflicting `--seat`, `--vacate` and
`--reseat` options fail parsing. No new Role-list command or protocol is added.

English/Japanese help distinguishes vacant-Role addition, replacement and removal.
It points to the Formation captured at Run start for Role names and to pane list
for window labels. Replacement warns about unfinished Tasks, retired Member IDs,
and the absence of Task handover or conversation restoration. The coordinator
skill preserves evidence-based acknowledgement and stays at 549 words.

Focused verification passed: 106 CLI library tests and the SQLite legacy replay
workflow. `member-add-recorded-intent.json` freezes the old canonical intent and
IDs independently of the new adapter. The fixture writes that historical command
through the existing seating RPC, then uses the new CLI spelling. It asserts
original IDs and unchanged seating revision, followed by renamed-label replay,
changed-intent conflict and the normal Member workflow. It does not execute an
old installed binary. Fresh-add behavior remains in the separate existing SQLite
workflow. PostgreSQL and live service trials remain unexecuted.

An initial compile caught an obsolete localization key removed from English but
not Japanese; both catalogs were corrected before the passing focused checks.
No data, authority, assertion or safety limit was weakened to make tests pass.

Final fold verification: `mise run check` passed, with 750 tests passed and
36 skipped; all 42 OpenSpec items and documentation tests passed. PostgreSQL
remains unexecuted without a disposable service. No push, live service operation
or user-configuration change was performed.

## Integration preparation against origin/develop

Fetched origin and merged `d51f939`, including the Worker login-status repair,
service PATH handling and reboot/TODO records. CHANGELOG and both localization
catalogs had independent appended sections; resolution retains both sides.
No runtime authority or seating logic was changed for the merge.

Parser regressions now reject mixed seating flags both before and after `--add`.
A separate test checks that repeated groups preserve the full Role/label order,
using nonalphabetical inputs to detect sorting or regrouping.

`mise run check` passed: 758 tests passed, 36 skipped, documentation tests passed.
The separate OpenSpec strict invocation passed all 42 items. Diff checks passed.
PostgreSQL, real service registration, login/reboot and live Worker/Herdr checks
were not run. No push, including dry-run, or user-configuration change was made.
