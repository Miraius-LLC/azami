# TODO

Each item is one goal with its close condition. Remove an item when it
closes and keep evidence in the linked change, review, or experiment.

## v0.0.3

The [release roadmap](docs/roadmap/v0-0-3.md) gives the scope and order.

### Completion criteria

1. [ ] Create a named Team from a verified, unseated pane on an enrolled
   machine. Close when the [first-run flow](docs/getting-started.md) works
   without an Operator token, a server URL override, or re-enrollment.
2. [ ] Finish a Task across machines. Close when a coordinator sends work,
   reads the Result, and closes the Task, with the matching Delivery and
   Receipt visible. Use the [cross-machine acceptance procedure](docs/adr/0007-phase-1-scope-and-central-server.md#phase-1-acceptance)
   for the supported native routes.
3. [ ] Replace the Server and the live Worker separately during normal work.
   Close when the [Server replacement trial](docs/experiments/server/develop-server-swap.md)
   and [Worker activation and recovery checks](openspec/changes/converge-local-installations/tasks.md#2-stage-2-activation-and-recovery)
   show no failed command, missing or duplicate effect, or manual recovery.
   Include TLS, a verified Server fallback build, and Worker Receipt continuity.
4. [ ] Run one full working day across repositories and machines. Close when
   people use the Azami workflow without workarounds and record the outcome.
   Record any issue that prevented completing the day.

## Later releases

- [ ] Record live acceptance for `azami setup` and approval-code registration
  against a Server on a different machine. On macOS, verify combined
  registration stores the Operator credential in the native Keychain and
  installs the Worker service under launchd. On Linux, verify Worker service
  installation in a live systemd user session. Close when these checks, an
  upgrade between two packaged builds, and a person completing the flow on
  a new machine all succeed without manual recovery.
- [ ] Retire legacy pairing input in two releases. Release N makes approval
  codes the default and keeps issuing and redeeming pairing input. Remove the
  legacy path in N+1 after the Server, Workers, and CLIs have upgraded and
  unused inputs have expired or been revoked. Follow
  [ADR 0003](docs/adr/0003-protocol-transport-and-auth.md#rpc-and-request-retirement).
- [ ] Measure the shared test RAM disk for SQLite-heavy checks on macOS.
  Close when an A/A baseline and the before-and-after comparison are recorded
  in [experiments](docs/experiments/README.md) with an adoption decision.
  Machines without the tool and CI keep using the current disk.
- [ ] Finish shortening references. Close when the remaining Command ID
  lookups and Delivery markers support short references. See the
  [command length survey](docs/research/command-length.md).
- [ ] Retire legacy `member rebind` targets in two releases. In release N,
  issue eight-digit references and keep accepting coordinator `rebind-v1-…`
  and Operator `rebind-owner-v1-…` targets. After the Server, Workers, and
  all CLIs have upgraded to N, remove the legacy target formats in N+1.
  Verify that successful recoveries can still be reconciled by Command ID.
  Follow [ADR 0003](docs/adr/0003-protocol-transport-and-auth.md#rpc-and-request-retirement).
- [ ] Allow more commands to infer an omitted target when only one
  authorized target fits the command, such as your own seat, the latest
  item, or the only open item.
- [ ] Revisit automatic seat moves for Claude Code background sessions when
  a provider can prove their terminal attachment.
- [ ] Restart an exited Codex pane from outside. Close when Codex matches
  `member restart --fresh` for Claude Code without pane input.
- [ ] Verify `operator save` from a normal macOS login terminal. An isolated
  Keychain covers creation and replacement, and refusal diagnostics identify
  the stage, OSStatus, and reason. Close after saving and selecting the
  credential from the Operator's normal terminal.
- [ ] Report the Herdr popup border gap with wide characters upstream.
  Close when Herdr fixes it or the report is answered.
- [ ] Seat a fresh Codex pane without pane input. Close when the first turn
  can start through a native route. See [Codex fresh seats](docs/research/codex-fresh-seat.md).
- [ ] Finish the remaining [all-open Task wait measurements](openspec/changes/wait-for-all-open-task-reports/tasks.md)
  on a live deployment.
- [ ] Revisit the proposed Task title and machine name commands in the
  [command table](openspec/changes/rename-run-to-team/design.md).
- [ ] Revisit [release candidates](openspec/changes/publish-release-candidates/proposal.md).
  Numbered RCs must remain opt-in and leave stable channels unchanged.
- [ ] Review the need for doctor and remaining CLI completion. Revisit the
  [first-run setup](docs/architecture/agent-and-shell-integration.md#first-run-setup)
  after the basic flow has settled.
- [ ] Revisit [additional metrics](docs/architecture/metrics.md) and
  [monitoring views](docs/architecture/web-ui-and-monitoring.md) when daily
  work exposes a need.
- [ ] Remove legacy compatibility paths after checking that supported development
  Ledgers reopen and replay on SQLite and PostgreSQL. Cover release-only
  fixtures, support for older clients and Workers, and obsolete stored
  formats in the [cleanup plan](docs/reviews/compat-cleanup-stage-2-plan.md)
  and [Ledger reuse decision](docs/adr/0013-fresh-ledger-release-cutover.md).
- [ ] Verify the [keyring 4 cutover](openspec/changes/use-keyring-4/tasks.md)
  with the hosted macOS Keychain check and Worker enrollment and restart
  on macOS and Linux.
- [ ] Revisit how users obtain updates and which local components update together
  after verifying live Worker replacement. See
  [local installation updates](openspec/changes/converge-local-installations/tasks.md).
- [ ] Update managed hooks and skills automatically when a stable Azami build
  is upgraded. Close when they match the installed build without user commands.
- [ ] Verify [Homebrew publication with GitHub App authentication](docs/release.md#switch-homebrew-tap-authentication-to-a-github-app)
  on the next stable release, then retire the legacy publisher credential.
- [ ] Verify [service autostart](openspec/changes/autostart-services/tasks.md)
  on a real Linux session, then revisit Linux and macOS Server services.
- [ ] Verify historical-seat retries after the source Team ends. Close when
  a retry can prove its original actor.
- [ ] Finish the remaining [Delivery to an added Role](docs/reviews/stage-b-seated-team-acceptance.md#one-live-native-delivery)
  and [seated agent acceptance](openspec/changes/guide-seated-agents/tasks.md).
- [ ] Revisit pane labels for seated Members after the picker is in use.
- [ ] Revisit standalone [Formation measurements](openspec/changes/measure-formation-workflow/tasks.md)
  and [Codex Delivery timing](docs/experiments/decisions/defer-codex-delivery-stage-measurement.md)
  when their recorded revisit conditions apply.
- [ ] Measure [database round trips, TLS reconnects, and warm pools](docs/experiments/storage/postgres-cli-round-trips.md). Close when the results, adoption decisions, and any adopted changes are on `develop`.
- [ ] Automate the [help discovery trial](docs/experiments/cli/help-discovery-trial.md)
  when fresh Codex and Claude Code sessions can run within the recorded budget.
- [ ] Verify [Team operations and Message delivery across three enrolled Nodes](docs/adr/0007-phase-1-scope-and-central-server.md#phase-1-acceptance).
- [ ] Archive shipped OpenSpec changes after their task lists and live
  acceptance evidence match what shipped.

Repositories and their tools own CI, check queues, integration, and shipping.
See [ADR 0014](docs/adr/0014-keep-checks-and-shipping-outside-core.md) and the
[maintainer release guide](docs/release.md) for their respective boundaries.
