# Tasks

## 1. Discover seats through the existing authority boundary

- [x] 1.1 Add the capability-gated Worker discovery request/response and
  shared client read; regenerate committed bindings and verify generated
  output and old-peer capability rejection. Document the additive API in
  the protocol/authentication reference.
- [ ] 1.2 Add active-seat lookup through application/storage interfaces
  and enforce authenticated Node, current observation, generation and
  binding checks around the read. Test zero/multiple matches, ended Runs,
  wrong Node, stale observations, replacement during lookup and complete
  results on SQLite and PostgreSQL; preserve stored data without migration.
  Implementation and SQLite coverage are complete; PostgreSQL execution against
  an explicitly disposable database remains outstanding.
- [x] 1.3 Compose existing provider observation, origin pinning and Worker
  credentials with discovery and a final local recheck. Test selected panes
  without matching observation evidence and selection of another real pane
  within the trusted OS user, duplicate/absent panes, replacement,
  revoked credentials, bounded failure and absence of credential output;
  document that discovery is point-in-time rather than command authority.

## 2. Expose explicit identity and static recovery guidance

- [x] 2.1 Add `member current` to clap without command arguments, coordinating
  placement with organize-cli-by-noun. Implement sorted Run/Member/Role
  output and per-seat Member status next commands; test parsing, quoting,
  zero/one/multiple seats, empty-result recovery, failures, old peers,
  redaction and English/Japanese output. Document the explicit workflow.
- [ ] 2.2 Put the static `azami member current` next command first and once for
  definitive Operator authentication/actor rejections, including pane list
  and commands without Member forms. Test preserved code/exit/retry/message
  and the relative order of remaining next commands after that hint, with no
  duplicate hint, allowing only credential provenance wording
  owned by explain-cli-mistakes, with zero additional provider/Worker/server
  calls. Update failure guidance documentation.
- [ ] 2.3 Verify that Member invocations, uncertain outcomes and other
  failure codes retain unchanged diagnostics except for definitive Member
  binding-rejection guidance owned by explain-cli-mistakes. Verify the
  exception preserves opaque rejection and deduplicates hints without
  communication or actor switching; test that explicit member current failure stays separate
  from the preceding rejected command.

## 3. Verify the explicit workflow

- [ ] 3.1 Exercise the executable without an Operator token from a verified
  pane: receive the static hint, invoke member current and use a returned
  per-seat status command; cover replacement and Run termination before
  the subsequent command, and validate command spelling against clap.
- [ ] 3.2 Run strict OpenSpec validation, relevant executable and protocol
  checks, and the workspace check before pushing; report failures and skips
  and SQLite/PostgreSQL outcomes separately for the storage read coverage.

## 4. Required v0.0.3 second stage: optional Member selectors

This required v0.0.3 stage follows the explicit workflow; it is not rejection recovery. Selector omission is optional for callers, not optional release scope.

- [x] 4.1 Agree the explicit Member-mode syntax for dual-authority commands
  with organize-cli-by-noun before implementation. Record the command
  matrix and second-stage spec scenarios, and verify they never reinterpret
  missing Operator credentials as a request to change actors.
- [x] 4.2 Allow omitted --run and/or --as-member in Member-mode commands;
  fill only from one verified active seat matching the supplied selectors
  and preserve supplied IDs. Test zero/multiple seats, partial-selector mismatch and discovery
  failures stop before dispatch with typed actionable diagnostics; fully
  explicit selectors must retain their current verification behavior.
- [x] 4.3 Keep normal Member credential exchange and current-authority
  checks after inference. Test session replacement and Run end before
  dispatch, document omitted-selector examples and ambiguity recovery,
  and run the relevant CLI and workspace checks before shipping this stage.
