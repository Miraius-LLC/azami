# Tasks

## A. Freeze compatibility with no visible behavior change

- [x] A.1 Capture v0.0.2 Ledger/payload/wire and retry fixtures. Verify all
  supported Event versions, run-start snapshots, separated report bodies,
  seating intent, actor checks and existing ID values before renaming.
- [x] A.2 Make frozen storage/protocol conversion boundaries explicit where
  needed without adding a TOML translation layer. Verify old/new encodings,
  routes and generated bindings remain identical and the current executable
  workflow still works. Record mixed Run start as outside cutover support.

Evidence: [release fixture provenance and coverage](https://github.com/Miraius-LLC/azami/blob/730186a601228a74e57d21f193d3967e8f202ca0/packages/storage/tests/fixtures/v0.0.2/README.md).
SQLite codec/replay/retry, protocol fixtures and regeneration, focused Clippy,
and one workspace check passed. PostgreSQL was not run: no disposable service
was configured. No public workflow or stored/wire vocabulary changed.

## B. Rename internals while retaining the current public workflow

- [x] B.1 Rename domain/application Rust identifiers and dependent uses to
  Task while retaining frozen DTOs and old CLI/file/JSON/error/ID/header
  behavior. Verify lifecycle and serialization fixtures, intent digests,
  and SQLite/PostgreSQL replay; report backend checks separately. Explicitly
  verify that renamed Rust fields/variants retain the exact persisted and
  wire names (including serde-derived output) using frozen fixtures; retain
  the old public TOML/CLI names until D.
- [x] B.2 Verify the complete existing CLI/Worker/server workflow and current
  instructions before merging A or B. Run the workspace check and keep each
  develop revision usable for daily builds. Hold final-cutover glossary and
  public docs until D; do not ship final naming claims with old behavior.

Stage B evidence (base `e6d8092`): the four compilation units completed without
changing public syntax, protocol/generated bindings, frozen fixtures, locale
text, stored vocabulary or ID policy. Domain/application types, transitions,
fields, authorization/read models and ordinary adapter/client helpers now use
Task; explicit conversion fields preserve the old DTO names. The Formation
serde/parser regression retains `assignment_defaults` and rejects the future
`task_defaults` key. CLI edits only adapt calls and the client error type.

The workspace check passed 657 tests with 33 skips, including release fixtures,
generated bindings, CLI/native delivery tests and replay/retry coverage. Separate
before/after executable comparisons matched 44 English/Japanese help/error
cases and seven committed-state JSON reads. An isolated SQLite workflow with
real CLI/server/Worker processes and simulated Herdr/Codex completed five
Deliveries, Receipts and Reports across pre/post-rename combinations, recovered a Receipt
submitted during server downtime after Worker replacement, replayed close/cancel
commands with the original IDs and ended the Run. All fixture children stopped.
No real agent or deployed service was used. PostgreSQL was not executed because
no disposable test database was configured; its existing ignored CI tests remain.

## C. Prepare ID generation and retry recovery for the cutover candidate

- [ ] C.1 Recover a committed creation's original ID only after authority
  and original-intent checks; derive task: only for new creations. Test
  upgrade retries, conflicting intent, concurrent same-command requests,
  returned response IDs and unchanged delivery/command correlation.
- [ ] C.2 Verify new writes remain readable by supported old readers and
  old IDs remain usable. Distinguish this from old-server replay of new
  task: creation commands. Test/document the rollback limitation and
  unknown-outcome resolution; do not merge the changed ID policy alone.

## D. Switch the public workflow coherently with C

- [x] D.1 Add task create/close/cancel/reports and --task, remove old aliases,
  and map public JSON/enums/registered error codes explicitly. Preserve
  numeric exit/retry behavior and wire codes. Test removed/supported forms,
  local and remote errors, nested JSON and opaque content preservation.
- [ ] D.2 Keep Formation version 1, accept task_defaults only and preserve
  defaults-free files. Add local CLI validation delivering source position
  and the key replacement to human/JSON users, plus server validation.
  Test the executable rejection before dispatch, frozen snapshot replay,
  and unchanged-input recovery with the original toolchain; do not claim
  mixed Run start or edited-TOML retry equivalence.
- [ ] D.3 Switch native headers to Azami Task / Azami の Task and report
  --task guidance while preserving bodies, IDs and markers. Verify both
  runtime fixtures, rejection of obsolete syntax and matching versions
  across the complete CLI/Worker/server workflow.
- [ ] D.4 Publish the single design cutover procedure through release/current
  docs, with before/after files, actual old/new read commands, backup and
  deployment links, stop/start ordering and unknown-outcome safeguards.
  Distinguish client and server machines, stage same-commit OS-specific
  artifacts before shutdown, and document server-side backup/restore and
  loss of post-backup records when restoring.
  Verify examples against executable help; do not use a missing Report as
  proof of failed creation or recommend new command IDs for recovery.
- [ ] D.5 Reconcile active normative specs and organize-cli-by-noun,
  discover-member-identity and wait-for-task-reports terminology.
  Preserve historical records and reserve task wait for its owner. Verify
  storage/protocol fixtures, generated bindings, strict OpenSpec and the
  workspace check. Merge C+D together only after the coherent candidate
  passes together with organize-cli-by-noun as one develop integration
  candidate; release the whole cutover in the same version. This change
  owns task create/close/cancel/reports; the layout change owns all other
  command rearrangements. Neither public surface lands separately.

## Workflow follow-up

- Stage B implementation is ready for review. A/B can land independently only
  with unchanged visible behavior; C/D and organize-cli-by-noun land together, never half-switched
  on develop. Preserve the daily-build workflow at every intermediate ref.
- Reconcile archive order without renaming historical change paths.

D.1 evidence: [public CLI mappings and verification](verification-cli.md).
This candidate preserves ID generation, task_defaults and Worker delivery text
for C/D.2/D.3 integration. D.1 completion does not authorize a standalone
public cutover or close the remaining stages.
