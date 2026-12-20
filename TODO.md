# TODO

Each item is one goal with its close condition. Remove an item when it
closes and keep evidence in the linked change, review, or experiment.

## Talk without effort

This comes before every release item. Release scope and dates are undecided.

- [ ] Coordinators and Members receive Messages, Tasks, and Reports with
  their whole body, at once, without looking for them. Close when a full
  working day passes across repositories and machines with no resend, poll,
  or manual check. [Direct delivery](openspec/changes/deliver-directly/tasks.md)
- [ ] A sender learns about non-delivery without asking. Close when every
  failure case in the [direct delivery spec](openspec/changes/deliver-directly/specs/direct-delivery/spec.md)
  passes in an installed environment.
- [ ] A seat keeps working after its agent restarts or its conversation
  changes. Close when nobody has to bind a seat again in those cases.
- [ ] One command seats several windows, names the resulting Members, and
  gives each its first Task. Windows that are not ready receive it when they are.
- [ ] A coordinator learns when a Member stops without a Report.

## v0.0.3

On hold. The [release roadmap](docs/roadmap/v0-0-3.md) gives the scope and order.

### Completion criteria

1. [ ] Create a named Team from a verified, unseated pane on an enrolled
   machine. Close when the [first-run flow](docs/getting-started.md) works
   without an Operator token, a server URL override, or re-enrollment.
