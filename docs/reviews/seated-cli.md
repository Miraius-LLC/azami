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
