# TODO

## v0.0.2

v0.0.2 is published. See the
[release notes](docs/release/v0-0-2.md#post-release-verification) for post-release verification.

## v0.0.3

See the [v0.0.3 roadmap](docs/roadmap/v0-0-3.md) for deferred work, including
[repository shipping settings](docs/roadmap/v0-0-3.md#repository-shipping-policy),
[passcode pairing](docs/roadmap/v0-0-3.md#private-network-pairing), and
[Codex native delivery](docs/roadmap/v0-0-3.md#codex-native-delivery).

Integrate the proposal items below in order. The internal preparation in
the Task rename, stages A and B, can enter `develop` alongside the first
two items. Its public switch, stages C and D, enters together with the CLI
organization as one verified candidate, before dependent work. Before
releasing v0.0.3, the maintainer must use builds from `develop` in daily
work and confirm that the shipping workflow works in practice.

- [ ] Complete [publish-release-candidates](openspec/changes/publish-release-candidates/proposal.md).
  Close when numbered RCs are explicit opt-in prereleases, stable Homebrew and
  default/latest channels remain unchanged, partial publication is recoverable,
  and candidate records require daily-use acceptance plus tested upgrade and
  honest rollback limits. Preserve identify-prerelease-builds' dev guard.

- [ ] Complete [rename-assignment-to-task](openspec/changes/rename-assignment-to-task/proposal.md).
  Close when Task terminology, `--task`, public JSON/error names, and new
  Task IDs switch together while existing Ledger data, wire contracts,
  IDs, and committed retries remain readable and valid under the stated
  upgrade policy. Integrate C+D together with CLI organization below; keep
  every intermediate `develop` build usable.
- [ ] Complete [organize-cli-by-noun](openspec/changes/organize-cli-by-noun/proposal.md).
  Close when the noun/action command tree and Advanced help are available,
  removed forms fail normally, and launchers, container CMD, readiness
  probes, workflows, and current instructions use the new forms in the
  same integration candidate as the rename C+D.
- [ ] Complete the [pane-readiness follow-up in expose-formation-cli](openspec/changes/expose-formation-cli/tasks.md#4-explain-pane-readiness-in-v003)
  from `explain-unseatable-panes` (the original first-time seating item).
  Close when `azami pane list` distinguishes ready, pending, stale, and
  unknown observations and gives safe next steps, including completing a
  first agent turn when supported by the observed evidence.
- [ ] Complete [discover-member-identity](openspec/changes/discover-member-identity/proposal.md)
  (the original seated-agent identity item). Close when a seated agent can
  run `azami member current` without arguments or an Operator token to
  read its verified Run, Member, and Role, with explicit handling of zero
  or multiple seats and useful guidance after definitive Operator rejection.
- [ ] Complete the [required v0.0.3 selector-omission stage](openspec/changes/discover-member-identity/tasks.md#4-required-v003-second-stage-optional-member-selectors)
  of `discover-member-identity` after explicit discovery. Close when
  Member-mode commands can omit `--run` and/or `--as-member` for exactly
  one verified active seat, preserve supplied matching selectors, and
  stop safely on zero or multiple seats, mismatches, or failed verification.
  Dual-authority commands must preserve explicit Member-mode intent;
  missing Operator credentials must never switch actors.
- [ ] Complete Stage A of [seated-run-commands](openspec/changes/seated-run-commands/proposal.md).
  Close when active Members can intentionally read minimal pane inventory,
  the coordinator can use existing Member-authorized Run commands, and one
  `azami member add` seats four ready panes in existing vacant Roles while
  current Tasks and Deliveries remain unchanged. Reuse verified selector
  omission and pane-readiness guidance; never fall back to Operator tokens.
- [ ] After Stage A, complete Stage B of
  [seated-run-commands](openspec/changes/seated-run-commands/design.md#stage-b-additive-roles-after-stage-a).
  Allow explicit non-coordinator Roles to be added atomically
  with their seats in the same active Run. Close the general four-window
  expansion goal only when it also works without vacant predefined Roles,
  preserving current Tasks and versioned Ledger replay. Follow the maintainer direction
  in [proposed ADR 0011](docs/adr/0011-seated-run-authority.md).
- [ ] Complete [wait-for-task-reports](openspec/changes/wait-for-task-reports/proposal.md).
  Close when `azami task wait` uses explicit Run/Member selection, returns
  the first observed Result and reporting Member within a finite deadline,
  labels other targets unconfirmed, and preserves read failures without
  closing or cancelling Tasks.
- [ ] Complete [explain-cli-mistakes](openspec/changes/explain-cli-mistakes/proposal.md).
  Close when parser and credential mistakes give safe, specific next
  actions in Japanese, English, and JSON without echoing supplied values
  or revealing Run/Member existence. Keep page-token classification deferred.
- [ ] Complete [guide-seated-agents](openspec/changes/guide-seated-agents/proposal.md).
  Close when concise Task delivery guidance, the help footer, and the local
  display-only guide can ship independently without advertising unavailable
  commands; representative fresh Codex/Claude Code checks cover actual
  results rather than example text, blockers, and unavailable reporting.
- [ ] Complete [install-agent-skills](openspec/changes/install-agent-skills/proposal.md).
  Close when skills install/status/uninstall/show distribute both role skills
  to detected Claude Code/Codex without duplicate entries or lost local edits,
  expose outdated revisions, share canonical bodies with the display guide,
  and pass seated role-selection/workflow and outside-Run non-activation checks.
- [ ] Show that a foreground Worker is running: [show-worker-running](openspec/changes/show-worker-running/proposal.md).
  Close when `azami worker`
  reports on a terminal that it is connected and must stay open, reports
  a lost and restored connection, and keeps its diagnostic log events
  unchanged.
- [ ] Isolate Worker diagnostic writes from transport progress. Synchronous stderr
  writes can stall Delivery, heartbeat, reconnect, and shutdown when a terminal
  or pipe stops draining, a filesystem stalls, or another writer holds stderr's
  lock. A local service log file avoids reader backpressure but not stalled I/O.
  Close when a bounded diagnostic path defines overflow and failure behavior,
  preserves diagnostic content/schema and ordering under normal operation, and
  disposable blocked-sink tests prove transport progress and bounded shutdown
  without waiting indefinitely for the writer. Keep optional foreground notices
  separate from this follow-up.
- [ ] Complete the server stage of [autostart-services](openspec/changes/autostart-services/proposal.md).
  Close when server install/status/restart/uninstall manage an owned systemd
  user unit with linger or non-root macOS LaunchDaemon that starts after
  reboot without login, preserve config/Ledger/credentials, handle
  failed startup without loops, and verify graceful stop and build identity
  after a daily binary replacement. Ship independently of Worker support;
  include Linux self-linger authorization, macOS limited administrator steps,
  --at-login fallback, and explicit boot/login status in this stage.
- [ ] Complete the Worker stage of [autostart-services](openspec/changes/autostart-services/proposal.md).
  Close when Worker install/status/restart/uninstall reuse the service lifecycle,
  reconnect after user-session startup without manual environment exports,
  preserve credentials and receipt state, and the getting-started guide
  covers setup, logs and removal on Linux and macOS.
- [ ] Replace the `HOMEBREW_TAP_TOKEN` used by the
  [Homebrew update workflow](.github/workflows/homebrew-bump.yml) with a
  GitHub App or a deploy key. Close before the current token expires on
  2027-12-13, when a release updates the tap with the new credential.
- [ ] Measure each stage of Codex Delivery. Close when the
  [deferred measurement](docs/experiments/decisions/defer-codex-delivery-stage-measurement.md)
  meets its revisit conditions and its decision is updated with the
  stage results.
- [ ] Complete the [Phase 1 acceptance Run](docs/adr/0007-phase-1-scope-and-central-server.md#phase-1-acceptance)
  across three Nodes and two clients. Close when the
  [remaining acceptance task](openspec/changes/establish-formation-run-lifecycle/tasks.md#5-phase-1-acceptance)
  is checked.
- [ ] When v0.0.3 is released, remove the link to the
  [v0.0.3 release preview](docs/release/v0-0-3.md) from the
  [v0.0.2 release notes](docs/release/v0-0-2.md#known-limitations).