2. [ ] Finish a Task across machines. Close when a coordinator sends work,
   reads the Result, and closes the Task, with the matching Delivery and
   Receipt visible. Use the [cross-machine acceptance procedure](docs/adr/0007-phase-1-scope-and-central-server.md#phase-1-acceptance)
   for eligible native routes. Manual Task listing and Results through
   owned Codex have passed in isolated checks on Windows, macOS, and Linux.
   The macOS Antigravity workflow, stock Codex migration, and installed
   Windows acceptance remain in the release work below.
3. [ ] Replace the Server and the live Worker separately during normal work.
   Close when the [Server replacement trial](docs/experiments/server/develop-server-swap.md)
   and [Worker activation and recovery checks](openspec/changes/converge-local-installations/tasks.md#2-stage-2-activation-and-recovery)
   show no failed command, missing or duplicate effect, or manual recovery.
   Include TLS, a verified Server fallback build, and Worker Receipt continuity.
   For owned Members, normal Worker replacement must preserve verified
   ownership without reseating. Test and record lost-continuity recovery
   separately from acceptance.
4. [ ] Close when people complete a full working day across repositories
   and machines without workarounds after the release Ledger schema and
   terminal plugin boundary are fixed and the release cutover is complete.
   Record the outcome on that build and Ledger.
5. [ ] Run the complete Azami workflow without Herdr. Close when a build
   that excludes the Herdr plugin creates a Team, seats a coordinator and a
   Member, and finishes a Task from the CLI, and the workspace check rejects
   Herdr-specific names in the core.
   [Terminal boundary tasks](openspec/changes/isolate-terminal-host-boundary/tasks.md)

### Release work

- [ ] Finish Windows acceptance for a standard user. Verify a complete
  session with public TLS roots and that signing out and back in preserves
  the Node. Run the installed Member workflow, upgrade, and uninstall checks
  on the exact package to publish through WinGet.
  [Windows Worker checks](openspec/changes/support-native-windows-worker/tasks.md) · [ADR 0016](docs/adr/0016-native-windows-worker.md)
- [ ] Close when a macOS Antigravity Member can list Tasks and submit a Result from an Azami-owned conversation.
  [Antigravity checks](openspec/changes/support-antigravity-manual-members/tasks.md) · [Owned Member checks](openspec/changes/own-member-sessions/tasks.md)
- [ ] Qualify [automatic Task Delivery to owned Codex](openspec/changes/deliver-tasks-to-owned-codex/tasks.md)
  in installed environments on Linux, macOS and Windows. The automatic
  route is integrated on Linux and macOS. Windows remains manual until
  qualified. Close when the first Task starts a turn without a human
  prompt and produces one correlated Receipt, and an uncertain attempt
  cannot send input twice.
- [ ] Qualify [owned Codex workflow parity](openspec/changes/deliver-tasks-to-owned-codex/tasks.md#3-stage-b-qualify-workflow-parity).
  Close when a Member can ask and receive an answer on the same Task,
  cancellation reasons stay visible, and restart preserves safe recovery.
- [ ] Retire stock Codex seating within the approved role scope after
  both owned Codex Delivery stages pass, the coordinator migration is
  qualified, and the capability transition and release guidance are ready.
  [Owned Member stage 3](openspec/changes/own-member-sessions/tasks.md#3-retire-the-stock-codex-path-and-qualify-the-release) · [ADR 0017](docs/adr/0017-own-member-sessions.md)
- [ ] Close when reoffer, Message notice and recovery scans use fewer
  repeated reads on the current Ledger with equivalent results on SQLite
  and PostgreSQL. See the [release order](docs/roadmap/v0-0-3.md#ledger-work-and-cutover).
- [ ] Close when the separate Delivery evidence table meets the recorded
  read target, write limits and restore checks on isolated fresh Ledgers
  on both backends, or the decision to ship the verified single-table
  schema is recorded.
- [ ] Close when one [fresh-Ledger release cutover](docs/operations/upgrade-v0-0-3.md)
  verifies the chosen destination, a matching-build restore, matching
  Server, Worker and CLI builds, and code enrollment on the new origin.
- [ ] Close when the [local compatibility cleanup](docs/reviews/compat-cleanup-stage-2-plan.md#retain-and-why) can retire old Delivery markers, managed Worker host/child protocols, hook execution, and service definitions after draining old Workers and pending Receipts.
- [ ] Close when existing unversioned global TOML is migrated with the same effective settings and unmigrated files receive an actionable diagnostic. See [configuration migration](docs/configuration.md#migrate-unversioned-global-toml).
- [ ] Close when v0.0.3 ships stock Claude Code seats with the documented [conversation-switch limits](openspec/changes/fence-claude-conversation-attachments/design.md) and recovery steps.

## Later releases

- [ ] Close when measurements of the v0.0.3 Ledger support a later-release
  decision on incremental replay that reads only changes since a prior read.
- [ ] Close when the v0.0.3 stable tag becomes the plugin compatibility baseline and the temporary [comparison override](docs/release.md) is removed.

- [ ] Track zbus 6 support in the Linux Secret Service provider. Close when the provider moves to zbus 6 and the three RustSec ignores can be removed.
- [ ] Record live acceptance for `azami setup` and approval-code registration
  against a Server on a different machine. On macOS, verify combined
  registration stores the Operator credential in the native Keychain and
  installs the Worker service under launchd. On Linux, verify Worker service
  installation in a live systemd user session. Close when these checks, an
  upgrade between two packaged builds, and a person completing the flow on
  a new machine all succeed without manual recovery.
- [ ] Revisit automatic seat moves for Claude Code background sessions when
  a provider can prove their terminal attachment.
- [ ] Restart an exited Codex pane from outside. Close when Codex matches
  `member restart --fresh` for Claude Code without pane input.
- [ ] Report the Herdr popup border gap with wide characters upstream.
  Close when Herdr fixes it or the report is answered.
- [ ] Finish the remaining [all-open Task wait measurements](openspec/changes/wait-for-all-open-task-reports/tasks.md)
  on a live deployment.
- [ ] Revisit Task titles, Worker rename, and selection by machine name in
  the [later command design](openspec/changes/rename-run-to-team/design.md#stage-2-retained-design-constraints).
- [ ] Revisit [release candidates](openspec/changes/publish-release-candidates/proposal.md).
  Numbered RCs must remain opt-in and leave stable channels unchanged.
- [ ] Review the need for doctor and remaining CLI completion. Revisit the
  [first-run setup](docs/architecture/agent-and-shell-integration.md#first-run-setup)
  after the basic flow has settled.
- [ ] Revisit [additional metrics](docs/architecture/metrics.md) and
  [monitoring views](docs/architecture/web-ui-and-monitoring.md) when daily
  work exposes a need.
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
