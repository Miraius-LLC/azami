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

- [ ] Stage 1: cutover policy and documentation are complete. Implement the startup guard
  for unknown existing Ledgers (`guard-ledger-startup`). Close when the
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

- [ ] Finish Do 6, 8 and 9 in the
  [consolidated decisions](docs/research/error-explanations-2026-12-15.md#do-in-order).
  Close when each refusal says what happened, why, and what to do next.

### Database round trips

- [ ] Pre-register and measure time per round trip and TLS reconnects, then try
  warm pools, keeping fences and commits. Close when results, decisions and
  adopted changes are on develop.

### Updates without manual work

- [ ] Replace the server during normal work without anyone noticing
  ([trial](docs/experiments/server/README.md)). Close when a replacement under
  load completes with no failed command, no missing or duplicate effect and no
  manual step, including over TLS, and the fallback build is verified.
- [ ] Deliver automatic updates by default ([converge-local-installations](openspec/changes/converge-local-installations/tasks.md)
  stages 2–3). Close when a stable upgrade switches the live Worker, hooks
  and skills without user commands and passes acceptance with matching builds.
  Verify a clear refusal when an unsupported peer connects.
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
- [ ] Run the two drafted slow-test trials in the shared queue (review Do 9).
  Close when both decisions are recorded in the experiment index.
- [ ] Decide on `azami doctor` after Stage 2. Close when a need review
  accepts or rejects it.

### At release

- [ ] Remove the [v0.0.3 release preview](docs/release/v0-0-3.md) link from
  the [v0.0.2 release notes](docs/release/v0-0-2.md#known-limitations).
