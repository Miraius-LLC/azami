# TODO

## v0.0.2

v0.0.2 is published. See the
[release notes](docs/release/v0-0-2.md#post-release-verification) for post-release verification.

## v0.0.3

See the [v0.0.3 roadmap](docs/roadmap/v0-0-3.md) for deferred work, including
[repository shipping settings](docs/roadmap/v0-0-3.md#repository-shipping-policy),
[passcode pairing](docs/roadmap/v0-0-3.md#private-network-pairing), and
[Codex native delivery](docs/roadmap/v0-0-3.md#codex-native-delivery).

Before releasing v0.0.3, the maintainer must use builds from `develop` in
daily work and confirm the shipping workflow in practice. The coordinated
Task/CLI cutover and explicit Member discovery are implemented; remaining
work and acceptance checks are listed below.

- [ ] Complete [publish-release-candidates](openspec/changes/publish-release-candidates/proposal.md).
  Close when numbered RCs are explicit opt-in prereleases, stable Homebrew and
  default/latest channels remain unchanged, partial publication is recoverable,
  and candidate records require daily-use acceptance plus tested upgrade and
  honest rollback limits. Preserve identify-prerelease-builds' dev guard.

- [ ] Finish [Member discovery acceptance and rejection guidance](openspec/changes/discover-member-identity/tasks.md).
  Explicit `member current` is implemented. Add the static Operator rejection
  hint without communication, verify unchanged uncertain/Member failures, and
  exercise discovery followed by status from a verified pane, including Run
  end/replacement. Run the outstanding disposable PostgreSQL discovery checks.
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
- [ ] Complete [guide-seated-agents](openspec/changes/guide-seated-agents/proposal.md).
  Close when concise Task delivery guidance, the help footer, and the local
  display-only guide can ship independently without advertising unavailable
  commands; representative fresh Codex/Claude Code checks cover actual
  results rather than example text, blockers, and unavailable reporting.
- [ ] Finish [agent skill workflow acceptance](openspec/changes/install-agent-skills/tasks.md#3-workflow-acceptance-and-verification).
  Install/status/uninstall/show and canonical role bodies are implemented.
  In disposable Codex/Claude Code environments, verify role discovery and
  explicit activation, outside-Run non-activation, end-to-end seated work,
  second-Task scope refresh and post-compaction behavior. Record unavailable
  compaction checks as unexecuted, not passed.
- [ ] Isolate Worker diagnostic writes from transport progress. Synchronous stderr
  writes can stall Delivery, heartbeat, reconnect, and shutdown when a terminal
  or pipe stops draining, a filesystem stalls, or another writer holds stderr's
  lock. A local service log file avoids reader backpressure but not stalled I/O.
  Close when a bounded diagnostic path defines overflow and failure behavior,
  preserves diagnostic content/schema and ordering under normal operation, and
  disposable blocked-sink tests prove transport progress and bounded shutdown
  without waiting indefinitely for the writer. Keep optional foreground notices
  separate from this follow-up.
- Seat restoration: do not implement now. In the maintainer-reported reboot
  on 2026-12-14 at 16:01 JST, the Worker started automatically after 9 seconds;
  Herdr 0.9.5 restored pane IDs, labels and conversations, preserving all nine
  seats. All eight recipients received work and replied. Recovery when a
  conversation does not reopen remains unverified.
  Seat identity depends on Node, pane and session, not the label alone.
  If the coordinator loses that binding, its pane alone cannot restore it.
- [ ] Consider a diagnostic command such as `azami doctor` in future;
  no implementation is planned now.
- [ ] Make Task cancellation visible in the recipient's pane. In the
  maintainer-reported session on 2026-12-14, two Members stopped on questions
  about canceled work without receiving its cancellation.
- [ ] Address deferred Delivery recovery: fixing the Worker and reconnecting
  does not revive an already deferred Delivery. See the
  [code investigation](docs/reviews/worker-service-path.md#deferred-delivery-investigation-no-implementation);
  this is distinct from the implemented recovery of pending Deliveries. On 2026-12-14, creating seven Tasks at once
  deferred two with `worker_at_capacity`; they were noticed only by looking at
  the panes.
- [ ] Research whether a slow database COMMIT should stop the server. On
  2026-12-14 a ~20 s COMMIT let the ledger reader lease (30 s,
  [event registry](packages/storage/src/ledger/event_registry.rs)) expire and
  the server exited; the container restart brought it back in ~10 s. The cause
  was slow storage on the database host, not more writes from azami. Close when
  research and need reviews decide whether lease renewal should ride out slow
  commits, and whether the exit status distinguishes this failure.
- [ ] When building the Herdr plugin, provide the
  [Formation picker](openspec/changes/add-herdr-formation-picker/proposal.md)
  and rename seated panes automatically: `TEAM|coordinator` for the
  coordinator and `TEAM|MEMBER` (for example `docs|member-1`) for others,
  using the team name chosen at `team start`. Seat identity is the Node, pane
  ID and agent session, not the label, so renaming after seating keeps seats.
  Never rename panes that azami did not seat, and keep showing the old label
  if a rename fails. If possible, also show the Member's current Task title,
  for example `TEAM|member-1|Update TODO`. The coordinator gives the short
  title at creation (`azami task create member-1 --title "Update TODO" ...`);
  task lists and team status can show it too. Without a title, show no Task
  part (or a short cut of the summary). Keep it short (truncate), update it
  when the Member's open Task changes, drop it when no Task is open, and never
  put report bodies or secrets in the label. Close when a seated pane shows its
  team and member in Herdr without manual renaming.
- [ ] Explain the Formation rule when a seated follow-on `run start` is refused.
  Using a Formation other than the source Run's fails with only
  `run_actor_required`; the error should say that the follow-on Run must use
  the source Run's Formation.
- [ ] Finish [service autostart acceptance and later platforms](openspec/changes/autostart-services/tasks.md).
  macOS Worker implementation and disposable acceptance are complete; the
  maintainer reported successful reboot recovery and eight-recipient Formation
  delivery on 2026-12-14 as recorded above. Other provider/session recovery
  scenarios remain unverified.
  Linux Worker implementation and mock checks are complete; real Linux session
  acceptance remains. Then implement Linux server and macOS server in that order.
  Server stages own boot startup and explicit login fallback.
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
