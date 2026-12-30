# Documentation

## Find what you need

| I want to | Start here |
| --- | --- |
| Install Azami and set up agent integrations | [Getting started](getting-started.md) |
| Start a Worker automatically at login | [macOS](worker-service.md) · [Linux](worker-service-linux.md) · [Windows](getting-started.md#start-the-worker-at-sign-in-on-windows) |
| Connect to a Server and finish a first Task | [HTTPS registration](getting-started.md#register-with-a-live-approval-code) · [Local SQLite trial](getting-started.md#try-a-local-sqlite-server) · [macOS/Linux walkthrough](getting-started.md#create-a-team-and-finish-a-task) · [Windows walkthrough](architecture/agent-and-shell-integration.md#try-the-installed-windows-worker) |
| Upgrade from v0.0.2 or an older 0.0.3-dev | [Coordinated v0.0.3 upgrade](operations/upgrade-v0-0-3.md) |
| Deploy and operate a server | [Server deployment](operations/server.md) |
| Set up, inspect, or migrate configuration files | [Configuration files](configuration.md) |
| Discover my Team, Member, and Role | [Current Member seats](member-current.md) |
| Manage Teams and add colleagues from a coordinator seat | [Seated Team commands](seated-run-commands.md) |
| Make a contribution | [Contributing](../CONTRIBUTING.md) |
| Write a Formation file | [Formation file guide](formation-file.md) |
| Install or remove agent receipt hooks | [Delivery receipt hooks](architecture/agent-and-shell-integration.md#delivery-receipt-hooks) |
| Find a version's scope, acceptance status, and upgrade guidance | [v0.0.3 preview](release/v0-0-3.md) · [v0.0.2 release record](release/v0-0-2.md) · [v0.0.1 release record](release/v0-0-1.md) |
| Find remaining release work | [TODO](../TODO.md) · [v0.0.3 scope](roadmap/v0-0-3.md) · [Acceptance evidence](reviews/v0-0-3-acceptance-evidence.md) |
| Run current Formation acceptance checks | [Independent end-to-end suite](independent-e2e.md) |
| Read historical Formation acceptance evidence | [Single-host record](experiments/formation/single-host-acceptance.md) · [Direct TLS trials](experiments/worker/direct-tls-worker-acceptance.md) |
| Look up an Azami term | [Context glossary](../CONTEXT.md) |
| Understand a design decision and its trade-offs | [Architecture decision records](adr/README.md) |
| Look up the contracts for Teams and Message delivery | [Team lifecycle](../openspec/specs/formation-run-lifecycle/spec.md) · [Native Delivery with admission](../openspec/specs/message-delivery/spec.md) · [Direct Delivery change](../openspec/changes/deliver-directly/specs/direct-delivery/spec.md) · [Historical integration design](adr/0008-separate-formation-from-integration.md) |
| Wait for Task reports | [Task wait](task-wait.md) |
| Set up development tools and run checks | [Development](development.md) |
| Publish a release as a maintainer | [Releasing](release.md) |
| Find prior research and its sources | [Research](research/) |
| Plan a measurement or reproduce a result | [Experiments](experiments/README.md) |
| Find performance trials and their outcomes | [Improvements index](experiments/improvements/README.md) |

## Folders

- [adr/](adr/README.md) records architecture decisions and the reasons behind them.
- [architecture/](architecture/) records system designs, including planned features.
  - [Web UI and monitoring](architecture/web-ui-and-monitoring.md)
  - [Metrics](architecture/metrics.md)
  - [Nodes and checks](architecture/nodes-and-checks.md)
  - [Agent and shell integration](architecture/agent-and-shell-integration.md)
  - [Team directory API design and verification](architecture/team-directory.md)
- [conventions/](conventions/) describes shared CLI, naming, and end-to-end test conventions.
  - [CLI conventions](conventions/cli.md)
  - [Naming conventions](conventions/naming.md)
  - [End-to-end test conventions](conventions/e2e.md)
- [operations/](operations/) contains the [server deployment guide](operations/server.md).
- [roadmap/](roadmap/) records current and past release plans. See the
  [v0.0.2 roadmap](roadmap/v0-0-2.md) for that release's historical scope.
- [research/](research/) records investigations and their sources.
- [Live agent clearing and compaction](research/agent-live-clear-compact.md), [Claude interruption](research/claude-interrupt-delivery.md), and [Codex clear delivery](research/codex-clear-delivery.md).
- [Claude Remote Control](research/claude-remote-control-session.md), [Claude spare attachment](research/claude-spare-attachment.md), and [Codex exit and fresh restart](research/codex-managed-exit-clear.md).
- [Native delivery without Herdr](research/native-delivery-without-herdr.md).
- [Database round-trip floors](research/database-round-trip-floor.md) and [unattended reboot verification](research/reboot-verification.md).
- [Claude Code receipt envelope verification](reviews/claude-receipt-envelope.md).
  - [Codex CLI implementation references](research/codex-cli-references.md)
  - [Orchestration references](research/orchestration-references.md)
  - [Herdr orchestration survey](research/herdr-orchestration-survey.md) and [orchestration outside Herdr](research/orchestration-survey.md)
  - [Shepherdr and Azami](research/shepherdr-comparison.md)
  - [Cancellation visibility to a working Member](research/cancellation-visibility.md)
  - [Cross-team discovery and contact: source research](research/cross-team-discovery.md)
  - [Deferred Delivery investigation](research/deferred-delivery.md)
  - [Codex Delivery timing research](research/delivery-timing.md)
  - [Seating a fresh Codex pane](research/codex-fresh-seat.md)
  - [Codex App Server turn-start frames](research/codex-app-server-turn-order.md)
  - [Herdr picker and seated pane labels](research/herdr-picker-and-labels.md)
  - [Historical seats and command retry](research/historical-seat-retry.md)
  - [Actor identity for historical retries](research/retry-identity.md)
  - [Multi-machine validation results](research/phase1-acceptance.md)
  - [Reserved Member ID research](research/reserved-member-ids.md)
  - [Run overview: research only](research/team-overview.md)
  - [Self-update research (including the Homebrew addendum)](research/self-update.md)
  - [Server autostart research](research/server-autostart.md)
  - [Claude delivery deferred at session selection in the development deployment](research/native-session-mismatch.md)
  - [Homebrew tap credential research](research/tap-credential.md)
  - [Same-Task questions and answers: research only](research/task-questions-and-replies.md)
  - [Rust CI and test speedups in other repositories](research/rust-ci-and-test-speed-in-other-repositories.md)
  - [CLI and client command-path audit](research/cli-pattern-sweep.md)
  - [Antigravity invocation delivery trial](research/antigravity-invocation-delivery-trial.md)
  - [CLI selector defaults and shorter commands](research/cli-defaults.md)
  - [Coordinator announcement design](research/coordinator-announcements.md)
  - [Consolidated diagnostic decisions](research/error-explanations-2026-12-15.md)
  - [Ledger renewal reviews for slow commits](research/slow-commit-lease-need-review-a.md) and [availability trade-offs](research/slow-commit-lease-need-review-b.md)
  - [Task title design](research/task-title.md)
  - [Team history read approaches](research/team-history-reader.md)
  - [Worker observation gaps and command refusals](research/worker-observation-refusals.md)
  - [Whole-system review, 2026-12-15: decisions](research/whole-system-review-2026-12-15.md)
    - [Workspace boundaries](research/boundary-audit-a.md) and [runtime boundaries](research/boundary-audit-b.md)
    - [CLI and application bugs](research/bug-survey-a.md) and [runtime and storage bugs](research/bug-survey-b.md)
    - [CLI latency](research/latency-survey-a.md) and [runtime latency](research/latency-survey-b.md)
    - [CI and test speed overview](research/ci-and-test-speed-a.md) and [additional test workloads](research/ci-and-test-speed-b.md)
- [reviews/](reviews/) records implementation and fixture verification.
  - [v0.0.3 pre-release audit](reviews/v0-0-3-pre-release-audit.md)
  - [Seated Team commands: validation](reviews/stage-b-seated-team-acceptance.md)
  - [Seats after restarting the host — research only](reviews/seat-restoration-fixture.md)
  - [Clearing an agent conversation while keeping its Azami seat](reviews/seat-continuity-after-clear.md)
  - [Compatibility cleanup scope](reviews/2026-12-15-compat-cleanup-scope-review.md) and [removal review](reviews/2026-12-15-compat-cleanup-removal-review.md)
  - [Formation command entry design follow-up](reviews/2026-12-15-formation-command-entry-design-follow-up.md)
  - [Managed Claude restart need review](reviews/2026-12-16-managed-claude-restart-need-review.md) and [safety review](reviews/2026-12-16-managed-claude-restart-safety-review.md)
  - [Owned Codex launch review](reviews/2026-12-16-owned-codex-launch-need-review.md) and [first Task review](reviews/2026-12-16-owned-codex-first-task-review.md)
  - [Installed owned Codex delivery acceptance](reviews/owned-codex-delivery-acceptance.md)
  - [Member observations under load](reviews/observation-under-load.md)
  - [Release candidate implementation evidence](reviews/release-candidates.md)
  - [PostgreSQL rollback with a restored window](reviews/postgres-retained-ledger-rollback.md)
  - [Task list pagination during a handover](reviews/task-list-pagination-audit.md)
  - [Shipped OpenSpec closeout](reviews/shipped-openspec-closeout.md) and [Stage 1 command surface verification](reviews/stage1-command-surface.md)
  - [Worker login status regression](reviews/worker-login-status.md) and [saved PATH verification](reviews/worker-service-path.md)
- [experiments/](experiments/README.md) holds experiment plans, measurement conditions, and results.
  - [Ledger reader expiry incident](experiments/server/ledger-reader-expiry-incident.md)
  - [Worker diagnostic pipe backpressure](experiments/worker/diagnostic-pipe-backpressure.md)
- [experiments/decisions/](experiments/decisions/README.md) holds one record per improvement proposal.
- [release/](release/) holds the version records and their upgrade guidance, acceptance status, and links to evidence.
