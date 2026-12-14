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
- [ ] Explain two refusals in place: a follow-on `team create` with another
  Formation (say it must use the source Team's Formation) and a Task ID
  without the `task:` prefix. Close when each error names the fix.
- [ ] Let the maintainer's dotfiles distribute hooks and skills through
  `azami hooks install` and `azami skills install`. Close when the dev Codex
  config with `[[skills.config]]` installs cleanly.

### Stage 2 CLI (one at a time after daily use)

[rename-run-to-team](openspec/changes/rename-run-to-team/design.md) owns the
command table. Each goes through research, need reviews, design and reviews.

- [ ] Ship, one at a time: team names (`team create NAME`, `team rename`),
  machine names (`worker join --name`, `worker rename`), `task create --title`,
  and `message write/read` across Teams. Close when all four are in daily use.

### Finish shipped changes

- [ ] Archive the changes shipped since v0.0.2 (Stage 1, help, status rows,
  cancellation, recovery, reader shutdown, seats, discovery, skills). Close
  when each task list matches the code and real-agent checks are recorded.
- [ ] Land Worker diagnostic isolation. Close when a blocked diagnostic sink cannot stall Delivery, heartbeat,
  reconnect or shutdown.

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

- [ ] Enforce reserved Member IDs (`self`, `coordinator`) at the server after
  auditing historical IDs and older clients.
- [ ] Design identity verification for retries from historical seats. Close
  when a retry after the source Team ends can prove its original actor.
- [ ] Finish Stage B acceptance for
  [seated-run-commands](openspec/changes/seated-run-commands/tasks.md#5-stage-b-after-stage-a):
  `member add --new-role` is implemented; run the PostgreSQL retry and
  older-CLI read checks and one native-provider delivery to an added Role.
- [ ] Complete [guide-seated-agents](openspec/changes/guide-seated-agents/proposal.md)
  or close it if Stage 1 help and skills already cover its goal.
- [ ] Decide whether a slow database COMMIT should stop the server. Shutdown
  reasons are now visible; close when need reviews decide on lease renewal.
- [ ] Automate the [help discovery trial](docs/experiments/cli/help-discovery-trial.md)
  with isolated fresh Codex and Claude Code sessions. Close when one command
  runs it within the recorded budget.
- [ ] Build the Herdr plugin after daily use shows it is needed: the
  [Formation picker](openspec/changes/add-herdr-formation-picker/proposal.md)
  and pane labels `TEAM|MEMBER|TITLE` for panes azami seated.
- [ ] Finish [service autostart](openspec/changes/autostart-services/tasks.md):
  real Linux session acceptance, then Linux and macOS server services.
- [ ] Measure each stage of Codex Delivery when the
  [deferred measurement](docs/experiments/decisions/defer-codex-delivery-stage-measurement.md)
  meets its revisit conditions.
- [ ] Complete the [Phase 1 acceptance Team](docs/adr/0007-phase-1-scope-and-central-server.md#phase-1-acceptance)
  across three Nodes and two clients.
- [ ] Decide on `azami doctor` after Stage 2. Close when a need review
  accepts or rejects it.

### At release

- [ ] Remove the [v0.0.3 release preview](docs/release/v0-0-3.md) link from
  the [v0.0.2 release notes](docs/release/v0-0-2.md#known-limitations).
