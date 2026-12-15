# TODO

Each item is one goal with its close condition. Remove an item when it
closes; keep evidence in the linked change, review or experiment record.

## v0.0.3

Release v0.0.3 after the maintainer uses `develop` builds in daily work.
The [v0.0.3 roadmap](docs/roadmap/v0-0-3.md) holds the longer-term plan.

### Daily use

- [ ] Use the Stage 1 CLI daily in three repositories at once. Close when a
  working day needs no workaround outside azami and every stumble found is
  either fixed or listed here as its own goal.

### Stage 2 CLI and Herdr plugin

[rename-run-to-team](openspec/changes/rename-run-to-team/design.md) owns the
command table. Each goes through research, need reviews, design and reviews.

- [ ] Ship, one at a time and in this order: team names (`team create NAME`,
  `team rename`), cross-Team `message write/read`, `task create --title`, then
  machine names (`worker join --name`, `worker rename`). Close when all are in daily use.
- [ ] Build the Herdr plugin after the first three: the
  [Formation picker](openspec/changes/add-herdr-formation-picker/proposal.md)
  and pane labels `TEAM|MEMBER|TITLE` for panes azami seated.

### Finish shipped changes

- [ ] Archive the changes shipped since v0.0.2 (Stage 1, help, status rows,
  cancellation, recovery, reader shutdown, seats, discovery, skills). Close
  when each task list matches the code and real-agent checks are recorded.

### Compatibility cleanup

v0.0.3 starts with a fresh Ledger and matching builds; backward
compatibility waits until azami matures. Do these in order
([need reviews](docs/reviews/), `compat-cleanup-need-member-2.md` and `-member-6.md`).

- [ ] Stage 1: align the rules and cutover documents, and guard startup
  against an unknown existing Ledger (`guard-ledger-startup`). Close when the
  guard ships and no existing database is ever emptied on startup.
- [ ] Stage 2: remove release-only v0.0.2 fixtures and tests and old-peer
  branches; refuse unsupported peers with a typed reason. Close when no check
  depends on a v0.0.2 binary or Ledger.
- [ ] Stage 3: prune old stored write formats and migration compatibility
  policy beyond the retained development Ledgers. Close when SQLite and
  PostgreSQL pass from fresh and from each retained development Ledger.

### Dependencies

- [ ] Move credential storage from keyring 3.6 to 4.x without migrating stored
  credentials; users enroll again after upgrading to v0.0.3. Close when
  enrollment and restart pass on macOS and Linux and the upgrade guide
  explains the new enrollment.

### Error explanations

- [ ] Finish Do 5–11 and 14–16 in the
  [consolidated decisions](docs/research/error-explanations-2026-12-15.md#do-in-order).
  Close when each refusal says what happened, why, and what to do next.
- [ ] `worker pairing` names the rejected input: the Operator token read from
  stdin, flagging `op://` references, instead of a generic Client or Worker
  credential and a `worker join --help` hint.
- [ ] `team list` and other seat-scoped reads from an unseated terminal say
  the terminal is not a seated window and offer `--operator`, instead of
  pointing at Worker and session binding.

### Database round trips

- [ ] Shorten command round trips in order: the shared command entry (frequent
  commands; admit inside the write transaction), then `task wait` batch reads.
  Close when counts meet the design budgets, with before/after in CHANGELOG.

### Updates without manual work

- [ ] Deliver automatic updates by default ([converge-local-installations](openspec/changes/converge-local-installations/tasks.md)
  stages 2–3). Close when a stable upgrade switches the live Worker, hooks
  and skills without user commands and passes mixed-version acceptance.
- [ ] Complete [publish-release-candidates](openspec/changes/publish-release-candidates/proposal.md).
  Close when numbered RCs publish as opt-in prereleases and stable channels
  stay unchanged.
- [ ] Verify the Homebrew tap GitHub App on the next stable release, then
  revoke `HOMEBREW_TAP_TOKEN` and delete the unused deploy key. Close before
  2027-12-13.

### Design and acceptance

- [ ] Design identity verification for retries from historical seats. Close
  when a retry after the source Team ends can prove its original actor.
- [ ] Finish Stage B acceptance for
  [seated-run-commands](openspec/changes/seated-run-commands/tasks.md#5-stage-b-after-stage-a):
  the PostgreSQL retry and previous-CLI read checks passed. Run
  [one native Delivery to an added Role](docs/reviews/stage-b-seated-team-acceptance.md#one-live-native-delivery).
- [ ] Complete [guide-seated-agents](openspec/changes/guide-seated-agents/tasks.md)
  with fresh Codex and Claude Code acceptance. Close after the live help use,
  second distinct Task and post-compaction checks in 5.01 ([review](docs/reviews/guide-seated-agents.md)).
- [ ] Automate the [help discovery trial](docs/experiments/cli/help-discovery-trial.md)
  with isolated fresh Codex and Claude Code sessions. Close when one command
  runs it within the recorded budget.
- [ ] Finish [service autostart](openspec/changes/autostart-services/tasks.md):
  real Linux session acceptance, then Linux and macOS server services.
- [ ] Measure each stage of Codex Delivery when the
  [deferred measurement](docs/experiments/decisions/defer-codex-delivery-stage-measurement.md)
  meets its revisit conditions.
- [ ] Complete the [Phase 1 acceptance Team](docs/adr/0007-phase-1-scope-and-central-server.md#phase-1-acceptance)
  across three Nodes and two clients.
- [ ] Close a Task that has a Result but no Receipt through an existing
  recovery path ([review](docs/research/whole-system-review-2026-12-15.md#do-in-order) Do 3).
  Close when receipt intake failures are distinguishable in diagnostics.
- [ ] Record why every withheld delivery waits (review Do 4). Close when a
  native route timeout records a deferral reason and a transient foreground
  change cannot block safe recovery for good.
- [ ] Keep Worker cutover free of reservations held by closed Tasks (review
  Do 5). Close when a cutover proceeds with only closed Tasks reserved.
- [ ] Stop `task wait` from rereading consumed history (review Do 6). Close
  when a long Team wait reads each page once and keeps its idle backoff.
- [ ] Record a CI baseline experiment from existing runs (review Do 8). Close
  when per-step times, cache use and local queue time are recorded apart.
- [ ] Cut database round trips: pre-register and measure trips, time per trip
  and TLS reconnects, then try fewer trips and warm pools, keeping fences and
  commits. Close when results, decisions and adopted changes are on develop.
- [ ] Run the two drafted slow-test trials in the shared queue (review Do 9).
  Close when both decisions are recorded in the experiment index.
- [ ] Decide on `azami doctor` after Stage 2. Close when a need review
  accepts or rejects it.

### At release

- [ ] Remove the [v0.0.3 release preview](docs/release/v0-0-3.md) link from
  the [v0.0.2 release notes](docs/release/v0-0-2.md#known-limitations).
