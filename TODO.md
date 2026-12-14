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

### CLI landing (stages 1 and 2)

Land the agent-facing CLI before starting other features. Each change follows
research, several independent need reviews, design, several design reviews,
then implementation. Prefer letting azami act, existing output or help, or a
natural behavior of an existing command over adding commands; the goal is that
agents do not hesitate between commands. The designs live on unmerged branches
under `openspec/changes/`: `rename-run-to-team` (the single command table),
`group-help-by-purpose`, `show-run-member-status`, `recover-deferred-deliveries`,
`deliver-task-cancellation` and `contact-team-coordinators`.

- [ ] Stage 1: switch to the final command shape, then use it daily.
  - Object + verb with no exceptions; `run` becomes `team`. Twelve common verbs
    keep one meaning on every object: create, list, show, add, delete, move,
    rename, close, cancel, write, read, wait.
  - `team create/show/close/list`; `member add/delete/move/show/list`
    (`member show` defaults to self and lists several seats; `member show
    coordinator`; `self` and `coordinator` are reserved Member IDs);
    `task create/list/write/read/wait/close/cancel` (`task list` replaces
    inbox, `task write --kind progress|result` replaces report, `task read`
    replaces reports); `pane list`; `skills show`.
  - Remove obsolete syntax without compatibility aliases. Legacy seating retries
    require the old CLI; general writes retain content-based replay. `--plan FILE` is not part of stage 1.
  - Selectors are only `--team`, `--member`, `--task`, `--machine` (ID only
    until machine names) and `--operator`. An omitted selector means self,
    except that `team close`, `task cancel`, `team rename`, `team abandon-input`,
    `task close`, `task wait` and the `task create` recipient need explicit
    targets. The main target may also be positional.
  - Hidden aliases: `ls` for `list` and plural nouns; never shown in help,
    completion or generated docs. `azami help OBJECT` equals `OBJECT --help`.
  - Help groups commands by object, states the omission rule in one line,
    shows `azami --version`, and keeps human setup behind `azami help setup`.
  - Close when help, docs, README, both bundled skills, delivered Task text,
    error next commands and CONTEXT.md use only the new forms; a check fails if
    removed forms remain in docs or skills; and a fresh-agent help trial uses
    scenarios written by someone other than the help's designer.
- [ ] Stage 2: add one at a time after stage 1 is in daily use.
  - Team names: `team create NAME`, defaulting to the Formation ID with a
    `-2` style suffix; unique among active Teams, reusable after a Team ends;
    `team rename`. Internal IDs never change.
  - Machine names: `worker join --name` (default: the short host name) and
    `worker rename`; `--machine` then accepts names.
  - `task create --title` for a short coordinator-given title.
  - `message write` and `message read` for questions, replies and contacting
    another Team's coordinator; looking up a coordinator never sends.
  - Cross-machine coordinator cooperation: `team list` and coordinator lookup
    show only the same Operator's Teams across machines, including the
    coordinator's machine.
- [ ] Finish the features already designed for this cycle: per-Member rows in
  team status (implemented and reviewed), deferred Delivery recovery
  (reviewed), and cancellation notices to Members (implemented; fix the
  full-status test race; the real-agent attention check is unexecuted). Keep
  real-agent and disposable PostgreSQL acceptance open until run.

- [ ] Complete [publish-release-candidates](openspec/changes/publish-release-candidates/proposal.md).
  Close when numbered RCs are explicit opt-in prereleases, stable Homebrew and
  default/latest channels remain unchanged, partial publication is recoverable,
  and candidate records require daily-use acceptance plus tested upgrade and
  honest rollback limits. Preserve identify-prerelease-builds' dev guard.

- [ ] Enforce reserved Member selectors at the server boundary after auditing
  compatible replay of historical Member IDs and older clients.
- [ ] Design safe identity verification for retries from historical seats.
  Stage 1 requires a current verified seat for Member writes. Determine how to
  confirm the original actor after the source Team ends before allowing replay.
- [ ] Finish [Member discovery acceptance and rejection guidance](openspec/changes/discover-member-identity/tasks.md).
  Explicit `member show` is implemented. Add the static Operator rejection
  hint without communication, verify unchanged uncertain/Member failures, and
  exercise discovery followed by status from a verified pane, including Run
  end/replacement. Run the outstanding disposable PostgreSQL discovery checks.
- [ ] Finish Stage A acceptance for [seated-run-commands](openspec/changes/seated-run-commands/tasks.md).
  Shared selector omission, explicit seated Run commands, minimal pane inventory,
  and atomic `member add` for existing vacant Roles are implemented. Complete
  the extended added-Member work loop and binding-rejection checks in task 2.4,
  plus final integration acceptance in 3.1. Keep Stage B separate.
- [ ] Finish Stage B acceptance for
  [seated-run-commands](openspec/changes/seated-run-commands/tasks.md#5-stage-b-after-stage-a).
  `member add --new-role ROLE@LABEL` adds a Role and its initial seat to the
  active Team in one batch. The SQLite four-window test verifies existing work,
  the added Member’s Result and persisted allocations after server restart.
  Complete disposable PostgreSQL compatibility/retry checks and older CLI reads.
  Exercise native-provider delivery separately from the scripted pane fixture.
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
- [ ] Explain the Formation rule when a seated follow-on `team create` is refused.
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
